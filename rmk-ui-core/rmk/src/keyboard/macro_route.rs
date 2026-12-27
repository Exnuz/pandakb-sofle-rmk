//! Macro cancellation must unwind real action owners, including mouse and
//! layer holds, without invoking on-release commands in the new session.
use crate::MACRO_SPACE_SIZE;
use crate::event::KeyboardEvent;
use crate::hid::{KeyboardReport, Report};
use crate::keyboard::{Keyboard, ownership};
use crate::keyboard_macros::MacroOperation;
use embassy_futures::yield_now;
use embassy_time::{Duration, Instant};
use rmk_types::{action::Action, keycode::KeyCode};

impl Keyboard<'_> {
    /// Reconcile both delayed programs and intentionally unpaired macro
    /// downs. Cleanup is recovery, so release-triggered commands cannot run.
    pub(crate) async fn sync_macro_route(&mut self) {
        if self.macro_generation == crate::state::route_generation() {
            return;
        }
        self.cancel_waiting_chords();
        self.media = Default::default();
        self.system = Default::default();
        self.cancel_armed_oneshots();
        self.abort_macro(u16::MAX).await;
        let generation = crate::state::route_generation();
        if crate::state::take_switch() {
            self.reset_destination();
        }
        self.macro_generation = generation;
    }

    async fn abort_macro(&mut self, mask: u16) {
        self.macro_wait_until = None;
        self.macro_acquired = 0;
        self.macro_cursor = None;
        self.macro_step = true;
        let saved = self.resync_active;
        self.resync_active = true;
        while let Some((slot, action)) = self.macro_owners.pop_mask(mask) {
            self.process_key_action_normal(action, KeyboardEvent::key(254, slot, false))
                .await;
        }
        self.resync_active = saved;
        self.macro_step = false;
    }

    /// Advance one macro operation per deadline. Long Delay operations and
    /// text pacing share the input scheduler with mouse, combo and TD timers.
    pub(crate) async fn advance_macro(&mut self) {
        self.sync_macro_route().await;
        let Some((start, offset, _)) = self.macro_cursor.take() else {
            return;
        };
        let (op, next) =
            MacroOperation::get_next_macro_operation(&self.macro_program, start, offset);
        let mut delay = 1u64;
        self.macro_step = true;
        match op {
            MacroOperation::End => {
                self.macro_step = false;
                return;
            }
            MacroOperation::Delay(ms) => delay = ms.into(),
            MacroOperation::Press(k) => self.macro_key(Action::Key(KeyCode::Hid(k)), true).await,
            MacroOperation::Release(k) => self.macro_key(Action::Key(KeyCode::Hid(k)), false).await,
            MacroOperation::Tap(k) => self.macro_tap(Action::Key(KeyCode::Hid(k))).await,
            #[cfg(feature = "vial")]
            MacroOperation::TapAction(a) => self.macro_tap(a).await,
            #[cfg(feature = "vial")]
            MacroOperation::PressAction(a) => self.macro_key(a, true).await,
            #[cfg(feature = "vial")]
            MacroOperation::ReleaseAction(a) => self.macro_key(a, false).await,
            MacroOperation::Text(k, caps) => {
                let now = Instant::now();
                if self.macro_wait_until.is_some_and(|at| now >= at) {
                    self.abort_macro(self.macro_acquired).await;
                    return;
                }
                let base = self.build_keyboard_report(false);
                if let Some((keycodes, modifier)) =
                    ownership::text_keys(base.keycodes, k as u8, caps)
                {
                    self.macro_wait_until = None;
                    self.send_report(Report::KeyboardReport(KeyboardReport {
                        keycodes,
                        modifier,
                        ..base
                    }))
                    .await;
                    yield_now().await;
                    self.send_report(Report::KeyboardReport(base)).await;
                } else {
                    // A held copy of this usage or 6KRO exhaustion prevents
                    // a distinct down. Never skip forward into a trailing Enter.
                    let end = *self
                        .macro_wait_until
                        .get_or_insert(now + Duration::from_millis(1000));
                    self.macro_step = false;
                    self.macro_cursor =
                        Some((start, offset, end.min(now + Duration::from_millis(12))));
                    return;
                }
                delay = 12;
            }
        }
        self.macro_step = false;
        if next > offset && next <= MACRO_SPACE_SIZE {
            self.macro_cursor = Some((start, next, Instant::now() + Duration::from_millis(delay)));
        }
    }

    async fn macro_key(&mut self, action: Action, down: bool) {
        if matches!(action, Action::TriggerMacro(_) | Action::No) {
            return;
        }
        if let Some(slot) = self.macro_owners.update(action, down) {
            if down {
                self.macro_acquired |= 1 << slot;
            } else {
                self.macro_acquired &= !(1 << slot);
            }
            self.process_key_action_normal(action, KeyboardEvent::key(254, slot, down))
                .await;
        }
    }

    async fn macro_tap(&mut self, action: Action) {
        if !matches!(action, Action::TriggerMacro(_) | Action::No) {
            self.process_key_action_tap(action, KeyboardEvent::key(254, 17, true))
                .await;
        }
    }
}

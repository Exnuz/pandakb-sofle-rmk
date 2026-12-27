use embassy_time::Instant;
use heapless::Vec;
use rmk_types::modifier::ModifierCombination;

use crate::event::{KeyboardEvent, KeyboardEventPos};
use crate::keyboard::Keyboard;

#[derive(Default)]
pub(crate) struct OneShotMods {
    // Source, mask, used while held. A released tap is separate from holds.
    owners: Vec<(KeyboardEventPos, u8, bool), 16>,
    armed: u8,
}

impl OneShotMods {
    pub(crate) fn bits(&self, pressed: bool) -> u8 {
        self.owners.iter().fold(
            if pressed { self.armed } else { 0 },
            |m, &(_, bits, used)| {
                if pressed || used { m | bits } else { m }
            },
        )
    }
}

#[derive(Default)]
pub(crate) struct OneShotLayers {
    owners: Vec<(KeyboardEventPos, u8, bool), 16>,
    armed: Option<u8>,
}

impl OneShotLayers {
    pub(crate) fn active(&self) -> Option<u8> {
        self.owners.last().map(|o| o.1).or(self.armed)
    }
}

impl Keyboard<'_> {
    pub(crate) fn cancel_armed_oneshots(&mut self) {
        self.osm_deadline = None;
        self.osl_deadline = None;
        self.osm_state.armed = 0;
        if let Some(layer) = self.osl_state.armed.take() {
            self.hold_layer(layer, false);
        }
        // Keep real holds, but their eventual release cannot arm a tap
        // in a different session.
        for o in &mut self.osm_state.owners {
            o.2 = true;
        }
        for o in &mut self.osl_state.owners {
            o.2 = true;
        }
    }

    pub(crate) async fn process_action_osm(
        &mut self,
        mods: ModifierCombination,
        event: KeyboardEvent,
    ) {
        let activate = self.keymap.one_shot_modifiers_config().activate_on_keypress;
        let owner = self.osm_state.owners.iter().position(|o| o.0 == event.pos);
        if event.pressed {
            if self.resync_active || owner.is_some() {
                return;
            }
            let mask = mods.into_bits();
            if self.osm_state.armed & mask == mask {
                // A second tap cancels only the already armed bits.
                self.send_keyboard_report_with_resolved_modifiers(true)
                    .await;
                self.osm_state.armed &= !mask;
                if self.osm_state.armed == 0 {
                    self.osm_deadline = None;
                }
                self.send_keyboard_report_with_resolved_modifiers(true)
                    .await;
            } else if self.osm_state.owners.push((event.pos, mask, false)).is_ok() && activate {
                self.send_keyboard_report_with_resolved_modifiers(true)
                    .await;
            }
        } else if let Some(i) = owner {
            let (_, mask, used) = self.osm_state.owners.swap_remove(i);
            if used || self.resync_active {
                self.send_keyboard_report_with_resolved_modifiers(false)
                    .await;
            } else {
                self.osm_state.armed |= mask;
                self.osm_deadline = Some(Instant::now() + self.keymap.one_shot_timeout());
            }
        }
    }

    fn switch_osl(&mut self, previous: Option<u8>) {
        let next = self.osl_state.active();
        if previous != next {
            if let Some(layer) = previous {
                self.hold_layer(layer, false);
            }
            if let Some(layer) = next {
                self.hold_layer(layer, true);
            }
        }
    }

    pub(crate) async fn process_action_osl(&mut self, layer: u8, event: KeyboardEvent) {
        let previous = self.osl_state.active();
        let owner = self.osl_state.owners.iter().position(|o| o.0 == event.pos);
        if event.pressed {
            if self.resync_active
                || owner.is_some()
                || self
                    .osl_state
                    .owners
                    .push((event.pos, layer, false))
                    .is_err()
            {
                return;
            }
            self.osl_state.armed = None;
            self.osl_deadline = None;
        } else if let Some(i) = owner {
            let (_, l, used) = self.osl_state.owners.remove(i);
            if !used && !self.resync_active && self.osl_state.owners.is_empty() {
                self.osl_state.armed = Some(l);
                self.osl_deadline = Some(Instant::now() + self.keymap.one_shot_timeout());
            }
        }
        self.switch_osl(previous);
    }

    pub(crate) fn update_osm(&mut self, event: KeyboardEvent) -> bool {
        if !event.pressed || self.resync_active {
            return false;
        }
        for o in &mut self.osm_state.owners {
            o.2 = true;
        }
        self.osm_deadline = None;
        core::mem::take(&mut self.osm_state.armed) != 0
    }

    pub(crate) fn update_osl(&mut self, event: KeyboardEvent) {
        // Action lookup has already cached this press, including its release.
        if !event.pressed || self.resync_active {
            return;
        }
        for o in &mut self.osl_state.owners {
            o.2 = true;
        }
        self.osl_deadline = None;
        if let Some(layer) = self.osl_state.armed.take() {
            self.hold_layer(layer, false);
        }
    }

    pub(crate) async fn fire_oneshot_timeout(&mut self) {
        let now = Instant::now();
        if self.osm_deadline.is_some_and(|d| d <= now) {
            self.osm_deadline = None;
            self.osm_state.armed = 0;
            if self.keymap.one_shot_modifiers_config().activate_on_keypress {
                self.send_keyboard_report_with_resolved_modifiers(true)
                    .await;
            }
        }
        if self.osl_deadline.is_some_and(|d| d <= now) {
            self.osl_deadline = None;
            if let Some(layer) = self.osl_state.armed.take() {
                self.hold_layer(layer, false);
            }
        }
    }
}

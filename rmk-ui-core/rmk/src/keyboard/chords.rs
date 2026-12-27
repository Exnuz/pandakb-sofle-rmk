//! Chord arbitration shared by firmware and host regression tests.
use embassy_futures::yield_now;
use embassy_time::Instant;
use heapless::Vec;
use rmk_types::action::KeyAction;

use crate::COMBO_MAX_NUM;
use crate::event::KeyboardEvent;
use crate::keyboard::{
    Keyboard,
    combo::Combo,
    held_buffer::{HeldKey, KeyState},
    ownership,
};

const _: () = core::assert!(COMBO_MAX_NUM <= 256);

impl Keyboard<'_> {
    /// Pending chord keys never reached the old host. Discard these edges
    /// on a route change, including their eventual physical releases.
    pub(crate) fn cancel_waiting_chords(&mut self) {
        self.keymap.with_combos_mut(|cs| {
            for c in cs.iter_mut().flatten() {
                if c.is_triggered() {
                    c.interrupted = true;
                } else {
                    c.reset();
                }
            }
        });
        self.held_buffer.keys.retain(|k| {
            match k.state {
                // A released dance still waiting for the double-tap window
                // has no remaining physical release to consume.
                KeyState::Released(_) | KeyState::EarlyFired(_) => false,
                KeyState::WaitingCombo | KeyState::Pressed(_) | KeyState::Holding(_) => {
                    let _ = self.cancelled_chord.push(k.event.pos);
                    false
                }
                // Already dispatched actions must unwind their own releases.
                KeyState::FlowTapped(_) | KeyState::ProcessedButReleaseNotReportedYet(_) => true,
            }
        });
    }

    /// Trigger a combo that is delayed(if exists).
    ///
    /// A combo is delayed when it's **triggered** but it's a "subset" of another combo, like combo "asd" and combo "asdf".
    /// When "asd" is pressed, combo "asd" is delayed due to there's "asdf" combo. The delayed combo will be triggered when:
    /// - Timeout
    /// - Any of the key in the delayed combo is released
    /// - Current delayed combos are interrupted
    ///
    /// When multiple combos are delayed, this function will only trigger the longest one, for example,
    /// combo "as", "sd" and "asd" are delayed, this function will only trigger "asd", and clear the combo state of "as"/"sd"
    ///
    /// If the full combo("asdf") is triggered, the delayed combo will be cleared without triggering it.
    ///
    /// Parameters:
    /// - `event`: The keyboard event. When pressing (interrupting), trigger any delayed combo.
    ///   When releasing, only trigger combos owned by that position.
    async fn trigger_delayed_combo(&mut self, event: KeyboardEvent) {
        // First, find the delayed combo and trigger it
        let triggered_combo = self.keymap.with_combos_mut(|combos| {
            combos
                .iter_mut()
                .enumerate()
                .filter_map(|(id, c)| {
                    let c = c.as_mut()?;
                    if c.is_all_pressed() && !c.is_triggered() {
                        // When a key is pressed (interrupting a combo wait), trigger any delayed combo.
                        // When releasing a key, only trigger combos owned by that position.
                        if event.pressed || c.owns(event.pos) {
                            // All keys are pressed but the combo is not triggered, trigger it
                            return Some((c.size(), id, c));
                        }
                    }
                    None
                }) // Find all delayed combos
                .max_by_key(|x| x.0) // Find only the longest one
                .map(|(_, id, c)| (id, c.trigger(), c.sources)) // Trigger it and get the actions
        });

        // Clean the held buffer, process the combo output action and clear other combos
        if let Some((id, action, combo_sources)) = triggered_combo {
            self.held_buffer.consume_chord(&combo_sources);
            let new_event = ownership::combo_event(id, true);
            self.process_key_action(&action, new_event, true, Instant::now())
                .await;
            debug!("[Combo] {:?} triggered", action);
            yield_now().await;
            // Reset other combos shadowed by the one that just fired.
            self.reset_shadowed_combos(&combo_sources);
        }
    }

    // Incomplete supersets must not reuse already consumed members either.
    fn reset_shadowed_combos(
        &mut self,
        triggered_sources: &[Option<crate::event::KeyboardEventPos>],
    ) {
        self.keymap.with_combos_mut(|combos| {
            combos.iter_mut().filter_map(|c| c.as_mut()).for_each(|c| {
                if !c.is_triggered()
                    && c.sources
                        .iter()
                        .flatten()
                        .any(|a| triggered_sources.contains(&Some(*a)))
                {
                    info!("Resetting shadowed combo: {:?}", c,);
                    c.reset();
                }
            });
        });
    }

    /// Check combo before process keys.
    ///
    /// Only unconsumed physical actions return to the caller. Chord outputs
    /// have their own stable slot regardless of which key unwinds last.
    pub(crate) async fn process_combo(
        &mut self,
        key_action: &KeyAction,
        event: KeyboardEvent,
        event_time: Instant,
    ) -> Option<KeyAction> {
        if let Some(i) = self.cancelled_chord.iter().position(|p| *p == event.pos) {
            if !event.pressed || !event.resync() {
                self.cancelled_chord.swap_remove(i);
            }
            if !event.pressed || event.resync() {
                return None;
            }
        }
        if event.resync() {
            // Snapshots restore levels, never edges. Cancel unfinished chords
            // containing this source, leaving unrelated waiting keys alone.
            self.keymap.with_combos_mut(|cs| {
                for c in cs.iter_mut().flatten() {
                    if c.owns(event.pos) {
                        if c.is_triggered() {
                            c.interrupted = true;
                        } else {
                            c.reset();
                        }
                    }
                }
            });
            let mut cancelled = false;
            self.held_buffer.keys.retain(|k| {
                let remove = k.state == KeyState::WaitingCombo && k.event.pos == event.pos;
                cancelled |= remove;
                !remove
            });
            if cancelled && !event.pressed {
                return None;
            }
        } else if !event.pressed {
            self.trigger_delayed_combo(event).await;
        }

        // If this is a re-press of a key belonging to an already-triggered combo
        // (the user released one chord key and pressed it again while the other
        // is still down), reassert its bit in the combo state and swallow the
        // press. Otherwise the press would reach `register_keycode` at the same
        // pos where the combo output was registered and overwrite it in the
        // HID report, stranding the re-pressed key after the combo completes.
        if event.pressed {
            let reasserted = self.keymap.with_combos_mut(|combos| {
                let mut any = false;
                for combo in combos.iter_mut().filter_map(|c| c.as_mut()) {
                    if combo.reassert_if_triggered(event.pos) {
                        any = true;
                    }
                }
                any
            });
            if reasserted {
                debug!(
                    "[Combo] re-press of triggered-combo key swallowed: {:?}",
                    key_action
                );
                return None;
            }
        }
        if event.resync() && event.pressed {
            return Some(*key_action);
        }
        // Combo idle cooldown: skip combo recording if within idle window
        // Equivalent to ZMK's require-prior-idle-ms. Key still dispatches normally.
        let skip_combo = event.pressed
            && self
                .keymap
                .combo_prior_idle_time()
                .is_some_and(|idle_time| self.last_press_time.elapsed() < idle_time);

        if event.pressed {
            if self
                .held_buffer
                .keys
                .iter()
                .any(|k| k.state == KeyState::WaitingCombo && k.event.pos == event.pos)
            {
                return None;
            }
            // Resolve an earlier copy before giving the new position a slot.
            if self
                .held_buffer
                .keys
                .iter()
                .any(|k| k.state == KeyState::WaitingCombo && k.action == *key_action)
            {
                self.dispatch_combos(key_action, event).await;
            }
        }
        let current_layer = self.keymap.get_activated_layer();
        let max_size_of_updated_combo = if skip_combo || self.held_buffer.keys.is_full() {
            None
        } else {
            self.keymap.with_combos_mut(|combos| {
                combos
                    .iter_mut()
                    .filter_map(|c| c.as_mut())
                    .map(|c| {
                        if c.update(key_action, event, current_layer) {
                            info!("Updated combo: {:?}", c);
                            c.size()
                        } else {
                            0
                        }
                    })
                    .max()
            })
        };

        if event.pressed
            && let Some(max_size) = max_size_of_updated_combo
            && max_size > 0
        {
            // If the max_size > 0, there's at least one combo is updated
            self.held_buffer.push(HeldKey::new(
                event,
                *key_action,
                KeyState::WaitingCombo,
                event_time,
                event_time + self.keymap.combo_timeout(),
            ));

            // Only one combo is updated, and triggered
            let triggered = self.keymap.with_combos_mut(|combos| {
                combos.iter_mut().enumerate().find_map(|(id, c)| {
                    let c = c.as_mut()?;
                    if c.is_all_pressed()
                        && !c.is_triggered()
                        && c.size() == max_size
                        && c.owns(event.pos)
                    {
                        Some((id, c.trigger(), c.sources))
                    } else {
                        None
                    }
                })
            });

            if let Some((id, next_action, triggered_sources)) = triggered {
                debug!("[Combo] {:?} triggered", next_action);
                self.held_buffer.consume_chord(&triggered_sources);
                self.reset_shadowed_combos(&triggered_sources);
                self.flush_waiting_keys().await;
                self.process_key_action(
                    &next_action,
                    ownership::combo_event(id, true),
                    true,
                    event_time,
                )
                .await;
            }
            None
        } else {
            // No combo is updated, dispatch combos
            if !event.pressed {
                info!("Releasing keys in combo: {:?} {:?}", event, key_action);

                // Overlapping triggered combos can each fully release on the same key
                // (e.g. `M+,` and `,+.` both sharing Comma), so collect every combo
                // output that unwinds — not just the first — otherwise the others
                // stay stuck on the host.
                let mut combo_outputs: Vec<(usize, KeyAction, bool), COMBO_MAX_NUM> = Vec::new();
                let mut releasing_triggered_combo = false;

                self.keymap.with_combos_mut(|combos| {
                    for (id, entry) in combos.iter_mut().enumerate() {
                        let Some(combo) = entry else { continue };
                        if combo.owns(event.pos) {
                            // Releasing a combo key in triggered combo
                            releasing_triggered_combo |= combo.is_triggered();
                            info!("[Combo] releasing: {:?}", combo);

                            // Release the combo key, check whether the combo is fully released
                            let interrupted = combo.interrupted;
                            if combo.update_released(event.pos) {
                                debug!("[Combo] {:?} is released", combo.config.output);
                                let _ = combo_outputs.push((id, combo.config.output, interrupted));
                            }
                        }
                    }
                });

                // Releasing a triggered combo:
                // - Dispatch every combo output whose combo fully unwound, in iteration
                //   order. Returning `None` tells the caller not to dispatch again.
                // - Return `None` on a partial release too (combo output still
                //   held), which consumes the release event without sending anything.
                if releasing_triggered_combo {
                    for &(id, output, interrupted) in &combo_outputs {
                        // Losing just the first member also invalidates any
                        // release command when the last member comes up later.
                        let mut up = ownership::combo_event(id, false);
                        up.set_resync(interrupted);
                        let saved = self.resync_active;
                        self.resync_active |= interrupted;
                        if interrupted && output.is_morse() {
                            if let Some(action) = self.held_buffer.cancel_dance(up.pos) {
                                self.process_key_action_normal(action, up).await;
                            }
                        } else {
                            self.process_key_action(&output, up, true, event_time).await;
                        }
                        self.resync_active = saved;
                    }
                    return None;
                }
            }

            // When no key is updated(the combo is interruptted), or a key is released,
            if !event.resync()
                && (event.pressed
                    || self
                        .held_buffer
                        .keys
                        .iter()
                        .any(|k| k.state == KeyState::WaitingCombo && k.event.pos == event.pos))
            {
                self.dispatch_combos(key_action, event).await;
            }
            Some(*key_action)
        }
    }

    // Dispatch combo keys buffered in the held buffer when the combo isn't being triggered.
    pub(crate) async fn dispatch_combos(&mut self, _key_action: &KeyAction, event: KeyboardEvent) {
        self.trigger_delayed_combo(event).await;

        self.flush_waiting_keys().await;
    }

    async fn flush_waiting_keys(&mut self) {
        // Dispatch all keys with state `WaitingCombo` in the held buffer
        let mut i = 0;
        while i < self.held_buffer.keys.len() {
            if self.held_buffer.keys[i].state == KeyState::WaitingCombo {
                let key = self.held_buffer.keys.remove(i);
                debug!("[Combo] Dispatching combo: {:?}", key);
                self.process_key_action(&key.action, key.event, false, key.press_time)
                    .await;
            } else {
                i += 1;
            }
        }

        // Reset incomplete combo states
        self.keymap.with_combos_mut(|combos| {
            combos
                .iter_mut()
                .filter_map(|combo| combo.as_mut())
                .filter(|combo| !combo.is_triggered())
                .for_each(Combo::reset);
        });
    }
}

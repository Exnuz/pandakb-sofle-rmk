use rmk_types::action::KeyAction;
use rmk_types::constants::COMBO_MAX_LENGTH;

/// Combo config instantiated with firmware's combo Vec capacity.
pub type ComboConfig = rmk_types::combo::Combo;

use crate::event::{KeyboardEvent, KeyboardEventPos};

// Combo.state is a u16 bitmask, so combos are limited to 16 keys.
// Use core::assert! explicitly — the crate-level `assert!` macro dispatches to
// defmt::assert! which is not const-compatible.
const _: () = core::assert!(
    COMBO_MAX_LENGTH <= 16,
    "COMBO_MAX_LENGTH exceeds 16 — Combo.state is u16 and cannot track more than 16 keys"
);

/// Runtime combo instance (config + runtime state)
#[derive(Clone, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Combo {
    pub(crate) config: ComboConfig,
    /// The state records the pressed keys of the combo
    state: u16,
    pub(crate) sources: [Option<KeyboardEventPos>; COMBO_MAX_LENGTH],
    /// The flag indicates whether the combo is triggered
    is_triggered: bool,
    pub(crate) interrupted: bool,
}

impl Default for Combo {
    fn default() -> Self {
        Self::empty()
    }
}

impl Combo {
    pub fn new(config: ComboConfig) -> Self {
        Self {
            config,
            state: 0,
            sources: [None; COMBO_MAX_LENGTH],
            is_triggered: false,
            interrupted: false,
        }
    }

    pub fn empty() -> Self {
        Self::new(ComboConfig::empty())
    }

    /// Update the combo's state when a key is pressed.
    /// Returns true if the combo is updated.
    pub(crate) fn update(
        &mut self,
        key_action: &KeyAction,
        key_event: KeyboardEvent,
        active_layer: u8,
    ) -> bool {
        if !key_event.pressed
            || self.config.size() == 0
            || self.config.size() > COMBO_MAX_LENGTH
            || self.is_triggered
        {
            // Ignore combo that without actions
            return false;
        }

        if let Some(layer) = self.config.layer
            && layer != active_layer
        {
            return false;
        }

        let action_idx = self.config.find_key_action_index(key_action);
        if let Some(i) = action_idx {
            if self.sources[i].is_some_and(|p| p != key_event.pos) {
                return false;
            }
            self.sources[i] = Some(key_event.pos);
            self.state |= 1 << i;
        } else if !self.is_all_pressed() {
            self.reset();
        }
        action_idx.is_some()
    }

    /// Keep member positions through partial release for duplicate ups and
    /// re-presses. An identical action on a different key is not a member.
    pub(crate) fn owns(&self, pos: KeyboardEventPos) -> bool {
        self.sources.contains(&Some(pos))
    }

    pub(crate) fn reassert_if_triggered(&mut self, pos: KeyboardEventPos) -> bool {
        if self.is_triggered
            && let Some(i) = self.sources.iter().position(|p| *p == Some(pos))
        {
            self.state |= 1 << i;
            return true;
        }
        false
    }

    pub(crate) fn update_released(&mut self, pos: KeyboardEventPos) -> bool {
        let Some(i) = self.sources.iter().position(|p| *p == Some(pos)) else {
            return false;
        };
        self.state &= !(1 << i);
        if self.state == 0 {
            let finished = self.is_triggered;
            self.reset();
            return finished;
        }
        false
    }

    /// Mark the combo as done, if all actions are satisfied
    pub(crate) fn trigger(&mut self) -> KeyAction {
        if self.is_triggered() {
            return self.config.output;
        }

        if self.is_all_pressed() {
            self.is_triggered = true;
        }
        self.config.output
    }

    // Check if the combo is dispatched into key event
    pub(crate) fn is_triggered(&self) -> bool {
        self.is_triggered
    }

    // Check if all keys of this combo are pressed, but it does not mean the combo key event is sent
    pub(crate) fn is_all_pressed(&self) -> bool {
        let cnt = self.config.size();
        cnt > 0 && self.keys_pressed() == cnt as u32
    }

    // The size of the current combo
    pub(crate) fn size(&self) -> usize {
        self.config.size()
    }

    pub(crate) fn keys_pressed(&self) -> u32 {
        self.state.count_ones()
    }

    pub(crate) fn reset(&mut self) {
        self.state = 0;
        self.sources.fill(None);
        self.is_triggered = false;
        self.interrupted = false;
    }
}

#[cfg(test)]
mod tests {
    use rmk_types::action::Action;
    use rmk_types::keycode::{HidKeyCode, KeyCode};

    use super::*;

    fn hid(k: HidKeyCode) -> KeyAction {
        KeyAction::Single(Action::Key(KeyCode::Hid(k)))
    }

    // A combo whose output is empty (`KC_NO`) must still mark itself triggered
    // once all its keys are pressed. `is_triggered` is what makes the release
    // path consume the combo keys' releases (see `process_combo`). Without it a
    // combo swallows the presses but forwards the releases, leaving a stateful
    // key such as a mouse wheel with an unpaired release that repeats forever.
    #[test]
    fn empty_output_combo_still_triggers_so_releases_are_consumed() {
        let mut combo = Combo::new(ComboConfig::new(
            [hid(HidKeyCode::A), hid(HidKeyCode::B)],
            KeyAction::No,
            None,
        ));
        let a = hid(HidKeyCode::A);
        let b = hid(HidKeyCode::B);

        assert!(combo.update(&a, KeyboardEvent::key(0, 0, true), 0));
        assert!(combo.update(&b, KeyboardEvent::key(0, 1, true), 0));
        assert!(combo.is_all_pressed());

        let output = combo.trigger();
        assert_eq!(
            output,
            KeyAction::No,
            "empty-output combo still emits nothing"
        );
        assert!(
            combo.is_triggered(),
            "a KC_NO combo must trigger so the release path consumes the releases"
        );
    }
}

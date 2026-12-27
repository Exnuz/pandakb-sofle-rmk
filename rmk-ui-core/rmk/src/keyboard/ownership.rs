//! State machines shared with the host regression harness.
use rmk_types::action::Action;

#[derive(Default)]
pub(crate) struct Layers {
    counts: [u8; 32],
    sticky: u32,
}
impl Layers {
    pub fn hold(&mut self, layer: u8, down: bool, was_on: bool) -> Option<bool> {
        let count = self.counts.get_mut(layer as usize)?;
        let bit = 1u32 << layer;
        if down {
            if *count == 0 {
                if was_on {
                    self.sticky |= bit;
                } else {
                    self.sticky &= !bit;
                }
            }
            *count = count.saturating_add(1);
            (*count == 1 && !was_on).then_some(true)
        } else if *count > 0 {
            *count -= 1;
            (*count == 0 && self.sticky & bit == 0).then_some(false)
        } else {
            None
        }
    }
    pub fn toggle_held(&mut self, layer: u8) -> bool {
        if self.counts.get(layer as usize).copied().unwrap_or(0) == 0 {
            return false;
        }
        self.sticky ^= 1u32 << layer;
        true
    }
}

#[derive(Default)]
pub(crate) struct TapToggle {
    layer: u8,
    taps: u8,
    at: u32,
    pressed: bool,
}
impl TapToggle {
    /// Five consecutive taps latch the layer. Holding uses ordinary MO semantics.
    pub fn update(&mut self, layer: u8, down: bool, now: u32, term: u32) -> bool {
        if self.layer != layer || self.pressed == down || now.wrapping_sub(self.at) >= term {
            self.taps = 0;
        } else if !down {
            self.taps += 1;
        }
        self.pressed = down;
        self.layer = layer;
        self.at = now;
        if self.taps == 5 {
            self.taps = 0;
            true
        } else {
            false
        }
    }
}

/// Synthetic macro owners use independent slots for simultaneous holds.
/// A single physical macro trigger can emit multiple independent key-downs.
#[derive(Default)]
pub(crate) struct MacroOwners([Option<Action>; 16]);
impl MacroOwners {
    pub fn update(&mut self, action: Action, down: bool) -> Option<u8> {
        let old = self.0.iter().position(|v| *v == Some(action));
        let index = if down {
            if old.is_some() {
                return None;
            }
            self.0.iter().position(Option::is_none)?
        } else {
            old?
        };
        self.0[index] = down.then_some(action);
        Some(index as u8)
    }
}

pub(crate) fn suppress_restored_key(key: rmk_types::keycode::HidKeyCode) -> bool {
    use rmk_types::keycode::HidKeyCode::*;
    matches!(key, KbMute | KbPower | KbVolumeUp | KbVolumeDown)
        || key.process_as_consumer().is_some()
        || key.process_as_system_control().is_some()
}

//! State machines shared with the host regression harness.
use rmk_types::action::Action;

// Separate namespace from physical matrix and macro row 254. Array indices
// are stable even when the Vial combo table contains empty slots.
pub(crate) const COMBO_ROW: u8 = 253;
pub(crate) fn combo_event(id: usize, down: bool) -> crate::event::KeyboardEvent {
    crate::event::KeyboardEvent::key(COMBO_ROW, id as u8, down)
}

#[derive(Default)]
pub(crate) struct Layers {
    counts: [u8; 32],
    sticky: u32,
}
impl Layers {
    pub fn release_holds(&mut self) -> u32 {
        let mut clear = 0;
        for (i, count) in self.counts.iter_mut().enumerate() {
            if core::mem::take(count) != 0 {
                clear |= 1 << i;
            }
        }
        clear & !self.sticky
    }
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
    /// TO replaces latched state even if the target already has MO/OSL owners.
    pub fn select_only(&mut self, layer: u8) {
        self.sticky = 1u32.checked_shl(layer.into()).unwrap_or_default();
    }

    pub fn toggle_held(&mut self, layer: u8) -> bool {
        if self.counts.get(layer as usize).copied().unwrap_or(0) == 0 {
            return false;
        }
        self.sticky ^= 1u32 << layer;
        true
    }
}

/// TT is momentary on every down. Two short taps from the same
/// position toggle the latch just before releasing the second hold.
#[derive(Default)]
pub(crate) struct TapToggle {
    owner: Option<crate::event::KeyboardEventPos>,
    layer: u8,
    down: bool,
    first: bool,
    generation: u32,
    at: u64,
}
impl TapToggle {
    pub fn update(&mut self, layer: u8, event: crate::event::KeyboardEvent, now: u64,
                  generation: u32, term: u64) -> bool {
        let same = self.owner == Some(event.pos) && self.layer == layer
            && self.generation == generation;
        let elapsed = now.wrapping_sub(self.at);
        if event.pressed {
            let gap = event.gap().map(u64::from).unwrap_or(elapsed);
            self.first = same && !self.down && self.first && gap < term;
            self.down = true;
            self.owner = Some(event.pos);
            self.layer = layer;
            self.generation = generation;
            self.at = now;
            return false;
        }
        if !same || !self.down {
            *self = Self::default();
            return false;
        }
        let short = event.duration().map(u64::from).unwrap_or(elapsed) < term;
        let toggle = short && self.first;
        self.first = short && !toggle;
        self.down = false;
        self.at = now;
        toggle
    }
}
/// Synthetic macro owners use independent slots for simultaneous holds.
/// A single physical macro trigger can emit multiple independent key-downs.
#[derive(Default)]
pub(crate) struct MacroOwners([Option<Action>; 16]);
impl MacroOwners {
    #[cfg(test)]
    pub fn pop(&mut self) -> Option<(u8, Action)> {
        self.pop_mask(u16::MAX)
    }

    pub fn pop_mask(&mut self, mask: u16) -> Option<(u8, Action)> {
        let i = self
            .0
            .iter()
            .enumerate()
            .rposition(|(i, a)| mask & (1 << i) != 0 && a.is_some())?;
        Some((i as u8, self.0[i].take()?))
    }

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

/// Merge a literal ASCII key into the already-resolved physical report.
/// No synthetic press enters Key Overrides or overwrites physical owner slots.
pub(crate) fn text_keys(mut keys: [u8; 6], key: u8, shift: bool) -> Option<([u8; 6], u8)> {
    if key == 0 || keys.contains(&key) {
        return None;
    }
    *keys.iter_mut().find(|code| **code == 0)? = key;
    Some((keys, u8::from(shift) << 1))
}

pub(crate) fn release_slot(
    owners: &[Option<crate::event::KeyboardEvent>; 6],
    codes: &[rmk_types::keycode::HidKeyCode; 6],
    release: crate::event::KeyboardEvent,
    code: rmk_types::keycode::HidKeyCode,
) -> Option<usize> {
    owners
        .iter()
        .zip(codes)
        .position(|(owner, held)| owner.is_some_and(|e| e.pos == release.pos) && *held == code)
}

/// HID consumer/system reports carry a single usage. Same-usage owners
/// share the level. A different usage replaces it permanently, since
/// restoring Play, Mute or Power would trigger another command.
#[derive(Default)]
pub(crate) struct UsageOwners {
    usage: u16,
    owners: heapless::Vec<crate::event::KeyboardEventPos, 8>,
}
impl UsageOwners {
    pub fn update(&mut self, e: crate::event::KeyboardEvent, usage: u16, recovery: bool) -> Option<u16> {
        if e.pressed {
            if recovery || e.resync() || self.owners.contains(&e.pos) {
                return None;
            }
            let changed = self.usage != usage;
            if changed {
                self.owners.clear();
                self.usage = usage;
            }
            self.owners.push(e.pos).ok()?;
            changed.then_some(usage)
        } else {
            let i = self.owners.iter().position(|pos| *pos == e.pos)?;
            self.owners.swap_remove(i);
            if !self.owners.is_empty() {
                return None;
            }
            self.usage = 0;
            Some(0)
        }
    }
}

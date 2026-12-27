//! Runtime mouse preferences and safe GUI modifier suppression.
use core::sync::atomic::{AtomicBool, AtomicU8};
pub static GEAR: AtomicU8 = AtomicU8::new(1);
pub static SCROLL: AtomicU8 = AtomicU8::new(1);
pub static ACCEL: AtomicBool = AtomicBool::new(true);
pub static WIN_LOCK: AtomicBool = AtomicBool::new(false);
pub fn scale(unit: i8, gear: u8) -> i8 {
    match gear {
        0 => ((unit as i16).signum() * ((unit as i16).abs() + 1) / 2) as i8,
        2 => unit.saturating_mul(2),
        _ => unit,
    }
}
/// Bind a dynamically chosen HID code to the originating press until key-up.
#[derive(Default)]
pub struct DynamicKeys {
    slots: [Option<(u32, u8)>; 16],
}
impl DynamicKeys {
    pub fn resolve(&mut self, source: u32, pressed: bool, proposed: u8) -> Option<u8> {
        if let Some(i) = self
            .slots
            .iter()
            .position(|v| v.is_some_and(|(key, _)| key == source))
        {
            let code = self.slots[i].unwrap().1;
            if !pressed {
                self.slots[i] = None;
            }
            return Some(code);
        }
        if !pressed {
            return None;
        }
        let i = self.slots.iter().position(Option::is_none)?;
        self.slots[i] = Some((source, proposed));
        Some(proposed)
    }
}
/// Reference counts for independent modifier/button owners. Unmatched releases cannot underflow.
#[derive(Default)]
pub struct MaskCounter {
    counts: [u16; 8],
}
impl MaskCounter {
    pub fn update(&mut self, mask: u8, pressed: bool) -> u8 {
        for bit in 0..8 {
            if mask & (1 << bit) != 0 {
                self.counts[bit] = if pressed {
                    self.counts[bit].saturating_add(1)
                } else {
                    self.counts[bit].saturating_sub(1)
                };
            }
        }
        self.mask()
    }
    pub fn mask(&self) -> u8 {
        self.counts
            .iter()
            .enumerate()
            .fold(0, |mask, (bit, count)| {
                mask | if *count != 0 { 1 << bit } else { 0 }
            })
    }
}
/// Weak WM modifiers retain their upstream "new key clears weak modifiers" behavior,
/// but releases belong to their original source, so an older release cannot clear a new WM.
pub struct WeakModifiers {
    owners: [u32; 64],
    masks: [u8; 64],
}
impl Default for WeakModifiers {
    fn default() -> Self {
        Self {
            owners: [0; 64],
            masks: [0; 64],
        }
    }
}
impl WeakModifiers {
    pub fn clear(&mut self) {
        self.masks.fill(0);
    }
    pub fn suppress(&mut self, mask: u8) {
        for value in &mut self.masks {
            *value &= !mask;
        }
    }
    pub fn update(&mut self, owner: u32, mask: u8, pressed: bool) -> u8 {
        if pressed {
            if let Some(slot) = self
                .masks
                .iter()
                .enumerate()
                .find_map(|(i, m)| (*m != 0 && self.owners[i] == owner).then_some(i))
                .or_else(|| self.masks.iter().position(|m| *m == 0))
            {
                self.owners[slot] = owner;
                self.masks[slot] |= mask;
            }
        } else {
            for (i, key) in self.owners.iter().enumerate() {
                if *key == owner {
                    self.masks[i] &= !mask;
                }
            }
        }
        self.mask()
    }
    pub fn mask(&self) -> u8 {
        self.masks.iter().fold(0, |mask, value| mask | *value)
    }
}
#[derive(Default)]
pub struct GuiGuard {
    locked: bool,
    blocked: u8,
}
impl GuiGuard {
    pub fn changed(&self, desired: bool) -> bool {
        self.locked != desired
    }
    pub fn filter(&mut self, modifiers: u8, locked: bool) -> u8 {
        if locked {
            self.blocked |= modifiers & 0x88;
        } else {
            self.blocked &= modifiers & 0x88;
        }
        self.locked = locked;
        self.visible(modifiers, locked)
    }
    /// Observe the report mask without changing the release/rearm state.
    pub fn visible(&self, modifiers: u8, locked: bool) -> u8 {
        modifiers & !(if locked { 0x88 } else { self.blocked })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_modifier_owners_and_multi_bit_holds() {
        let mut refs = MaskCounter::default();
        assert_eq!(refs.update(2, true), 2); // physical Shift
        assert_eq!(refs.update(3, true), 3); // held Ctrl+Shift (TD/LM/Modifier)
        assert_eq!(refs.update(2, false), 3);
        assert_eq!(refs.update(3, false), 0);
        assert_eq!(refs.update(3, false), 0);
        for bit in 0..8 {
            let mask = 1 << bit;
            assert_eq!(refs.update(mask, true), mask);
            assert_eq!(refs.update(mask, true), mask);
            assert_eq!(refs.update(mask, false), mask);
            assert_eq!(refs.update(mask, false), 0);
        }
    }
    #[test]
    fn weak_old_release_cannot_cancel_new_wm_and_explicit_mods_are_independent() {
        let mut explicit = MaskCounter::default();
        let mut weak = WeakModifiers::default();
        explicit.update(2, true);
        assert_eq!(weak.update(10, 2, true) | explicit.mask(), 2);
        weak.clear();
        assert_eq!(weak.update(11, 2, true), 2);
        assert_eq!(weak.update(10, 2, false), 2); // old WM was cleared by next press
        assert_eq!(weak.update(11, 2, false) | explicit.mask(), 2);
        assert_eq!(explicit.update(2, false), 0);
        weak.update(10, 3, true);
        weak.update(11, 2, true);
        assert_eq!(weak.update(10, 3, false), 2);
        weak.suppress(2);
        assert_eq!(weak.mask(), 0);
    }
    #[test]
    fn gui_release_and_rearm() {
        let mut g = GuiGuard::default();
        assert_eq!(g.filter(0x89, false), 0x89);
        assert_eq!(g.filter(0x89, true), 1);
        assert_eq!(g.visible(0x88, true), 0);
        assert_eq!(g.visible(0x89, false), 1);
        assert_eq!(g.filter(0x89, false), 1);
        assert_eq!(g.filter(1, false), 1);
        assert_eq!(g.visible(0x88, false), 0x88);
        assert_eq!(g.filter(0x89, false), 0x89);
    }
    #[test]
    fn speeds() {
        assert_eq!(scale(-1, 0), -1);
        assert_eq!(scale(-5, 0), -3);
        assert_eq!(scale(5, 0), 3);
        assert_eq!(scale(5, 1), 5);
        assert_eq!(scale(100, 2), 127);
    }
}

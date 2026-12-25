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

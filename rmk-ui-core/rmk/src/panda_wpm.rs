//! Eight 250 ms buckets: responsive WPM with a two-second sliding window.
pub struct Estimator {
    samples: [u8; 8],
    next: usize,
    used: u8,
}
impl Estimator {
    pub const fn new() -> Self {
        Self {
            samples: [0; 8],
            next: 0,
            used: 0,
        }
    }
    pub fn sample(&mut self, keys: u8) -> u16 {
        self.samples[self.next] = keys;
        self.next = (self.next + 1) % 8;
        self.used = (self.used + 1).min(8);
        let sum: u32 = self.samples.iter().map(|n| *n as u32).sum();
        (sum * 60 * 1000 / (5 * self.used.max(2) as u32 * 250)) as u16
    }
}
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
static TEXT_KEYS: AtomicU8 = AtomicU8::new(0);
pub fn record(usage: u8, mods: u8) {
    if is_text(usage, mods) {
        let _ = TEXT_KEYS.try_update(Relaxed, Relaxed, |v| Some(v.saturating_add(1)));
    }
}
pub fn is_text(usage: u8, mods: u8) -> bool {
    // Letters, digits, space, punctuation, keypad operators and digits.
    // Ignore Ctrl/GUI/left Alt shortcuts, but permit Ctrl+AltGr text entry.
    if mods & 0x8c != 0 || (mods & 0x11 != 0 && mods & 0x40 == 0) {
        return false;
    }
    matches!(usage,4..=39|44..=56|84..=87|89..=100|103|133..=134)
}
pub fn take() -> u8 {
    TEXT_KEYS.swap(0, Relaxed)
}

use core::sync::atomic::AtomicU16;
pub static LEFT_WPM: AtomicU16 = AtomicU16::new(0);
static LEFT_KEYS: AtomicU8 = AtomicU8::new(0);
pub fn record_from(usage: u8, mods: u8, left: bool) {
    record(usage, mods);
    if left && is_text(usage, mods) {
        let _ = LEFT_KEYS.try_update(Relaxed, Relaxed, |v| Some(v.saturating_add(1)));
    }
}
pub fn take_left() -> u8 {
    LEFT_KEYS.swap(0, Relaxed)
}

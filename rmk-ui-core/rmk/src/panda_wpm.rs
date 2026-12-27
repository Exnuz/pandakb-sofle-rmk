//! Combined typing on LEFT. Store counts only, never typed content.
use core::cell::RefCell;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use rmk_types::keycode::HidKeyCode;

pub const PERIOD: u64 = 250;
const SLOTS: usize = 21; // five completed seconds plus the open bucket
static STREAM: Mutex<CriticalSectionRawMutex, RefCell<Estimator>> =
    Mutex::new(RefCell::new(Estimator::new()));

pub struct Estimator {
    counts: [u8; SLOTS],
    bucket: u32,
    epoch: u32,
}
impl Estimator {
    pub const fn new() -> Self {
        Self {
            counts: [0; SLOTS],
            bucket: 0,
            epoch: 0,
        }
    }

    fn advance(&mut self, now: u64, epoch: u32) {
        // Convert before narrowing. A millis rollover does not split a bucket.
        let current = (now / PERIOD) as u32;
        let delta = current.wrapping_sub(self.bucket) as usize;
        if epoch != self.epoch || delta >= SLOTS {
            self.counts.fill(0);
        } else if delta != 0 {
            self.counts.copy_within(..SLOTS - delta, delta);
            self.counts[..delta].fill(0);
        }
        self.epoch = epoch;
        self.bucket = current;
    }

    pub fn record_at(&mut self, usage: u8, mods: u8, now: u64, epoch: u32) {
        if is_text(usage, mods) {
            self.advance(now, epoch);
            self.counts[0] = self.counts[0].saturating_add(1);
        }
    }

    pub fn sample_at(&mut self, now: u64, epoch: u32, seconds: u8) -> u16 {
        self.advance(now, epoch);
        // Only completed buckets count. A key exactly on a tick belongs to
        // the next sample regardless of which task happened to run first.
        let seconds = seconds.clamp(1, 5) as usize;
        let sum: u16 = self.counts[1..=4 * seconds].iter().map(|&n| n as u16).sum();
        sum * 12 / seconds as u16
    }
}

pub fn sample_ui(now: u64, epoch: u32, seconds: u8, ui: &core::sync::atomic::AtomicU16) -> u16 {
    let speed = STREAM.lock(|s| s.borrow_mut().sample_at(now, epoch, seconds));
    ui.store(speed, core::sync::atomic::Ordering::Relaxed);
    speed
}

/// Register a HID slot by input owner. The switch may already be registered
/// when recovering a link. Its duplicate DOWN cannot earn another WPM/XP.
pub(crate) fn register<E: Copy, P: PartialEq>(
    owners: &mut [Option<E>; 6],
    codes: &mut [HidKeyCode; 6],
    event: E,
    key: HidKeyCode,
    pos: fn(E) -> P,
    countable: bool,
    pending: &mut Option<usize>,
) -> Option<usize> {
    let owner = owners
        .iter()
        .position(|k| k.is_some_and(|e| pos(e) == pos(event)));
    let slot = owner.or_else(|| codes.iter().position(|&k| k == HidKeyCode::No))?;
    if owner.is_none() && countable {
        *pending = Some(slot);
    }
    owners[slot] = Some(event);
    codes[slot] = key;
    Some(slot)
}

/// Resolve the pending press after Key Overrides. XP and WPM observe the
/// same distinct HID usage. NumLock filtering is opt-in for host portability.
pub fn record_report(
    pending: &mut Option<usize>,
    keys: &[u8; 6],
    mods: u8,
    leds: u8,
    respect_numlock: bool,
    now: u64,
    epoch: u32,
) -> Option<u8> {
    let slot = pending.take()?;
    let usage = keys[slot];
    if usage == 0
        || (respect_numlock && leds & 1 == 0 && (89..=99).contains(&usage))
        || keys
            .iter()
            .enumerate()
            .any(|(i, k)| i != slot && *k == usage)
    {
        return None;
    }
    STREAM.lock(|s| s.borrow_mut().record_at(usage, mods, now, epoch));
    Some(usage)
}

pub fn is_text(usage: u8, mods: u8) -> bool {
    // Letters, digits, space, punctuation, keypad operators and digits.
    // Ignore Ctrl/GUI/left Alt shortcuts, but permit Ctrl+AltGr text entry.
    if mods & 0x8c != 0 || (mods & 0x11 != 0 && mods & 0x40 == 0) {
        return false;
    }
    matches!(usage,4..=39|44..=56|84..=87|89..=100|103|133..=134)
}

//! LEFT-authoritative progress with a volatile RIGHT presentation mirror.
pub use crate::panda_stats_model::{Progress, Snapshot, achievement_label, level, set_duration};
use crate::panda_stats_model::{State, age_snapshot};
use core::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed},
};
use embassy_sync::{blocking_mutex::Mutex, signal::Signal};
const EMPTY: Progress = Progress {
    days: [crate::panda_stats_model::Day::EMPTY; 4],
    link: [0; 11],
    options: [0; 16],
    left_keys: 0,
    right_keys: 0,
    gesture_rate: 0,
    physical: 0,
    total: 0,
    lifetime_secs: 0,
    best: 0,
    achievements: 0,
    page: 0,
};
static STATE: Mutex<crate::RawMutex, RefCell<State>> = Mutex::new(RefCell::new(State::new()));
static STORED: Mutex<crate::RawMutex, Cell<Progress>> = Mutex::new(Cell::new(EMPTY));
#[cfg(feature = "storage")]
static CURSOR: Mutex<crate::RawMutex, Cell<Option<crate::panda_stats_record::Located>>> =
    Mutex::new(Cell::new(None));
static LAST_CHANGE: AtomicU32 = AtomicU32::new(0);
static IDLE_FLUSH: AtomicBool = AtomicBool::new(false);
pub static WRITES: AtomicU32 = AtomicU32::new(0);
pub static ERRORS: AtomicU32 = AtomicU32::new(0);
static REMOTE: Mutex<crate::RawMutex, Cell<Option<(Snapshot, u32)>>> = Mutex::new(Cell::new(None));
static PRIMARY: AtomicBool = AtomicBool::new(false);
static LOADED: AtomicBool = AtomicBool::new(false);
static APPLIED: AtomicBool = AtomicBool::new(false);
static RESET_PENDING: AtomicBool = AtomicBool::new(false);
static RESET_EPOCH: AtomicU32 = AtomicU32::new(0);
static LAST_ATTEMPT: AtomicU32 = AtomicU32::new(0);
/// 0 idle, 1 queued, 2 saved, 3 failed. A reset is durable only after state 2.
pub static SAVE_STATE: AtomicU8 = AtomicU8::new(0);
pub(crate) static CHECKPOINT: Signal<crate::RawMutex, ()> = Signal::new();
fn now() -> u32 {
    embassy_time::Instant::now().as_millis() as u32
}
pub fn set_gesture_rate(value: u8) {
    let value = value.min(3);
    crate::panda_system::GESTURE_RATE.store(value, Relaxed);
    STATE.lock(|s| s.borrow_mut().progress.gesture_rate = value);
    changed(now());
}
pub fn set_primary(primary: bool) {
    PRIMARY.store(primary, Relaxed);
    if primary && LOADED.load(Relaxed) && !APPLIED.swap(true, Relaxed) {
        let progress = STORED.lock(|value| value.get());
        crate::panda_link::restore(progress.link);
        crate::panda_prefs::restore_extra(progress.options);
        crate::panda_system::GESTURE_RATE.store(progress.gesture_rate, Relaxed);
        STATE.lock(|state| state.borrow_mut().restore(progress));
    }
}
fn due(now: u32, idle: bool) {
    if !PRIMARY.load(Relaxed) {
        return;
    }
    let changed = !LOADED.load(Relaxed)
        || RESET_PENDING.load(Relaxed)
        || STATE.lock(|state| state.borrow().progress) != STORED.lock(|stored| stored.get());
    let elapsed = now.wrapping_sub(LAST_ATTEMPT.load(Relaxed));
    if changed && (elapsed >= 60_000 || idle) {
        LAST_ATTEMPT.store(now, Relaxed);
        SAVE_STATE.store(1, Relaxed);
        CHECKPOINT.signal(());
    }
}
pub fn before_sleep() {
    if PRIMARY.load(Relaxed) {
        let time = now();
        STATE.lock(|state| state.borrow_mut().advance(time));
        due(time, true);
    }
}
fn changed(time: u32) {
    LAST_CHANGE.store(time, Relaxed);
    IDLE_FLUSH.store(true, Relaxed);
}

/// Called by the existing WPM task even with OLED off and RIGHT disconnected.
pub fn tick(time: u32) {
    if !PRIMARY.load(Relaxed) {
        return;
    }
    STATE.lock(|state| state.borrow_mut().advance(time));
    let age = time.wrapping_sub(LAST_CHANGE.load(Relaxed));
    let idle = (55_000..=i32::MAX as u32).contains(&age) && IDLE_FLUSH.swap(false, Relaxed);
    due(time, idle);
}
pub fn resync_key(row: u8, col: u8, pressed: bool, time: u32) {
    STATE.lock(|s| s.borrow_mut().resync_key(row, col, pressed, time));
}
pub fn key(row: u8, col: u8, pressed: bool, time: u32) {
    STATE.lock(|state| state.borrow_mut().key(row, col, pressed, time));
    if pressed {
        changed(time);
    }
}
pub fn encoder(id: u8, clockwise: bool, pressed: bool, time: u32) {
    STATE.lock(|state| state.borrow_mut().encoder(id, clockwise, pressed, time));
}
pub fn record(usage: u8, mods: u8, time: u32) {
    if PRIMARY.load(Relaxed) {
        STATE.lock(|state| {
            state
                .borrow_mut()
                .record(usage, crate::panda_wpm::is_text(usage, mods), time)
        });
        changed(time);
    }
}
// Only the PC knows local civil time. Never assign undated input to a guessed day.
pub fn sync_day(day: u32, seconds: u32) -> bool {
    if !(1..=65534).contains(&day) || seconds >= 86400 || !APPLIED.load(Relaxed) {
        return false;
    }
    let t = now();
    STATE.lock(|s| {
        let mut s = s.borrow_mut();
        s.advance(t);
        s.set_clock(day as u16, seconds * 1000);
    });
    changed(t);
    true
}
pub fn activity_page(page: u8, out: &mut [u8; 32]) -> bool {
    STATE.lock(|s| {
        let s = s.borrow();
        out[3] = s.dated() as u8;
        match page {
            1..=2 => {
                for (i, d) in s.progress.days[usize::from(page - 1) * 2..]
                    .iter()
                    .take(2)
                    .enumerate()
                {
                    d.encode(&mut out[4 + i * 13..]);
                }
            }
            3..=12 => {
                for (i, n) in s.heat[usize::from(page - 3) * 6..]
                    .iter()
                    .take(6)
                    .enumerate()
                {
                    out[4 + i * 4..8 + i * 4].copy_from_slice(&n.to_le_bytes());
                }
            }
            _ => return false,
        }
        true
    })
}
pub fn set_link(data: [u8; 11]) {
    STATE.lock(|s| s.borrow_mut().progress.link = data);
    changed(now());
}
pub fn set_options(options: [u8; 16]) {
    STATE.lock(|s| s.borrow_mut().progress.options = options);
    changed(now());
}
pub fn current_page() -> u8 {
    STATE.lock(|s| s.borrow().progress.page)
}
pub fn set_page(page: u8) {
    STATE.lock(|state| {
        let mut s = state.borrow_mut();
        s.progress.page = page.min(7);
        s.revision = s.revision.wrapping_add(1);
    });
    changed(now());
}
pub fn change_page(next: bool) {
    let old = STATE.lock(|s| s.borrow().progress.page);
    set_page(crate::panda_prefs::next_page(old, next));
    changed(now());
}
pub fn unlocked() -> u8 {
    crate::panda_stats_model::unlocked(snapshot(now()).total)
}
pub fn revision() -> u32 {
    STATE.lock(|state| state.borrow().revision)
}
pub fn snapshot(time: u32) -> Snapshot {
    let local = STATE.lock(|state| state.borrow_mut().snapshot(time));
    if PRIMARY.load(Relaxed) {
        return local;
    }
    let mut remote = REMOTE.lock(|remote| remote.get()).map_or_else(
        || Snapshot {
            level: 1,
            xp_next: 10_000,
            paw_left_ms: 255,
            paw_right_ms: 255,
            ..Snapshot::default()
        },
        |(snapshot, received)| age_snapshot(snapshot, time.wrapping_sub(received)),
    );
    // Local RIGHT input can animate before its round trip through LEFT.
    remote.paws |= local.paws & 2;
    remote
}
pub fn receive(snapshot: Snapshot, time: u32) {
    if !PRIMARY.load(Relaxed) {
        REMOTE.lock(|remote| remote.set(Some((snapshot, time))));
    }
}
pub fn right_disconnected() {
    STATE.lock(|state| state.borrow_mut().release_right());
    if !PRIMARY.load(Relaxed) {
        REMOTE.lock(|remote| {
            if let Some((mut snapshot, time)) = remote.get() {
                snapshot.paws = 0;
                snapshot.held_paws = 0;
                snapshot.paw_left_ms = 255;
                snapshot.paw_right_ms = 255;
                snapshot.action = 0;
                snapshot.action_ms = 0;
                snapshot.award = 0;
                snapshot.award_ms = 0;
                remote.set(Some((snapshot, time)));
            }
        });
    }
}
pub fn reset() {
    if !PRIMARY.load(Relaxed) {
        return;
    }
    let time = now();
    STATE.lock(|state| state.borrow_mut().reset(time));
    APPLIED.store(true, Relaxed);
    LOADED.store(true, Relaxed);
    RESET_EPOCH.fetch_add(1, Relaxed);
    RESET_PENDING.store(true, Relaxed);
    SAVE_STATE.store(1, Relaxed);
    IDLE_FLUSH.store(false, Relaxed);
    LAST_ATTEMPT.store(time, Relaxed);
    CHECKPOINT.signal(());
}
#[cfg(feature = "storage")]
pub async fn restore<F: embedded_storage_async::nor_flash::ReadNorFlash>(flash: &mut F) -> bool {
    CURSOR.lock(|cursor| cursor.set(None));
    let Ok(latest) = crate::panda_stats_record::scan(flash).await else {
        ERRORS.fetch_add(1, Relaxed);
        SAVE_STATE.store(3, Relaxed);
        return false;
    };
    CURSOR.lock(|cursor| cursor.set(latest));
    let progress = latest.map_or(EMPTY, |record| record.progress);
    STORED.lock(|stored| stored.set(progress));
    LOADED.store(true, Relaxed);
    if PRIMARY.load(Relaxed) && !APPLIED.swap(true, Relaxed) {
        crate::panda_link::restore(progress.link);
        crate::panda_prefs::restore_extra(progress.options);
        crate::panda_system::GESTURE_RATE.store(progress.gesture_rate, Relaxed);
        STATE.lock(|state| state.borrow_mut().restore(progress));
    }
    true
}
#[cfg(feature = "storage")]
pub async fn checkpoint<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    time: u32,
) -> bool {
    if !PRIMARY.load(Relaxed) {
        return true;
    }
    if !LOADED.load(Relaxed) && !restore(flash).await {
        return false;
    }
    let epoch = RESET_EPOCH.load(Relaxed);
    let progress = STATE.lock(|state| {
        let mut state = state.borrow_mut();
        state.advance(time);
        state.progress
    });
    LAST_ATTEMPT.store(time, Relaxed);
    let mut cursor = CURSOR.lock(|entry| entry.take());
    let mut wrote = false;
    match crate::panda_stats_record::append_tracked(flash, progress, &mut cursor, &mut wrote).await
    {
        Ok(true) => {
            if wrote {
                WRITES.fetch_add(1, Relaxed);
            }
            CURSOR.lock(|entry| entry.set(cursor));
            STORED.lock(|stored| stored.set(progress));
            if RESET_EPOCH.load(Relaxed) == epoch {
                RESET_PENDING.store(false, Relaxed);
                SAVE_STATE.store(2, Relaxed);
            } else {
                SAVE_STATE.store(1, Relaxed);
                CHECKPOINT.signal(());
            }
            true
        }
        _ => {
            ERRORS.fetch_add(1, Relaxed);
            SAVE_STATE.store(3, Relaxed);
            false
        }
    }
}

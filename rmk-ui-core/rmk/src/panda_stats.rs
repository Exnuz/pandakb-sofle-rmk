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
static OPTIONS_APPLIED: AtomicBool = AtomicBool::new(false);
static LIVE_PAGE: AtomicU8 = AtomicU8::new(0);
static PAGE_COMMAND: Mutex<crate::RawMutex, Cell<Option<u32>>> = Mutex::new(Cell::new(None));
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
pub(crate) fn options_ready() -> bool {
    OPTIONS_APPLIED.load(Relaxed)
}
pub fn set_gesture_rate(value: u8) {
    if !options_ready() {
        return;
    }
    let value = value.min(3);
    crate::panda_system::GESTURE_RATE.store(value, Relaxed);
    // The menu owns the pending value until an explicit settings save.
}
fn with_extra(mut progress: Progress, extra: [u8; 28]) -> Progress {
    progress.gesture_rate = extra[0].min(3);
    progress.options.copy_from_slice(&extra[1..17]);
    progress.link.copy_from_slice(&extra[17..]);
    progress
}

fn allowed(page: u8, mask: u8) -> u8 {
    if page < 8 && mask & (1 << page) != 0 {
        page
    } else {
        0
    }
}

fn install_options(progress: Progress) {
    if !options_ready() {
        crate::panda_link::restore(progress.link);
        crate::panda_prefs::restore_extra(progress.options);
        crate::panda_system::GESTURE_RATE.store(progress.gesture_rate, Relaxed);
        // Reject stale BF and Save All captured while legacy PKS1 was unreadable.
        // Restoration itself is not a user edit and must not set DIRTY.
        crate::panda_system::SYS_REV.fetch_add(1, Relaxed);
        OPTIONS_APPLIED.store(true, Relaxed);
    }
}

pub fn set_primary(primary: bool) {
    PRIMARY.store(primary, Relaxed);
    if !primary {
        return;
    }
    // A verified settings page is independent of the progress scan. A retry
    // must not roll back edits made after the initial settings restore.
    #[cfg(feature = "storage")]
    if let Some(extra) = crate::panda_persist::saved_extra() {
        install_options(with_extra(EMPTY, extra));
    }
    if LOADED.load(Relaxed) && !APPLIED.swap(true, Relaxed) {
        let mut progress = STORED.lock(|value| value.get());
        install_options(progress);
        progress.page = allowed(
            progress.page,
            crate::panda_prefs::page_mask(progress.options),
        );
        LIVE_PAGE.store(
            allowed(progress.page, crate::panda_prefs::extra()[7]),
            Relaxed,
        );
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
    STATE.lock(|state| {
        let mut s = state.borrow_mut();
        s.advance(time);
        #[cfg(target_arch = "arm")]
        if s.take_notification() {
            crate::panda_lighting::OLED_WAKE.signal(());
        }
    });
    let age = time.wrapping_sub(LAST_CHANGE.load(Relaxed));
    let idle = (55_000..=i32::MAX as u32).contains(&age) && IDLE_FLUSH.swap(false, Relaxed);
    due(time, idle);
}
pub fn resync_key(row: u8, col: u8, pressed: bool, time: u32) {
    STATE.lock(|s| s.borrow_mut().resync_key(row, col, pressed, time));
}
pub fn key(row: u8, col: u8, pressed: bool, time: u32) {
    #[cfg(target_arch = "arm")]
    if pressed && row < 10 && col < 6 {
        crate::panda_history::hit(row * 6 + col);
    }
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
// Page zero freezes one session. A second reader or a reset invalidates
// the previous generation, so clients can reject a mixed response.
struct Activity {
    generation: u16,
    dated: bool,
    days: [crate::panda_stats_model::Day; 4],
    heat: [u32; 60],
}
static ACTIVITY: Mutex<crate::RawMutex, RefCell<Activity>> = Mutex::new(RefCell::new(Activity {
    generation: 0,
    dated: false,
    days: EMPTY.days,
    heat: [0; 60],
}));
pub fn freeze_activity() -> u32 {
    let (dated, days, heat) = STATE.lock(|s| {
        let s = s.borrow();
        (s.dated(), s.progress.days, s.heat)
    });
    ACTIVITY.lock(|s| {
        let mut s = s.borrow_mut();
        s.generation = s.generation.wrapping_add(1).max(1);
        s.dated = dated;
        s.days = days;
        s.heat = heat;
        s.generation as u32
    })
}
pub fn activity_page(page: u8, out: &mut [u8; 32]) -> bool {
    if ACTIVITY.lock(|s| s.borrow().generation == 0) {
        freeze_activity();
    }
    ACTIVITY.lock(|s| {
        let s = s.borrow();
        out[3] = s.dated as u8;
        out[30..].copy_from_slice(&s.generation.to_le_bytes());
        match page {
            1..=2 => {
                for (i, d) in s.days[usize::from(page - 1) * 2..]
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
pub fn current_page() -> u8 {
    LIVE_PAGE.load(Relaxed)
}
#[cfg(feature = "storage")]
pub(crate) fn settings_committed() {
    if let Some(extra) = crate::panda_persist::saved_extra() {
        STATE.lock(|state| {
            let mut s = state.borrow_mut();
            s.progress = with_extra(s.progress, extra);
            let mask = crate::panda_prefs::page_mask(s.progress.options);
            if mask == crate::panda_prefs::extra()[7] {
                s.progress.page = current_page();
            }
            s.progress.page = allowed(s.progress.page, mask);
        });
    }
}
pub fn preview_page() {
    // A B4 preview may hide a page temporarily. Reverting the mask must
    // reveal the original choice without waiting for a reboot.
    let live_mask = crate::panda_prefs::extra()[7];
    STATE.lock(|state| {
        let mut s = state.borrow_mut();
        let page = if live_mask == crate::panda_prefs::page_mask(s.progress.options) {
            s.progress.page
        } else {
            current_page()
        };
        LIVE_PAGE.store(allowed(page, live_mask), Relaxed);
        s.revision = s.revision.wrapping_add(1);
    });
}
pub fn auto_page(page: u8) {
    let mask = crate::panda_prefs::extra()[7];
    let page = allowed(page, mask);
    LIVE_PAGE.store(page, Relaxed);
    STATE.lock(|state| {
        let mut s = state.borrow_mut();
        if mask == crate::panda_prefs::page_mask(s.progress.options) {
            s.progress.page = page;
        }
        s.revision = s.revision.wrapping_add(1);
    });
    changed(now());
}
pub fn set_page(page: u8) {
    if !APPLIED.load(Relaxed) {
        return;
    }
    auto_page(page);
    PAGE_COMMAND.lock(|v| v.set(Some(now())));
}
pub fn page_requested(time: u32) -> bool {
    PAGE_COMMAND.lock(|v| {
        let fresh = v.get().is_some_and(|at| time.wrapping_sub(at) < 1600);
        if !fresh {
            v.set(None);
        }
        fresh
    })
}
pub(crate) fn wake_page(local: u32) {
    PAGE_COMMAND.lock(|v| v.set(Some(local)));
}
/// Use RIGHT local time for the panel only. Never wake RGB or propagate
/// ordinary LEFT input while timers are configured independently.
pub fn panel_activity(time: u32, last: u32) -> u32 {
    if PRIMARY.load(Relaxed) {
        return last;
    }
    PAGE_COMMAND.lock(|v| {
        if let Some(at) = v.get() {
            let age = time.wrapping_sub(at);
            if age < 900_000 {
                if age < time.wrapping_sub(last) {
                    return at;
                }
            } else {
                v.set(None);
            }
        }
        last
    })
}
pub fn change_page(next: bool) {
    set_page(crate::panda_prefs::next_page(current_page(), next));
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
        return Snapshot {
            page: current_page(),
            ..local
        };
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
        let previous = REMOTE.lock(|remote| remote.replace(Some((snapshot, time))));
        if previous.is_none_or(|(old, _)| {
            old.page != snapshot.page
                || old.award != snapshot.award
                || old.award_value != snapshot.award_value
        }) {
            #[cfg(target_arch = "arm")]
            crate::panda_lighting::OLED_WAKE.signal(());
        }
    }
}
pub fn reset_epoch() -> u32 {
    RESET_EPOCH.load(Relaxed)
}
pub fn telemetry_ready() -> bool {
    PRIMARY.load(Relaxed)
        || REMOTE.lock(|v| {
            v.get()
                .is_some_and(|(_, at)| now().wrapping_sub(at) <= 6500)
        })
}
pub fn reset_remote() {
    if !PRIMARY.load(Relaxed) {
        REMOTE.lock(|r| r.set(None));
        RESET_EPOCH.fetch_add(1, Relaxed);
        #[cfg(target_arch = "arm")]
        crate::panda_ui::WPM.store(0, Relaxed);
    }
}
pub fn reset_peak() {
    STATE.lock(|s| s.borrow_mut().reset_peak());
}
pub fn right_disconnected() {
    PAGE_COMMAND.lock(|v| v.set(None));
    STATE.lock(|state| state.borrow_mut().release_right());
    if !PRIMARY.load(Relaxed) {
        reset_remote();
    }
}
pub fn reset() {
    if !PRIMARY.load(Relaxed) {
        return;
    }
    if !LOADED.load(Relaxed) {
        SAVE_STATE.store(3, Relaxed);
        CHECKPOINT.signal(());
        return;
    }
    let time = now();
    STATE.lock(|state| state.borrow_mut().reset(time));
    LIVE_PAGE.store(0, Relaxed);
    APPLIED.store(true, Relaxed);
    LOADED.store(true, Relaxed);
    freeze_activity();
    RESET_EPOCH.fetch_add(1, Relaxed);
    #[cfg(target_arch = "arm")]
    {
        crate::panda_ui::WPM.store(0, Relaxed);
        crate::panda_history::clear_hits();
        crate::panda_history::reset_sender();
    }
    RESET_PENDING.store(true, Relaxed);
    SAVE_STATE.store(1, Relaxed);
    IDLE_FLUSH.store(false, Relaxed);
    LAST_ATTEMPT.store(time, Relaxed);
    CHECKPOINT.signal(());
}
#[cfg(feature = "storage")]
pub async fn restore<F: embedded_storage_async::nor_flash::ReadNorFlash>(flash: &mut F) -> bool {
    if PRIMARY.load(Relaxed) {
        set_primary(true);
    }
    CURSOR.lock(|cursor| cursor.set(None));
    let Ok(latest) = crate::panda_stats_record::scan(flash).await else {
        ERRORS.fetch_add(1, Relaxed);
        SAVE_STATE.store(3, Relaxed);
        return false;
    };
    CURSOR.lock(|cursor| cursor.set(latest));
    let mut progress = latest.map_or(EMPTY, |record| record.progress);
    if let Some(extra) = crate::panda_persist::saved_extra() {
        progress = with_extra(progress, extra);
    }
    STORED.lock(|stored| stored.set(progress));
    LOADED.store(true, Relaxed);
    if PRIMARY.load(Relaxed) {
        set_primary(true);
    }
    true
}
#[cfg(feature = "storage")]
pub async fn checkpoint<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    time: u32,
) -> bool {
    write_progress(flash, time, crate::panda_persist::saved_extra()).await
}
#[cfg(feature = "storage")]
pub(crate) async fn checkpoint_extra<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    time: u32,
    extra: [u8; 28],
) -> bool {
    PRIMARY.load(Relaxed) && write_progress(flash, time, Some(extra)).await
}
#[cfg(feature = "storage")]
async fn write_progress<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    time: u32,
    extra: Option<[u8; 28]>,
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
        if let Some(extra) = extra {
            state.progress = with_extra(state.progress, extra);
        }
        let mask = crate::panda_prefs::page_mask(state.progress.options);
        state.progress.page = allowed(
            if mask == crate::panda_prefs::extra()[7] {
                current_page()
            } else {
                state.progress.page
            },
            mask,
        );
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

pub fn live_matrix() -> (u64, u8) {
    STATE.lock(|state| state.borrow().live_matrix())
}

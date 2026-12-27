//! Production statistics model/journal, with deterministic power-loss injection.
#![allow(dead_code, unused_imports)]
extern crate self as embassy_time;
type RawMutex = embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
static CLOCK: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub struct Instant(u32);
impl Instant {
    pub fn now() -> Self {
        Self(CLOCK.load(core::sync::atomic::Ordering::Relaxed))
    }
    pub fn as_millis(&self) -> u64 {
        self.0 as u64
    }
}
#[path = "../../rmk-ui-core/rmk/src/panda_stats_record.rs"]
mod journal;
#[path = "../../rmk-ui-core/rmk/src/panda_stats.rs"]
mod panda_stats;
mod panda_persist {
    pub static SAVED: std::sync::Mutex<Option<[u8; 28]>> = std::sync::Mutex::new(None);
    pub fn saved_extra() -> Option<[u8; 28]> {
        *SAVED.lock().unwrap()
    }
}
mod panda_link {
    pub fn restore(_: [u8; 11]) {}
}
mod panda_prefs {
    pub static MASK: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(255);
    pub fn page_mask(v: [u8; 16]) -> u8 {
        if v[7] & 1 == 0 { 255 } else { v[7] }
    }
    pub fn extra() -> [u8; 16] {
        let mut v = [0; 16];
        v[7] = MASK.load(core::sync::atomic::Ordering::Relaxed);
        v
    }
    pub fn restore_extra(v: [u8; 16]) {
        MASK.store(page_mask(v), core::sync::atomic::Ordering::Relaxed);
    }
    pub fn next_page(page: u8, next: bool) -> u8 {
        (page + if next { 1 } else { 7 }) % 8
    }
}
mod panda_system {
    pub static SYS_REV: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(0);
    pub static GESTURE_RATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
}
#[path = "../../rmk-ui-core/rmk/src/panda_stats_model.rs"]
mod panda_stats_model;
#[path = "../../rmk-ui-core/rmk/src/panda_wpm.rs"]
mod panda_wpm;
use journal as panda_stats_record;
#[path = "../../rmk-ui-core/rmk/src/panda_record.rs"]
mod panda_record;
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use panda_stats_model::{Progress, RemoteRx, Snapshot, State};
fn block_on<F: core::future::Future>(f: F) -> F::Output {
    let mut f = core::pin::pin!(f);
    let mut cx = core::task::Context::from_waker(std::task::Waker::noop());
    match f.as_mut().poll(&mut cx) {
        core::task::Poll::Ready(v) => v,
        _ => panic!("unexpected wait"),
    }
}
#[derive(Clone, Copy, Debug)]
struct Fault;
impl embedded_storage::nor_flash::NorFlashError for Fault {
    fn kind(&self) -> embedded_storage::nor_flash::NorFlashErrorKind {
        embedded_storage::nor_flash::NorFlashErrorKind::Other
    }
}
#[derive(Clone)]
struct Flash {
    data: Vec<u8>,
    budget: usize,
    operations: usize,
    reads: usize,
    erases: [usize; 4],
    fail_after_commit: bool,
}
impl Flash {
    fn new() -> Self {
        Self {
            data: vec![255; 16384],
            budget: usize::MAX,
            operations: 0,
            reads: 0,
            erases: [0; 4],
            fail_after_commit: false,
        }
    }
    fn at(&self, offset: u32, len: usize) -> usize {
        assert!(offset >= journal::BASE);
        let at = (offset - journal::BASE) as usize;
        assert!(at + len <= self.data.len());
        at
    }
}
impl embedded_storage::nor_flash::ErrorType for Flash {
    type Error = Fault;
}
impl ReadNorFlash for Flash {
    const READ_SIZE: usize = 1;
    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Fault> {
        let at = self.at(offset, bytes.len());
        if self.reads == usize::MAX {
            return Err(Fault);
        }
        self.reads += 1;
        bytes.copy_from_slice(&self.data[at..at + bytes.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        1024 * 1024
    }
}
impl NorFlash for Flash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Fault> {
        assert_eq!(offset % 4, 0);
        assert_eq!(bytes.len() % 4, 0);
        let at = self.at(offset, bytes.len());
        self.operations += 1;
        for (i, byte) in bytes.iter().enumerate() {
            if self.budget == 0 {
                return Err(Fault);
            }
            self.budget -= 1;
            assert_eq!(self.data[at + i] & byte, *byte);
            self.data[at + i] &= byte;
        }
        if self.fail_after_commit && bytes.len() == 4 {
            self.fail_after_commit = false;
            return Err(Fault);
        }
        Ok(())
    }
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Fault> {
        let at = self.at(from, (to - from) as usize);
        assert_eq!(at % 4096, 0);
        assert_eq!(to - from, 4096);
        self.operations += 1;
        self.erases[at / 4096] += 1;
        for i in at..at + 4096 {
            if self.budget == 0 {
                return Err(Fault);
            }
            self.budget -= 1;
            self.data[i] = 255;
        }
        Ok(())
    }
}
fn progress(n: u32) -> Progress {
    Progress {
        days: Default::default(),
        physical: n.saturating_mul(2),
        total: n,
        lifetime_secs: n / 5,
        best: 80,
        achievements: 7,
        page: 2,
        left_keys: n,
        right_keys: 0,
        gesture_rate: 0,
        link: [0; 11],
        options: [0; 16],
    }
}
#[test]
fn physical_paws_dedup_and_text_are_independent() {
    let mut s = State::new();
    s.key(1, 1, true, 1);
    s.key(1, 1, true, 2);
    s.key(8, 3, true, 3);
    s.record(4, true, 3);
    let v = s.snapshot(4);
    assert_eq!((v.physical, v.total, v.paws), (2, 1, 3));
    s.key(1, 1, false, 5);
    s.release_right();
    assert_eq!(s.snapshot(200).paws, 0);
    s.key(8, 3, true, 201);
    assert_eq!(s.progress.physical, 3);
}
#[test]
fn level_and_unlock_thresholds() {
    assert_eq!(panda_stats_model::level(0), 1);
    assert_eq!(panda_stats_model::level(9999), 1);
    assert_eq!(panda_stats_model::level(10000), 2);
    for (level, gear) in [(20, 1), (30, 2), (50, 3), (100, 4)] {
        assert_eq!(
            panda_stats_model::unlocked((level - 1) * 10000 - 1),
            gear - 1
        );
        assert_eq!(panda_stats_model::unlocked((level - 1) * 10000), gear);
    }
}
#[test]
fn complete_minute_precedes_eviction_and_running_sum_matches_reference() {
    let mut s = State::new();
    let mut times = Vec::new();
    let mut best = 0;
    for sec in 0..180 {
        for k in 0..(sec % 8 + 1) {
            let time = sec * 1000 + k * 50;
            s.record(4, true, time);
            times.push(time);
        }
        let now = (sec + 1) * 1000;
        s.advance(now);
        if sec < 59 {
            assert_eq!(s.progress.best, 0);
        } else {
            let expected = times
                .iter()
                .filter(|&&t| t >= now - 60000 && t < now)
                .count()
                / 5;
            best = best.max(expected as u16);
            assert_eq!(s.progress.best, best);
        }
    }
    assert!(s.progress.best > 0);
}
#[test]
fn stale_snapshot_and_missing_ticks_do_not_erase_records() {
    for stale in [false, true] {
        let mut s = State::new();
        for i in 0..300 {
            s.record(4, true, 1000 + i * 100);
        }
        if stale {
            s.snapshot(30899);
        }
        assert_eq!(s.snapshot(30901).best, 0);
        let snap = s.snapshot(95000);
        assert_eq!((snap.best, snap.active_secs), (60, 34));
        assert_eq!(s.snapshot(155000).best, 60);
    }
}
#[test]
fn journal_fast_path_and_uncertain_retry() {
    let mut flash = Flash::new();
    let mut cursor = None;
    assert!(block_on(journal::append_cached(&mut flash, progress(1), &mut cursor)).unwrap());
    flash.reads = 0;
    assert!(block_on(journal::append_cached(&mut flash, progress(2), &mut cursor)).unwrap());
    assert_eq!(flash.reads, 2);
    flash.fail_after_commit = true;
    assert!(block_on(journal::append_cached(&mut flash, progress(3), &mut cursor)).is_err());
    assert!(cursor.is_none());
    flash.reads = 0;
    let mut wrote = true;
    assert!(
        block_on(journal::append_tracked(
            &mut flash,
            progress(3),
            &mut cursor,
            &mut wrote
        ))
        .unwrap()
    );
    assert!(!wrote);
    assert_eq!(flash.reads, journal::SLOTS);
    assert_eq!(cursor.unwrap().sequence, 3);
}
#[test]
fn exactly_first_minute_is_counted() {
    let mut s = State::new();
    for _ in 0..300 {
        s.record(4, true, 0);
    }
    assert_eq!(s.snapshot(59999).best, 0);
    assert_eq!(s.snapshot(60000).best, 60);
    assert_eq!(s.snapshot(61000).best, 60);
}
#[test]
fn active_time_pauses_and_wraps() {
    let mut s = State::new();
    s.reset(u32::MAX - 1000);
    s.record(4, true, u32::MAX - 1000);
    s.advance(1000);
    assert_eq!(s.active_secs, 2);
    s.advance(10000);
    assert_eq!(s.active_secs, 5);
    s.advance(20000);
    assert_eq!(s.active_secs, 5);
    s.record(4, true, 20000);
    s.advance(21000);
    assert_eq!(s.active_secs, 6);
}
#[test]
fn restore_merges_early_input_and_reset_clears_all() {
    let mut s = State::new();
    s.key(0, 0, true, 0);
    s.record(4, true, 0);
    s.advance(2000);
    s.restore(progress(50));
    assert_eq!(
        (
            s.progress.total,
            s.progress.physical,
            s.progress.lifetime_secs
        ),
        (51, 101, 12)
    );
    s.reset(3000);
    assert_eq!(s.progress, Progress::default());
    assert_eq!(s.snapshot(3000).level, 1);
}
#[test]
fn actions_awards_age_and_reset() {
    let mut s = State::new();
    s.progress.total = 9999;
    s.progress.achievements = 1;
    s.record(44, true, 10);
    let v = s.snapshot(10);
    assert_eq!((v.award, v.award_value, v.action), (1, 2, 1));
    let v = panda_stats_model::age_snapshot(v, 3500);
    assert_eq!((v.action, v.action_ms, v.award, v.award_ms), (0, 0, 0, 0));
    s.encoder(1, false, true, 4000);
    assert_eq!(s.snapshot(4000).action, 4);
    assert_eq!(s.snapshot(4500).action, 0);
}
#[test]
fn remote_pair_requires_same_epoch_rejects_stale_and_handles_wrap() {
    let mut rx = RemoteRx::new();
    let core = Snapshot {
        total: 500,
        session: 3,
        page: 2,
        ..Default::default()
    };
    assert!(rx.core(65535, core).is_none());
    let (v, t) = rx.live(65535, 800, 4, 1, 2, 100, 50).unwrap();
    assert_eq!((v.total, v.physical, v.award, t), (500, 800, 1, 50));
    assert!(rx.live(65535, 900, 5, 0, 0, 0, 60).is_none());
    assert!(rx.live(0, 1000, 6, 0, 0, 0, 70).is_none());
    assert!(rx.core(65534, core).is_none());
    let (v, _) = rx.core(0, core).unwrap();
    assert_eq!((v.physical, v.award), (1000, 0));
}
#[test]
fn journal_roundtrip_crc_marker_and_version() {
    let p = progress(u32::MAX);
    let bytes = journal::encode(p, u32::MAX);
    assert_eq!(journal::decode(&bytes), Some((u32::MAX, p)));
    for index in 0..124 {
        let mut broken = bytes;
        broken[index] ^= 1;
        assert_eq!(journal::decode(&broken), None, "{index}");
    }
    let mut uncommitted = bytes;
    uncommitted[124..].fill(255);
    assert_eq!(journal::decode(&uncommitted), None);
}
#[test]
fn journal_power_loss_at_every_initial_commit_byte() {
    for cut in 0..=4224 {
        let mut flash = Flash::new();
        flash.budget = cut;
        let _ = block_on(journal::append(&mut flash, progress(1)));
        let loaded = block_on(journal::scan(&mut flash)).unwrap();
        assert!(loaded.is_none() || loaded.unwrap().progress == progress(1));
        flash.budget = usize::MAX;
        assert!(block_on(journal::append(&mut flash, progress(2))).unwrap());
        assert_eq!(
            block_on(journal::scan(&mut flash))
                .unwrap()
                .unwrap()
                .progress,
            progress(2)
        );
    }
}
#[test]
fn interrupted_recycle_never_erases_latest_commit() {
    let mut base = Flash::new();
    for n in 1..=128 {
        assert!(block_on(journal::append(&mut base, progress(n))).unwrap());
    }
    for cut in [
        0, 1, 100, 2048, 4095, 4096, 4097, 4131, 4132, 4135, 4136, 4139, 4140, 4143, 4144, 4172,
        4219, 4220, 4221, 4222, 4223, 4224,
    ] {
        let mut flash = base.clone();
        flash.budget = cut;
        let _ = block_on(journal::append(&mut flash, progress(129)));
        let p = block_on(journal::scan(&mut flash))
            .unwrap()
            .unwrap()
            .progress;
        assert!(p == progress(128) || p == progress(129));
        flash.budget = usize::MAX;
        assert!(block_on(journal::append(&mut flash, progress(130))).unwrap());
        assert_eq!(
            block_on(journal::scan(&mut flash))
                .unwrap()
                .unwrap()
                .progress,
            progress(130)
        );
    }
}
#[test]
fn wear_spread_dedup_and_uncertain_commit_retry() {
    let mut flash = Flash::new();
    for n in 1..=512 {
        assert!(block_on(journal::append(&mut flash, progress(n))).unwrap());
    }
    assert_eq!(flash.erases, [4; 4]);
    let operations = flash.operations;
    assert!(block_on(journal::append(&mut flash, progress(512))).unwrap());
    assert_eq!(flash.operations, operations);
    flash.fail_after_commit = true;
    assert!(block_on(journal::append(&mut flash, progress(513))).is_err());
    let seq = block_on(journal::scan(&mut flash))
        .unwrap()
        .unwrap()
        .sequence;
    assert!(block_on(journal::append(&mut flash, progress(514))).unwrap());
    assert_eq!(
        block_on(journal::scan(&mut flash))
            .unwrap()
            .unwrap()
            .sequence,
        seq.wrapping_add(1)
    );
}
#[test]
fn sequence_wrap_and_reset_progress_are_not_rolled_back() {
    let mut flash = Flash::new();
    flash.data[..128].copy_from_slice(&journal::encode(progress(50), u32::MAX));
    assert!(block_on(journal::append(&mut flash, Progress::default())).unwrap());
    let latest = block_on(journal::scan(&mut flash)).unwrap().unwrap();
    assert_eq!((latest.sequence, latest.progress), (0, Progress::default()));
}

#[test]
fn runtime_primary_restore_manual_save_reset_and_remote_mirror() {
    let mut flash = Flash::new();
    assert!(block_on(journal::append(&mut flash, progress(500))).unwrap());
    use core::sync::atomic::Ordering::Relaxed;
    let mut extra = [0; 28];
    extra[0] = 2;
    extra[8] = 1;
    flash.reads = usize::MAX;
    panda_stats::set_primary(true);
    assert!(!block_on(panda_stats::restore(&mut flash)));
    assert!(!panda_stats::options_ready());
    panda_stats::set_gesture_rate(3);
    assert_eq!(panda_system::GESTURE_RATE.load(Relaxed), 0);
    assert_eq!(panda_system::SYS_REV.load(Relaxed), 0);
    panda_stats::set_primary(false);
    *panda_persist::SAVED.lock().unwrap() = Some(extra);
    flash.reads = usize::MAX;
    assert!(!block_on(panda_stats::restore(&mut flash)));
    panda_stats::set_primary(true);
    assert_eq!(panda_system::GESTURE_RATE.load(Relaxed), 2);
    panda_stats::set_gesture_rate(3);
    flash.reads = 0;
    assert!(block_on(panda_stats::restore(&mut flash)));
    assert_eq!(panda_system::GESTURE_RATE.load(Relaxed), 3);
    assert_eq!(panda_system::SYS_REV.load(Relaxed), 1);
    assert!(panda_stats::options_ready());
    assert_eq!(panda_stats::current_page(), 0);
    panda_prefs::MASK.store(255, Relaxed);
    panda_stats::preview_page();
    panda_stats::set_page(7);
    assert_eq!(panda_stats::snapshot(0).page, 7);
    assert!(block_on(panda_stats::checkpoint(&mut flash, 0)));
    let stored = |f: &mut Flash| block_on(journal::scan(f)).unwrap().unwrap().progress;
    assert_eq!(stored(&mut flash).page, 0);
    extra[8] = 255;
    *panda_persist::SAVED.lock().unwrap() = Some(extra);
    panda_stats::settings_committed();
    assert!(block_on(panda_stats::checkpoint_extra(
        &mut flash, 0, extra
    )));
    assert_eq!(
        (stored(&mut flash).options[7], stored(&mut flash).page),
        (255, 7)
    );
    panda_prefs::MASK.store(1, Relaxed);
    panda_stats::preview_page();
    assert_eq!(panda_stats::current_page(), 0);
    assert!(block_on(panda_stats::checkpoint(&mut flash, 0)));
    assert_eq!(stored(&mut flash).page, 7);
    panda_prefs::MASK.store(255, Relaxed);
    panda_stats::preview_page();
    assert_eq!(panda_stats::current_page(), 7);
    *panda_persist::SAVED.lock().unwrap() = Some([0; 28]);
    panda_stats::settings_committed();
    panda_stats::key(2, 2, true, 100);
    panda_stats::record(4, 0, 100);
    panda_stats::record(5, 1, 100); // Ctrl shortcut excluded.
    let v = panda_stats::snapshot(100);
    assert_eq!((v.total, v.physical), (501, 1001));
    assert!(block_on(panda_stats::checkpoint(&mut flash, 100)));
    assert_eq!(
        panda_stats::SAVE_STATE.load(core::sync::atomic::Ordering::Relaxed),
        2
    );
    assert_eq!(
        block_on(journal::scan(&mut flash))
            .unwrap()
            .unwrap()
            .progress
            .total,
        501
    );
    let frozen = panda_stats::freeze_activity();
    let mut page = [0; 32];
    panda_stats::key(2, 2, false, 100);
    panda_stats::key(2, 2, true, 100);
    assert!(panda_stats::activity_page(5, &mut page));
    assert_eq!(u32::from_le_bytes(page[12..16].try_into().unwrap()), 1);
    assert_eq!(
        u16::from_le_bytes(page[30..].try_into().unwrap()) as u32,
        frozen
    );
    panda_stats::reset();
    assert!(panda_stats::activity_page(5, &mut page));
    assert_ne!(
        u16::from_le_bytes(page[30..].try_into().unwrap()) as u32,
        frozen
    );
    assert_eq!(u32::from_le_bytes(page[12..16].try_into().unwrap()), 0);
    assert_eq!(panda_stats::snapshot(100).total, 0);
    flash.budget = 0;
    assert!(!block_on(panda_stats::checkpoint(&mut flash, 100)));
    assert_eq!(
        block_on(journal::scan(&mut flash))
            .unwrap()
            .unwrap()
            .progress
            .total,
        501
    );
    flash.budget = usize::MAX;
    assert!(block_on(panda_stats::checkpoint(&mut flash, 100)));
    assert_eq!(
        block_on(journal::scan(&mut flash))
            .unwrap()
            .unwrap()
            .progress,
        Progress::default()
    );
    panda_stats::CHECKPOINT.reset();
    panda_stats::record(4, 0, 500);
    panda_stats::tick(55000);
    assert!(!panda_stats::CHECKPOINT.signaled());
    panda_stats::tick(55500);
    assert!(panda_stats::CHECKPOINT.signaled());
    assert!(panda_stats::ERRORS.load(core::sync::atomic::Ordering::Relaxed) > 0);
    CLOCK.store(u32::MAX - 1000, Relaxed);
    panda_stats::change_page(true);
    assert!(panda_stats::page_requested(598));
    assert!(!panda_stats::page_requested(599));
    assert!(!panda_stats::page_requested(600));
    panda_stats::auto_page(0);
    assert!(!panda_stats::page_requested(u32::MAX - 1000));
    panda_stats::set_primary(false);
    let at = u32::MAX - 1000;
    for age in [59999, 60000, 60001] {
        let time = at.wrapping_add(age);
        assert_eq!(panda_stats::panel_activity(time, at), at);
        panda_stats::wake_page(time);
        assert_eq!(panda_stats::panel_activity(time, at), time);
        assert_eq!(panda_stats::panel_activity(time + 1, time + 1), time + 1);
        panda_stats::right_disconnected();
    }
    panda_stats::receive(
        Snapshot {
            total: 50,
            physical: 70,
            award: 1,
            award_value: 2,
            award_ms: 0,
            ..Default::default()
        },
        100,
    );
    let v = panda_stats::snapshot(4000);
    assert_eq!((v.total, v.physical, v.award), (50, 70, 0));
}

#[test]
fn progress_v1_migrates_without_inventing_hands() {
    let mut p = progress(80);
    p.left_keys = 0;
    let mut data = journal::encode(p, 34);
    data[8..12].copy_from_slice(&20u32.to_le_bytes());
    data[29] = 1;
    data[36..44].fill(255);
    let crc = panda_record::crc(&[&data[4..12], &data[16..36]].concat());
    data[12..16].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(journal::decode(&data), Some((34, p)));
    let mut s = State::new();
    s.key(1, 1, true, 1);
    s.key(1, 1, true, 2);
    s.restore(p);
    s.key(5, 2, true, 3);
    s.progress.gesture_rate = 3;
    s.progress.page = 7;
    let v = s.snapshot(4);
    assert_eq!(
        (v.left_keys, v.right_keys, v.physical),
        (1, 1, p.physical + 2)
    );
    assert_eq!(
        journal::decode(&journal::encode(s.progress, 35)),
        Some((35, s.progress))
    );
    s.change_page(true);
    assert_eq!(s.progress.page, 0);
    s.change_page(false);
    assert_eq!(s.progress.page, 7);
    s.reset(10);
    assert_eq!(s.progress.gesture_rate, 3);
}
#[test]
fn session_records_and_exact_combo_boundary() {
    let mut s = State::new();
    s.progress.best = 120;
    for n in 1..=50 {
        s.record(4, true, n);
    }
    s.record(42, false, 1000);
    assert_eq!(s.snapshot(5049).combo, 50);
    let v = s.snapshot(5050);
    assert_eq!((v.combo, v.combo_best), (0, 50));
    let v = s.snapshot(60000);
    assert_eq!((v.session_best, v.best), (10, 120));
}
#[test]
fn three_part_pages_require_same_epoch_and_allow_reordering() {
    for page in [1, 4, 5] {
        let mut rx = RemoteRx::new();
        rx.extended = true;
        let core = Snapshot {
            page,
            ..Snapshot::default()
        };
        assert!(rx.live(65535, 42, 12, 0, 0, 0, 8).is_none());
        assert!(rx.core(65535, core).is_none());
        assert!(rx.extra(0, 13, 29, 77, 88, 60).is_none());
        assert!(rx.extra(65535, 4, 4, 4, 4, 4).is_none());
        assert!(rx.core(0, core).is_none());
        let (v, t) = rx.live(0, 42, 12, 0, 0, 0, 9).unwrap();
        assert_eq!(
            (
                v.page,
                v.combo,
                v.combo_best,
                v.session_best,
                v.left_keys,
                v.right_keys,
                t
            ),
            (page, 77, 88, 60, 13, 29, 9)
        );
        assert!(rx.extra(0, 1, 1, 1, 1, 1).is_none());
        assert!(rx.core(1, Snapshot::default()).is_none());
        assert_eq!(rx.live(1, 42, 12, 0, 0, 0, 10).unwrap().0.combo, 0);
    }
}

#[test]
fn finger_page_is_atomic_out_of_order_and_legacy_safe() {
    let mut rx = RemoteRx::new();
    rx.extended = true;
    rx.fingers_supported = true;
    let core = Snapshot {
        page: 7,
        ..Snapshot::default()
    };
    assert!(rx.fingers(1, 1, [6, 7, 8, 9, 10]).is_none());
    assert!(rx.core(1, core).is_none());
    assert!(rx.live(1, 1, 1, 0, 0, 0, 100).is_none());
    let (v, _) = rx.fingers(1, 0, [1, 2, 3, 4, 5]).unwrap();
    assert_eq!(v.fingers, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert!(rx.fingers(1, 0, [9; 5]).is_none());
    assert!(rx.fingers(0, 0, [9; 5]).is_none());
    let mut legacy = RemoteRx::new();
    assert!(legacy.fingers(1, 0, [1; 5]).is_none());
}

#[test]
fn progress_v2_migrates_all_previous_fields_without_options() {
    let expected = progress(777);
    let mut data = journal::encode(expected, 4);
    data[8..12].copy_from_slice(&28u32.to_le_bytes());
    data[29] = 2;
    data[44..124].fill(255);
    let mut covered = Vec::new();
    covered.extend_from_slice(&data[4..12]);
    covered.extend_from_slice(&data[16..44]);
    data[12..16].copy_from_slice(&panda_record::crc(&covered).to_le_bytes());
    assert_eq!(journal::decode(&data), Some((4, expected)));
}

#[test]
fn journal_v3_migrates_v4_retains_link_on_xp_reset() {
    let mut old = progress(981);
    old.options[7] = 255;
    let mut data = journal::encode(old, 1);
    data[8..12].copy_from_slice(&44u32.to_le_bytes());
    data[29] = 3;
    data[60..124].fill(255);
    let crc = panda_record::crc(&[&data[4..12], &data[16..60]].concat());
    data[12..16].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(journal::decode(&data), Some((1, old)));
    old.link = [1, 2, 1, 55, 72, 80, 120, 0, 2, 3, 1];
    let mut state = State::new();
    state.restore(old);
    state.reset(25);
    assert_eq!(state.progress.link, old.link);
    assert_eq!(journal::decode(&journal::encode(old, 2)), Some((2, old)));
}

#[test]
fn dated_counters_heatmap_and_v4_upgrade() {
    let p = progress(33);
    let mut bytes = journal::encode(p, 8);
    bytes[29] = 4;
    bytes[8..12].copy_from_slice(&56u32.to_le_bytes());
    bytes[72..124].fill(255);
    let crc = panda_record::crc(&[&bytes[4..12], &bytes[16..72]].concat());
    bytes[12..16].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(journal::decode(&bytes), Some((8, p)));
    let mut s = State::new();
    s.restore(p);
    s.key(9, 5, true, 0);
    s.key(9, 5, true, 1);
    assert_eq!(s.heat[59], 1);
    assert!(!s.dated());
    s.set_clock(20123, 86399000);
    s.record(4, true, 2);
    s.advance(1002);
    assert_eq!(s.progress.days[0].chars, 1);
    assert_eq!(s.progress.days[0].day, 20123);
    s.key(0, 0, true, 1003);
    s.record(6, true, 1004);
    assert_eq!(s.progress.days[1].chars, 1);
    assert_eq!(s.progress.days[0].day, 20124);
    assert_eq!(s.progress.days[0].presses, 1);
    assert_eq!(
        journal::decode(&journal::encode(s.progress, 9)),
        Some((9, s.progress))
    );
    s.reset(1010);
    assert_eq!(s.heat, [0; 60]);
    assert_eq!(s.progress.days[0].day, 0);
    s.record(6, true, 1011);
    assert_eq!(s.progress.days[0].day, 20124);
}

#[test]
fn daily_peak_stops_at_midnight_while_session_window_continues() {
    let mut s = State::new();
    s.set_clock(101, 86_340_000);
    for i in 0..300 {
        s.record(4, true, i * 190);
    }
    s.advance(60_000);
    assert_eq!((s.progress.days[0].day, s.progress.days[0].peak), (101, 60));
    assert_eq!(s.session_best, 60);
    s.record(4, true, 60_100);
    s.advance(61_000);
    assert_eq!((s.progress.days[0].day, s.progress.days[0].peak), (102, 0));
    s.advance(121_000);
    assert_eq!(s.progress.days[0].peak, 0);
    assert!(s.take_notification());
    assert!(!s.take_notification());
}

#[test]
fn sync_does_not_import_undated_peaks_or_evict_idle_days() {
    let mut s = State::new();
    for i in 0..300 {
        s.record(4, true, i * 100);
    }
    s.set_clock(200, 0);
    s.record(4, true, 30_000);
    s.advance(60_000);
    assert_eq!((s.session_best, s.progress.days[0].peak), (60, 0));
    for d in 201..204 {
        s.set_clock(d, 1);
        s.record(4, true, 60_000);
    }
    let active = s.progress.days.map(|d| d.day);
    assert_eq!(active, [203, 202, 201, 200]);
    s.advance(8 * 86_400_000);
    assert_eq!(s.progress.days.map(|d| d.day), active);
    s.set_clock(201, 1000);
    s.record(4, true, 8 * 86_400_000);
    assert_eq!(s.progress.days.map(|d| d.day), [201, 203, 202, 200]);
    assert_eq!(s.progress.days[0].chars, 2);
}

#[test]
fn live_owners_and_reset() {
    for order in [[0, 5], [5, 0]] {
        let mut s = State::new();
        for row in [4, 9] { s.key(row, 5, true, 1); }
        assert_eq!(s.live_matrix(), (0, 0));
        s.key(0, 0, true, 2);
        s.key(0, 0, true, 3);
        s.resync_key(5, 0, true, 4);
        assert_eq!(s.live_matrix(), (1 | (1 << 30), 2));
        s.key(order[0], 0, false, 5);
        assert_eq!(s.live_matrix(), (1 << (order[1]*6), 2));
        s.reset(6);
        assert_eq!(s.live_matrix(), (1 << (order[1]*6), 1));
        s.key(order[1], 0, false, 7);
        s.key(5, 1, true, 8);
        s.release_right();
        assert_eq!(s.live_matrix(), (0, 1));
    }
}


#[test]
fn day_correction_requires_fresh_dated_text_for_active_time() {
    let mut s = State::new();
    s.set_clock(101, 10000);
    s.record(4, true, 0);
    s.advance(1000);
    s.set_clock(102, 11000);
    s.set_clock(101, 12000);
    s.advance(2000);
    assert_eq!((s.active_secs, s.progress.days[0].seconds), (2, 1));
    s.set_clock(102, 13000);
    s.record(4, true, 2000);
    s.set_clock(101, 14000);
    s.key(0, 1, true, 2000);
    s.advance(3000);
    assert_eq!((s.active_secs, s.progress.days[0].seconds), (3, 1));
    s.record(4, true, 3000);
    s.set_clock(101, 86_399_000);
    for t in [3999, 4000, 4001, 5000] {
        s.advance(t);
        assert_eq!(s.progress.days[0].seconds, if t < 4000 {1} else {2});
    }
}

#[test]
fn expired_pet_gestures_never_replay_on_tick_wrap_or_release_a_hold() {
    let mut s = State::new();
    s.key(0, 1, true, 0);
    s.key(0, 1, false, 1);
    s.key(5, 1, true, 1);
    s.record(44, true, 1);
    for t in [179, 180, 181, 525, 526, 527] {
        let v = s.snapshot(t);
        assert_eq!(v.paws, if t < 180 {3} else {2});
        assert_eq!(v.action, u8::from(t < 526));
    }
    for t in [1<<30, 2<<30, 3<<30, u32::MAX, 0, 1, 2] {
        let v = s.snapshot(t);
        assert_eq!((v.paws, v.action), (2, 0));
    }
    s.key(5, 1, false, 3);
    let v = s.snapshot(3);
    assert_eq!((v.paws, v.idle_ms), (0, u32::MAX));
}

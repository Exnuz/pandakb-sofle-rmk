// SPDX-License-Identifier: MIT
//! Graph snapshots or volatile physical switch positions for the Live display.
use core::cell::RefCell;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

#[derive(Clone, Copy, Default)]
struct Image {
    epoch: u16,
    samples: [u8; 30],
    average: u16,
    period: u8,
}

const HALF: u64 = (1 << 29) - 1;
const KEYS: u64 = HALF | (HALF << 30);
fn selected(opts: u16, screen: u8) -> bool {
    match opts & 3 {
        1 => true,
        2 => false,
        _ => screen == 1,
    }
}
fn interval(opts: u16, eco: bool) -> u32 {
    [34, 50, 67, 100][((opts >> 4) & 3) as usize].max(if eco { 67 } else { 0 })
}
fn pulse(opts: u16) -> u8 {
    [80, 0, 50, 120][((opts >> 2) & 3) as usize]
}
#[cfg(not(test))]
pub fn live_requested() -> bool {
    selected(
        crate::panda_link::display_options(),
        crate::panda_link::settings()[1],
    )
}
#[cfg(target_arch = "arm")]
pub fn live_flags() -> u8 {
    (!(crate::panda_link::display_options() >> 6) & 3) as u8
}
#[cfg(not(test))]
pub fn live_frame_ms(eco: bool) -> u32 {
    interval(crate::panda_link::display_options(), eco)
}

static HITS: Mutex<CriticalSectionRawMutex, RefCell<(u64, u32)>> = Mutex::new(RefCell::new((0, 0)));
fn fresh_hits(bits: u64, started: u32, now: u32) -> u64 {
    if now.wrapping_sub(started) <= 1200 {
        bits
    } else {
        0
    }
}
pub fn hit(id: u8) {
    hit_at(id, embassy_time::Instant::now().as_millis() as u32)
}
fn hit_at(id: u8, now: u32) {
    if id < 60 {
        HITS.lock(|v| {
            let (bits, start) = *v.borrow();
            let bits = fresh_hits(bits, start, now);
            v.replace((
                bits | ((1u64 << id) & KEYS),
                if bits == 0 { now } else { start },
            ));
        });
    }
}
pub fn clear_hits() {
    HITS.lock(|v| {
        v.replace((0, 0));
    });
}
fn take_hits(now: u32) -> u64 {
    let (bits, start) = HITS.lock(|v| v.replace((0, 0)));
    fresh_hits(bits, start, now)
}
#[test]
fn pulse_backlog_expires_across_wrap() {
    for age in [1199u32, 1200, 1201] {
        assert_eq!(fresh_hits(1, u32::MAX, age - 1), u64::from(age <= 1200));
    }
}

// A pulse never changes HELD or produces a keyboard event. Ages saturate
// even when rendering has stopped for an entire sleep interval.
struct Pulses {
    last: u32,
    left: [u8; 60],
}
impl Default for Pulses {
    fn default() -> Self {
        Self::new()
    }
}
impl Pulses {
    const fn new() -> Self {
        Self {
            last: 0,
            left: [0; 60],
        }
    }
    fn show(&mut self, now: u32, hits: u64, duration: u8) -> u64 {
        let age = now.wrapping_sub(self.last).min(255) as u8;
        self.last = now;
        let mut bits = 0;
        for (i, t) in self.left.iter_mut().enumerate() {
            *t = if hits & (1 << i) != 0 {
                duration
            } else {
                t.saturating_sub(age).min(duration)
            };
            if *t != 0 {
                bits |= 1 << i;
            }
        }
        bits & KEYS
    }
}
#[cfg(all(target_arch = "arm", feature = "split", feature = "_ble"))]
pub fn live_image(now: u32) -> Option<(u64, u8, u64)> {
    use crate::split::hybrid;
    let opts = crate::panda_link::display_options();
    let local = opts & 256 == 0;
    let right = (hybrid::local_keys() as u64 & HALF) << 30;
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        let image = link.fresh_matrix(now);
        let remote = core::mem::take(&mut link.hits);
        let Some((mut held, peak)) = image else {
            link.pulses = Pulses::new();
            return None;
        };
        let local_hits = (hybrid::take_local_hits() as u64 & HALF) << 30;
        let hits = if local {
            held = (held & HALF) | right;
            (remote & HALF) | local_hits
        } else {
            remote
        };
        let recent = link.pulses.show(now, hits, pulse(opts));
        Some((held, peak, recent))
    })
}

const MATRIX_TTL: u32 = 2000;

pub(crate) fn live_enabled(version: u16, mode: u8, page: u8) -> bool {
    version >= 0x092b && mode == 1 && page == 0
}

pub(crate) fn wire_matches(samples: &[u8; 15], token: u32) -> bool {
    token != 0 && samples[11..] == token.to_le_bytes()
}

#[derive(Default)]
pub(crate) struct MatrixTx {
    last: Option<(u64, u8)>,
    at: u32,
    epoch: u16,
}

impl MatrixTx {
    pub(crate) fn snapshot(&mut self, now: u32, image: (u64, u8), period: u32) -> Option<[u8; 26]> {
        let elapsed = now.wrapping_sub(self.at);
        if self.last.is_some() && elapsed < period {
            return None;
        }
        let hits = take_hits(now);
        if self.last == Some(image) && hits == 0 && elapsed < 500 {
            return None;
        }
        self.last = Some(image);
        self.at = now;
        self.epoch = self.epoch.wrapping_add(1).max(1);
        let mut d = [0; 26];
        d[..2].copy_from_slice(&self.epoch.to_le_bytes());
        d[2..10].copy_from_slice(&image.0.to_le_bytes());
        d[10..18].copy_from_slice(&hits.to_le_bytes());
        d[18] = image.1;
        Some(d)
    }
    // No event queue or ACK. One lost release is repaired by the next full image.
    pub(crate) fn sample(&mut self, now: u32, image: Option<(u64, u8)>) -> Option<(u16, [u8; 15])> {
        let Some((held, peak)) = image else {
            self.last = None;
            return None;
        };
        let delay = if self.last == image { 500 } else { 30 };
        if self.last.is_some() && now.wrapping_sub(self.at) < delay {
            return None;
        }
        self.last = image;
        self.at = now;
        self.epoch = self.epoch.wrapping_add(1).max(1);
        let mut data = [0; 15];
        data[..8].copy_from_slice(&held.to_le_bytes());
        data[8] = peak;
        data[9] = 0x43;
        Some((self.epoch, data))
    }
}

#[derive(Default)]
struct HistoryLink {
    hits: u64,
    pulses: Pulses,
    matrix: Option<(u64, u8)>,
    matrix_at: u32,
    matrix_epoch: u16,
    live: Image,
    staging: Image,
    parts: u8,
    started: u32,
    updated: u32,
}

impl HistoryLink {
    fn receive49(&mut self, now: u32, d: [u8; 26]) -> Option<u16> {
        let epoch = u16::from_le_bytes([d[0], d[1]]);
        let held = u64::from_le_bytes(d[2..10].try_into().unwrap());
        let hits = u64::from_le_bytes(d[10..18].try_into().unwrap());
        let gap = epoch.wrapping_sub(self.matrix_epoch);
        if epoch == 0
            || (self.matrix_epoch != 0 && !(1..0x8000).contains(&gap))
            || (held | hits) & !KEYS != 0
            || !(held.count_ones() as u8..=58).contains(&d[18])
        {
            return None;
        }
        let missed = if self.matrix_epoch == 0 {
            0
        } else {
            gap - 1 - u16::from(epoch < self.matrix_epoch)
        };
        self.matrix_epoch = epoch;
        self.matrix_at = now;
        self.matrix = Some((held, d[18]));
        self.hits |= hits;
        Some(missed)
    }
    fn fresh_matrix(&self, now: u32) -> Option<(u64, u8)> {
        self.matrix
            .filter(|_| now.wrapping_sub(self.matrix_at) <= MATRIX_TTL)
    }

    fn receive(
        &mut self,
        now: u32,
        index: u8,
        epoch: u16,
        samples: [u8; 15],
        average: u16,
        period: u8,
    ) {
        if index == 2 {
            let distance = epoch.wrapping_sub(self.matrix_epoch);
            if epoch == 0
                || average != 0
                || period != 0
                || samples[9..11] != [0x43, 0]
                || (self.matrix_epoch != 0 && !(1..0x8000).contains(&distance))
            {
                return;
            }
            let held = u64::from_le_bytes(samples[..8].try_into().unwrap());
            const HALF: u64 = (1 << 29) - 1;
            if held & !(HALF | HALF << 30) != 0
                || !(held.count_ones() as u8..=58).contains(&samples[8])
            {
                return;
            }
            self.matrix = Some((held, samples[8]));
            self.matrix_epoch = epoch;
            self.matrix_at = now;
            return;
        }
        if index > 1 || epoch == 0 || period > 2 {
            return;
        }
        // A fresh first half must survive expiry of the previous live image.
        // A completed pair stays protected against replay for its live TTL.
        let since = if self.parts == 3 {
            self.updated
        } else {
            self.started
        };
        if self.parts != 0 && now.wrapping_sub(since) > 3000 {
            self.parts = 0;
        }
        if self.live.epoch != 0 && now.wrapping_sub(self.updated) > 3000 {
            self.live.epoch = 0;
        }
        if self.parts == 0 || self.staging.epoch != epoch {
            if self.parts != 0 && epoch.wrapping_sub(self.staging.epoch) >= 0x8000 {
                return;
            }
            self.staging = Image {
                epoch,
                average,
                period,
                ..Image::default()
            };
            self.parts = 0;
            self.started = now;
        }
        if self.parts == 3 || self.staging.average != average || self.staging.period != period {
            return;
        }
        let offset = index as usize * 15;
        self.staging.samples[offset..offset + 15].copy_from_slice(&samples);
        self.parts |= 1 << index;
        if self.parts == 3 {
            self.live = self.staging;
            self.updated = now;
        }
    }
}
const EMPTY: Image = Image {
    epoch: 0,
    samples: [0; 30],
    average: 0,
    period: 0,
};
static LINK: Mutex<CriticalSectionRawMutex, RefCell<HistoryLink>> =
    Mutex::new(RefCell::new(HistoryLink {
        hits: 0,
        pulses: Pulses::new(),
        matrix: None,
        matrix_at: 0,
        matrix_epoch: 0,
        live: EMPTY,
        staging: EMPTY,
        parts: 0,
        started: 0,
        updated: 0,
    }));

pub fn publish(samples: [u8; 30], average: u16, period: u8) {
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        let epoch = link.live.epoch.wrapping_add(1).max(1);
        link.live = Image {
            samples,
            average,
            period,
            epoch,
        };
    });
}

pub fn part(index: u8) -> (u16, [u8; 15], u16, u8) {
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        if index > 1 {
            return (0, [0; 15], 0, 0);
        }
        if index == 0 {
            link.staging = link.live;
        }
        let frame = &link.staging;
        let offset = index as usize * 15;
        let mut part = [0; 15];
        part.copy_from_slice(&frame.samples[offset..offset + 15]);
        (frame.epoch, part, frame.average, frame.period)
    })
}
pub fn receive(index: u8, epoch: u16, samples: [u8; 15], average: u16, period: u8) {
    let now = embassy_time::Instant::now().as_millis() as u32;
    let changed = LINK.lock(|v| {
        let mut link = v.borrow_mut();
        let before = (link.fresh_matrix(now), link.live.epoch);
        link.receive(now, index, epoch, samples, average, period);
        before != (link.fresh_matrix(now), link.live.epoch)
    });
    if changed {
        #[cfg(target_arch = "arm")]
        crate::panda_lighting::OLED_WAKE.signal(());
    }
}

#[cfg(target_arch = "arm")]
pub fn receive49(d: [u8; 26]) {
    let now = embassy_time::Instant::now().as_millis() as u32;
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        let old = link.fresh_matrix(now);
        if let Some(n) = link.receive49(now, d) {
            if n > 0 {
                crate::panda_link::missed(n);
            }
            if old != link.matrix || link.hits != 0 {
                crate::panda_lighting::OLED_WAKE.signal(());
            }
        }
    })
}
pub fn live_matrix(now: u32) -> Option<(u64, u8)> {
    LINK.lock(|v| v.borrow().fresh_matrix(now))
}

#[cfg(all(target_arch = "arm", feature = "split", feature = "_ble"))]
pub fn discard_hits() {
    crate::split::hybrid::take_local_hits();
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        link.hits = 0;
        link.pulses = Pulses::new();
    });
}
pub(crate) fn reset_matrix() {
    #[cfg(all(target_arch = "arm", feature = "split", feature = "_ble"))]
    crate::split::hybrid::take_local_hits();
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        link.matrix = None;
        link.pulses = Pulses::new();
        link.hits = 0;
        link.matrix_epoch = 0;
    });
}

pub(crate) fn clear_matrix() {
    // Preserve the sequence fence across page switches within one session.
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        link.matrix = None;
        link.hits = 0;
        link.pulses = Pulses::new();
    });
}
pub fn read(now: u32, period: u8) -> Option<([u8; 30], u16)> {
    LINK.lock(|v| {
        let link = v.borrow();
        let frame = &link.live;
        (frame.epoch != 0 && period == frame.period && now.wrapping_sub(link.updated) <= 3000)
            .then_some((frame.samples, frame.average))
    })
}
pub fn reset() {
    #[cfg(all(target_arch = "arm", feature = "split", feature = "_ble"))]
    crate::split::hybrid::take_local_hits();
    LINK.lock(|v| *v.borrow_mut() = HistoryLink::default());
}

#[test]
fn live_only_for_negotiated_page_and_current_wire_session() {
    assert!(!live_enabled(0x092a, 1, 0));
    assert!(live_enabled(0x092b, 1, 0));
    for mode in [0, 2, 3] {
        assert!(!live_enabled(0x092b, mode, 0));
    }
    assert!(!live_enabled(0x092b, 1, 1));
    let mut image = [0; 15];
    assert!(!wire_matches(&image, 0));
    image[11..].copy_from_slice(&1234u32.to_le_bytes());
    assert!(wire_matches(&image, 1234));
    assert!(!wire_matches(&image, 1235));
}

#[test]
fn live_full_frames_recover_loss_hold_replay_and_wrap() {
    let mut tx = MatrixTx {
        epoch: u16::MAX - 1,
        ..Default::default()
    };
    let mut rx = HistoryLink::default();
    let at = |ms| (u32::MAX - 100).wrapping_add(ms);
    let held = Some((1 | (1 << 58), 2));
    let released = Some((0, 2));
    let (a, first) = tx.sample(at(0), held).unwrap();
    rx.receive(at(0), 2, a, first, 0, 0);
    assert_eq!(rx.fresh_matrix(at(0)), held);
    assert!(tx.sample(at(29), released).is_none());
    assert!(tx.sample(at(499), held).is_none());
    let (b, refresh) = tx.sample(at(500), held).unwrap();
    assert_eq!(b, 1);
    rx.receive(at(500), 2, b, refresh, 0, 0);
    let _lost = tx.sample(at(530), released).unwrap();
    let (c, idle) = tx.sample(at(1030), released).unwrap();
    rx.receive(at(1030), 2, c, idle, 0, 0);
    rx.receive(at(1100), 2, a, first, 0, 0);
    rx.receive(at(1200), 2, c, idle, 0, 0);
    for bit in [29, 59, 60, 63] {
        let mut malformed = idle;
        malformed[..8].copy_from_slice(&(1u64 << bit).to_le_bytes());
        rx.receive(at(1300), 2, c + 1, malformed, 0, 0);
    }
    assert_eq!(rx.fresh_matrix(at(3030)), released);
    assert_eq!(rx.fresh_matrix(at(3031)), None);
    assert!(tx.sample(at(3032), None).is_none());
    assert!(tx.sample(at(3032), released).is_some());
    rx = HistoryLink::default();
    rx.receive(at(3033), 2, 1, first, 0, 0);
    assert_eq!(rx.fresh_matrix(at(3033)), held);
}

#[test]
fn graph_pair_has_independent_live_and_assembly_deadlines() {
    for base in [0u32, u32::MAX - 3000] {
        let mut h = HistoryLink::default();
        let at = |ms| base.wrapping_add(ms);
        h.receive(at(0), 0, 65535, [1; 15], 1, 0);
        h.receive(at(0), 1, 65535, [2; 15], 1, 0);
        h.receive(at(2990), 0, 1, [3; 15], 2, 0);
        h.receive(at(3010), 1, 1, [4; 15], 2, 0);
        assert_eq!(
            (h.live.epoch, h.live.samples[0], h.live.samples[29]),
            (1, 3, 4)
        );
        h.receive(at(3020), 1, 2, [5; 15], 3, 0);
        h.receive(at(6021), 0, 2, [6; 15], 3, 0);
        assert_eq!(h.live.epoch, 0);
        h.receive(at(6022), 1, 2, [7; 15], 3, 0);
        assert_eq!(h.live.samples[29], 7);
    }
}

#[test]
fn live49_snapshot_and_short_tap() {
    assert!(selected(0, 1) && selected(1, 0) && !selected(2, 1));
    assert_eq!(interval(0, false), 34);
    assert_eq!(interval(0, true), 67);
    assert_eq!(interval(48, false), 100);
    let mut rx = HistoryLink::default();
    let mut tx = MatrixTx::default();
    let idle = tx.snapshot(0, (0, 0), 34).unwrap();
    assert_eq!(rx.receive49(0, idle), Some(0));
    hit_at(13, 0);
    hit_at(13, 1);
    hit_at(29, 2);
    assert!(tx.snapshot(33, (0, 1), 34).is_none());
    let tap = tx.snapshot(34, (0, 1), 34).unwrap();
    assert_eq!(rx.receive49(34, tap), Some(0));
    assert_eq!(rx.matrix, Some((0, 1)));
    assert_eq!(rx.hits, 1 << 13);
    assert_eq!(rx.receive49(35, tap), None);
    let mut pulses = Pulses::new();
    let t = u32::MAX - 20;
    assert_eq!(pulses.show(t, rx.hits, pulse(0)), 1 << 13);
    assert_eq!(
        pulses.show(t.wrapping_add(79), 1 << 45, 80),
        (1 << 13) | (1 << 45)
    );
    assert_eq!(pulses.show(t.wrapping_add(80), 0, 80), 1 << 45);
    assert_eq!(pulses.show(t.wrapping_add(81), 0, 0), 0);
    let _lost = tx.snapshot(68, (1, 1), 34).unwrap();
    let now = tx.snapshot(102, (0, 1), 34).unwrap();
    assert_eq!(rx.receive49(102, now), Some(1));
    assert_eq!(rx.fresh_matrix(2102), Some((0, 1)));
    assert_eq!(rx.fresh_matrix(2103), None);
    let mut bad = now;
    bad[0] += 1;
    bad[18] = 59;
    assert_eq!(rx.receive49(2104, bad), None);
}

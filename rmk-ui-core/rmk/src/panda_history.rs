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
        let before = link.fresh_matrix(now);
        link.receive(now, index, epoch, samples, average, period);
        before != link.fresh_matrix(now)
    });
    if changed {
        #[cfg(target_arch = "arm")]
        crate::panda_lighting::OLED_WAKE.signal(());
    }
}

pub fn live_matrix(now: u32) -> Option<(u64, u8)> {
    LINK.lock(|v| v.borrow().fresh_matrix(now))
}

pub(crate) fn reset_matrix() {
    LINK.lock(|v| {
        let mut link = v.borrow_mut();
        link.matrix = None;
        link.matrix_epoch = 0;
    });
}

pub(crate) fn clear_matrix() {
    // Preserve the sequence fence across page switches within one session.
    LINK.lock(|v| v.borrow_mut().matrix = None);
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

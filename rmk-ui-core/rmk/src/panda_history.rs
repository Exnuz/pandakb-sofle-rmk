// SPDX-License-Identifier: MIT
//! LEFT publishes a minute average and a paired graph snapshot. No key data.
use core::cell::RefCell;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

#[derive(Clone, Copy, Default)]
struct Image {
    epoch: u16,
    samples: [u8; 30],
    average: u16,
    period: u8,
}

#[derive(Default)]
struct HistoryLink {
    live: Image,
    staging: Image,
    parts: u8,
    started: u32,
    updated: u32,
}

impl HistoryLink {
    fn receive(
        &mut self,
        now: u32,
        index: u8,
        epoch: u16,
        samples: [u8; 15],
        average: u16,
        period: u8,
    ) {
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
    LINK.lock(|v| {
        v.borrow_mut()
            .receive(now, index, epoch, samples, average, period)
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
    LINK.lock(|v| *v.borrow_mut() = HistoryLink::default());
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

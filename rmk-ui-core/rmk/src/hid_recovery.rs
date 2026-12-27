//! Only absolute HID state crosses a stall. Relative motion, wheel, steno
//! and one-shot commands must never be reconstructed from an older packet.
use crate::hid::{KeyboardReport, Report};
use embassy_sync::{blocking_mutex::raw::RawMutex, channel::Channel};
use usbd_hid::descriptor::{MediaKeyboardReport, MouseReport, SystemControlReport};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Held {
    modifier: u8,
    keys: [u8; 6],
    buttons: u8,
    media: u16,
    system: u8,
}

impl Held {
    pub fn record(&mut self, report: &Report) {
        match report {
            Report::KeyboardReport(r) => {
                self.modifier = r.modifier;
                self.keys = r.keycodes;
            }
            Report::MouseReport(r) => self.buttons = r.buttons,
            Report::MediaKeyboardReport(r) => self.media = r.usage_id,
            Report::SystemControlReport(r) => self.system = r.usage_id,
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }

    fn states(self) -> [Report; 4] {
        [
            Report::KeyboardReport(KeyboardReport {
                modifier: self.modifier,
                keycodes: self.keys,
                ..Default::default()
            }),
            Report::MouseReport(MouseReport {
                buttons: self.buttons,
                x: 0,
                y: 0,
                wheel: 0,
                pan: 0,
            }),
            Report::MediaKeyboardReport(MediaKeyboardReport {
                usage_id: self.media,
            }),
            Report::SystemControlReport(SystemControlReport {
                usage_id: self.system,
            }),
        ]
    }

    // Never re-trigger a media or power command on wake or after overload.
    pub fn recovery(mut self) -> [Report; 4] {
        self.media = 0;
        self.system = 0;
        self.states()
    }

    // The marker is not a valid leading postcard DongleEvent discriminant.
    // ATT notifications are ordered within one connection. The sender and
    // listener both start fresh for each encrypted BLE session.
    pub fn snapshot(self) -> [u8; 13] {
        let [a, b, c, d, e, f] = self.keys;
        let [lo, hi] = self.media.to_le_bytes();
        [
            0xfe,
            1,
            self.modifier,
            a,
            b,
            c,
            d,
            e,
            f,
            self.buttons,
            lo,
            hi,
            self.system,
        ]
    }

    pub fn decode(data: &[u8]) -> Option<Self> {
        let &[0xfe, 1, modifier, a, b, c, d, e, f, buttons, lo, hi, system] = data else {
            return None;
        };
        Some(Self {
            modifier,
            keys: [a, b, c, d, e, f],
            buttons,
            media: u16::from_le_bytes([lo, hi]),
            system,
        })
    }
}

/// Producer is scoped to one receiver connection. Keep draining GATT even
/// when USB is completely blocked. On saturation, replace unsent edges by a
/// bounded image of all four families, including any missed releases.
#[derive(Default)]
pub(crate) struct Relay {
    held: Held,
    generation: Option<u32>,
}
impl Relay {
    pub fn forward<M: RawMutex, const N: usize>(
        &mut self,
        ch: &Channel<M, Report, N>,
        generation: u32,
        report: Report,
    ) -> bool {
        if self.generation != Some(generation) {
            self.held = Held::default();
            self.generation = Some(generation);
        }
        self.held.record(&report);
        if ch.try_send(report).is_ok() {
            return false;
        }
        ch.clear();
        for r in self.held.recovery() {
            let _ = ch.try_send(r);
        }
        true
    }

    pub fn repair<M: RawMutex, const N: usize>(
        &mut self,
        ch: &Channel<M, Report, N>,
        generation: u32,
        image: Held,
    ) -> bool {
        // Repair lost releases only. A new USB host (or a notification
        // missed before subscribe) must never inherit an old key-down via
        // the next image, even after fresh mouse motion.
        if self.generation != Some(generation) || self.held == image {
            return false;
        }
        let mut overflow = false;
        let old = self.held;
        let mut retained = old;
        retained.modifier &= image.modifier;
        retained.buttons &= image.buttons;
        for key in &mut retained.keys {
            if !image.keys.contains(key) {
                *key = 0;
            }
        }
        for (index, r) in retained.recovery().into_iter().enumerate() {
            let changed = match index {
                0 => old.modifier != retained.modifier || old.keys != retained.keys,
                1 => old.buttons != retained.buttons,
                2 => old.media != 0 && image.media != old.media,
                _ => old.system != 0 && image.system != old.system,
            };
            if changed {
                overflow |= self.forward(ch, generation, r);
            }
        }
        overflow
    }
}

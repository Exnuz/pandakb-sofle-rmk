//! Compatible with the preserved PandaKB key-colors WebHID editor (8 layers, 72 LEDs).
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};
pub static REVISION: AtomicU32 = AtomicU32::new(0);
pub static BASE: [AtomicU8; 1728] = [const { AtomicU8::new(255) }; 1728];
pub static BLINK: [AtomicU8; 1728] = [const { AtomicU8::new(0) }; 1728];
pub static FLAGS: [AtomicU8; 576] = [const { AtomicU8::new(0) }; 576];
/// Only layer / authored palette changes start a new RIGHT fade.
pub static REMOTE_BLEND: AtomicU32 = AtomicU32::new(0);
pub static REMOTE: [AtomicU8; 108] = [const { AtomicU8::new(0) }; 108];

pub const PALETTE_PART_BYTES: usize = 27;
pub const PALETTE_BYTES: usize = 108;
pub const PALETTE_PARTS: u8 = (PALETTE_BYTES / PALETTE_PART_BYTES) as u8;

/// Apply a palette only once all four consecutive chunks have arrived.
#[derive(Default)]
pub struct RemotePalette {
    next_part: u8,
    bytes: [[u8; PALETTE_PART_BYTES]; PALETTE_PARTS as usize],
}

impl RemotePalette {
    pub fn receive(&mut self, offset: u8, data: [u8; PALETTE_PART_BYTES]) {
        const LEDS_PER_PART: u8 = (PALETTE_PART_BYTES / 3) as u8;
        if offset == 0 {
            self.next_part = 0;
        }
        if offset != self.next_part * LEDS_PER_PART {
            self.next_part = 0;
            return;
        }
        self.bytes[self.next_part as usize] = data;
        self.next_part += 1;
        if self.next_part == PALETTE_PARTS {
            let mut changed = false;
            for (target, value) in REMOTE.iter().zip(self.bytes.iter().flatten()) {
                changed |= target.swap(*value, Relaxed) != *value;
            }
            if changed {
                REMOTE_BLEND.fetch_add(1, Relaxed);
                REVISION.fetch_add(1, Relaxed);
                crate::panda_lighting::wake();
            }
            self.next_part = 0;
        }
    }
}
use crate::{panda_lighting as light, panda_system as sys, panda_ui as ui};
static ACK: AtomicU32 = AtomicU32::new(0);
static ACK_LAYER: AtomicU8 = AtomicU8::new(255);
pub fn invalidate() {
    ACK_LAYER.store(255, Relaxed);
    REVISION.fetch_add(1, Relaxed);
}
pub fn set_sync(ok: bool, key: Option<(u32, u8, u8)>) {
    if let Some((revision, layer, mode)) = key.filter(|_| ok) {
        let changed = !palette_ready(revision, layer, mode);
        ACK.store(revision, Relaxed);
        ACK_LAYER.store(layer | (mode << 4), Relaxed);
        if changed {
            light::RGB_WAKE.signal(());
        }
    } else {
        ACK_LAYER.store(255, Relaxed);
    }
}
pub fn palette_ready(revision: u32, layer: u8, mode: u8) -> bool {
    ACK_LAYER.load(Relaxed) == (layer | (mode << 4)) && ACK.load(Relaxed) == revision
}
fn preferences() -> [u8; 8] {
    [
        ui::RGB.load(Relaxed),
        ui::BRIGHT.load(Relaxed),
        light::HUE.load(Relaxed),
        light::SAT.load(Relaxed),
        light::SPEED.load(Relaxed),
        light::ZONE.load(Relaxed),
        u8::from(light::CAPS_INDICATOR.load(Relaxed))
            | (u8::from(light::LOW_BATTERY.load(Relaxed)) << 1),
        sys::RGB_TIMEOUT.load(Relaxed),
    ]
}
fn digest(layer: usize) -> u32 {
    let mut bytes = [0; 504];
    for (dest, src) in bytes.iter_mut().zip(
        BASE[layer * 216..][..216]
            .iter()
            .chain(&BLINK[layer * 216..][..216])
            .chain(&FLAGS[layer * 72..][..72]),
    ) {
        *dest = src.load(Relaxed);
    }
    crate::panda_record::crc(&bytes)
}
fn apply_rgb(req: &[u8; 32]) {
    if req[2..10] != preferences() {
        light::set_mode(req[2]);
        ui::BRIGHT.store(req[3], Relaxed);
        light::HUE.store(req[4], Relaxed);
        light::SAT.store(req[5], Relaxed);
        light::SPEED.store(req[6], Relaxed);
        light::ZONE.store(req[7], Relaxed);
        light::CAPS_INDICATOR.store(req[8] & 1 != 0, Relaxed);
        light::LOW_BATTERY.store(req[8] & 2 != 0, Relaxed);
        sys::RGB_TIMEOUT.store(req[9], Relaxed);
        sys::mark_rgb_dirty();
        light::wake();
    }
}
// The Vial processor runs synchronously on the executor. A new BD starts
// a pair. BF consumes it even on rejection, so retries cannot replay a write.
static STAGED: [AtomicU8; 54] = [const { AtomicU8::new(0) }; 54];
static STAGED_AT: AtomicU32 = AtomicU32::new(0);
static STAGED_ROUTE: AtomicU32 = AtomicU32::new(0);
static STAGE: AtomicU8 = AtomicU8::new(0);
fn guarded(req: &[u8; 32]) -> bool {
    match req[1] {
        0xbd | 0xbe => {
            let second = req[1] == 0xbe;
            if !second {
                STAGED_AT.store(embassy_time::Instant::now().as_millis() as u32, Relaxed);
                STAGED_ROUTE.store(crate::state::route_generation(), Relaxed);
            }
            if second && STAGE.load(Relaxed) != 1 {
                return false;
            }
            let out = if second { &STAGED[26..] } else { &STAGED[..26] };
            for (dest, &v) in out.iter().zip(&req[2..]) {
                dest.store(v, Relaxed);
            }
            STAGE.store(if second { 2 } else { 1 }, Relaxed);
            true
        }
        0xbf => {
            let phase = STAGE.swap(0, Relaxed);
            let sys_rev = u16::from_le_bytes(req[10..12].try_into().unwrap());
            let rgb_rev = u32::from_le_bytes(req[12..16].try_into().unwrap());
            if sys_rev != sys::SYS_REV.load(Relaxed)
                || rgb_rev != REVISION.load(Relaxed)
                || req[2] >= light::MODE_COUNT
                || req[3] > 100
                || req[7] > 2
                || req[8] > 3
                || req[9] > 3
            {
                return false;
            }
            if req[20] == 1 {
                if phase != 2
                    || STAGED_ROUTE.load(Relaxed) != crate::state::route_generation()
                    || (embassy_time::Instant::now().as_millis() as u32)
                        .wrapping_sub(STAGED_AT.load(Relaxed))
                        >= 5000
                {
                    return false;
                }
                let data = core::array::from_fn::<_, 54, _>(|i| STAGED[i].load(Relaxed));
                let (slots, system) = data.split_at(26);
                if crate::panda_record::crc(&data)
                    != u32::from_le_bytes(req[16..20].try_into().unwrap())
                    || !light::valid_slots(slots)
                    || !crate::panda_prefs::valid_settings(system)
                    || slots[slots[25] as usize * 5..][..5] != req[2..7]
                {
                    return false;
                }
                light::import_slots(slots);
                crate::panda_prefs::apply(system);
            } else if req[20] != 0 {
                return false;
            }
            apply_rgb(req);
            true
        }
        _ => false,
    }
}
pub fn packet(req: &[u8; 32], reply: &mut [u8; 32]) -> bool {
    if crate::panda_link::packet(req, reply) {
        return true;
    }
    if req[0] == 2 && req[1] == 0xac {
        reply.fill(0);
        reply[..12].copy_from_slice(&[2, 0xac, b'P', b'C', b'O', b'L', 1, 2, 1, 8, 72, 1]);
        reply[18] = light::MODE_COUNT;
        reply[12..18].copy_from_slice(&[0x99, 1, 1, 1, 1, 1]);
        return true;
    }
    if req[0] == 2 && matches!(req[1], 0xbd..=0xbf) {
        *reply = *req;
        if !guarded(req) {
            reply[0] = 255;
        }
        return true;
    }
    if req[0] == 2 && matches!(req[1], 0xad..=0xb5) {
        *reply = *req;
        let revision = REVISION.load(Relaxed);
        match req[1] {
            0xb1 => {
                reply[2..28].copy_from_slice(&light::export_slots());
                reply[28..32].copy_from_slice(&revision.to_le_bytes());
            }
            0xb2 if light::import_slots(&req[2..28]) => {}
            0xb3 => {
                reply[2..30].copy_from_slice(&crate::panda_prefs::export());
                reply[30..32].copy_from_slice(&sys::SYS_REV.load(Relaxed).to_le_bytes());
            }
            0xb4 if crate::panda_prefs::apply(&req[2..30]) => {}
            0xad => {
                reply[2..].fill(0);
                let right = sys::RIGHT_VERSION.load(Relaxed);
                let layer = ui::LAYER.load(Relaxed).min(7);
                let prefs = preferences();
                reply[2..4].copy_from_slice(&sys::VERSION.to_le_bytes());
                reply[4..6].copy_from_slice(&right.to_le_bytes());
                reply[6..8].copy_from_slice(&sys::RECEIVER_VERSION.load(Relaxed).to_le_bytes());
                reply[8] = if right == 0 {
                    0
                } else if !matches!(prefs[0], 8 | 9) || (prefs[0]==9 && right>=0x0935) {
                    3
                } else if palette_ready(revision, layer, prefs[0]) {
                    2
                } else {
                    1
                };
                reply[9..17].copy_from_slice(&prefs);
                reply[17] = light::PROFILE.load(Relaxed);
                reply[18] = layer;
                reply[19..23].copy_from_slice(&revision.to_le_bytes());
                reply[23..28].copy_from_slice(&[
                    crate::panda_link::battery_level(true),
                    crate::panda_link::battery_level(false),
                    sys::FLASH_FAULT.load(Relaxed),
                    sys::RECONNECTS.load(Relaxed),
                    sys::RETRIES.load(Relaxed),
                ]);
                reply[28..].fill(0);
                #[cfg(all(feature = "split", feature = "_ble"))]
                {
                    use crate::split::hybrid;
                    reply[28] = 1;
                    reply[29] = u8::from(crate::DIAGNOSTIC_SPLIT.load(Relaxed))
                        | (u8::from(hybrid::wired_active()) << 1);
                    reply[30..].copy_from_slice(&hybrid::wired_presses().to_le_bytes());
                }
            }
            0xae if req[2] < 8 => {
                reply[3..].fill(0);
                reply[3..7].copy_from_slice(&digest(req[2] as usize).to_le_bytes());
                reply[7..11].copy_from_slice(&revision.to_le_bytes());
            }
            0xaf if req[2] < light::MODE_COUNT
                && req[3] <= 100
                && req[7] <= 2
                && req[8] <= 3
                && req[9] <= 3 =>
            {
                apply_rgb(req);
            }
            _ => reply[0] = 255,
        }
        return true;
    }
    if req[0] != 2 || !(0xa4..=0xab).contains(&req[1]) {
        return false;
    }
    *reply = *req;
    if req[1] == 0xa4 {
        crate::panda_lighting::set_mode(8);
        return true;
    }
    if req[1] == 0xa6 {
        reply[0] = 255;
        return true;
    } // No false acknowledgement of nonvolatile storage.
    let (layer, offset, count) = (req[2] as usize, req[3] as usize, req[4] as usize);
    let flags = matches!(req[1], 0xa8 | 0xa9);
    let max = if flags { 27 } else { 9 };
    if layer >= 8 || offset >= 72 || count == 0 || count > max || offset + count > 72 {
        reply[0] = 255;
        return true;
    }
    let get = matches!(req[1], 0xa7 | 0xa9 | 0xab);
    if flags && !get && req[5..5 + count].iter().any(|&v| v > 15) {
        reply[0] = 255;
        return true;
    }
    let width = if flags { 1 } else { 3 };
    let data = if flags {
        &FLAGS[..]
    } else if matches!(req[1], 0xaa | 0xab) {
        &BLINK[..]
    } else {
        &BASE[..]
    };
    let mut changed = false;
    for i in 0..count * width {
        let index = (layer * 72 + offset) * width + i;
        if get {
            reply[5 + i] = data[index].load(Relaxed);
        } else {
            changed |= data[index].swap(req[5 + i], Relaxed) != req[5 + i];
        }
    }
    if changed {
        sys::mark_rgb_dirty();
        crate::panda_lighting::wake();
    }
    true
}
pub fn color(layer: u8, led: usize, tick: u64) -> [u8; 3] {
    let key = layer.min(7) as usize * 72 + led;
    let flags = FLAGS[key].load(Relaxed);
    let leds = crate::panda_ui::LEDS.load(Relaxed);
    if flags & 7 != 0 && flags & leds & 7 == 0 {
        return [0; 3];
    }
    let data = if flags & 8 != 0 && (tick / 800) % 2 == 1 {
        &BLINK
    } else {
        &BASE
    };
    core::array::from_fn(|i| data[key * 3 + i].load(Relaxed))
}

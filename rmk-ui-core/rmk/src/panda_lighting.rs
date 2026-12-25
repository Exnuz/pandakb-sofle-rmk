//! Shared lighting implementation for OLED menu, VialRGB packets and RGB keycodes.
use crate::panda_ui::{BRIGHT, RGB};
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
use rmk_types::action::LightAction;
pub static HUE: AtomicU8 = AtomicU8::new(0);
pub static SAT: AtomicU8 = AtomicU8::new(255);
pub static SPEED: AtomicU8 = AtomicU8::new(128);
static LAST_ON: AtomicU8 = AtomicU8::new(3);
static BEFORE_GUIDE: AtomicU8 = AtomicU8::new(255);
static BEFORE_GUIDE_ON: AtomicU8 = AtomicU8::new(3);
pub const MODE_COUNT: u8 = 9;
pub const SAT_LEVELS: [u8; 10] = [0, 28, 57, 85, 113, 142, 170, 198, 227, 255];
pub const BRIGHTNESS_LEVELS: [u8; 10] = [0, 11, 22, 33, 44, 56, 67, 78, 89, 100];

pub static PROFILE: AtomicU8 = AtomicU8::new(0);
pub const PROFILE_COUNT: u8 = 5;
pub const PROFILE_STATE_BYTES: usize = 34;
const PROFILE_MARKER: u8 = 0xa8;

// Six bytes per slot: mode/OFF context, GUIDE context, brightness, H/S/speed.
// Palette arrays stay shared; switching profiles never copies or saves them.
struct LightingProfile {
    bytes: [AtomicU8; 6],
}
impl LightingProfile {
    const fn new(mode: u8, bright: u8, hue: u8, sat: u8, speed: u8) -> Self {
        Self {
            bytes: [
                AtomicU8::new(mode | (3 << 4)),
                AtomicU8::new(15 | (3 << 4)),
                AtomicU8::new(bright),
                AtomicU8::new(hue),
                AtomicU8::new(sat),
                AtomicU8::new(speed),
            ],
        }
    }
    fn read(&self) -> [u8; 6] {
        core::array::from_fn(|i| self.bytes[i].load(Relaxed))
    }
    fn write(&self, bytes: [u8; 6]) {
        for (target, value) in self.bytes.iter().zip(bytes) {
            target.store(value, Relaxed);
        }
    }
}
static PROFILES: [LightingProfile; 5] = [
    LightingProfile::new(3, 20, 0, 255, 128),
    LightingProfile::new(3, 33, 0, 255, 128),
    LightingProfile::new(8, 44, 0, 255, 128),
    LightingProfile::new(3, 11, 0, 255, 128),
    LightingProfile::new(5, 22, 170, 128, 128),
];
fn non_off(value: u8) -> u8 {
    if value < MODE_COUNT && value != 4 {
        value
    } else {
        3
    }
}
fn capture_profile() -> [u8; 6] {
    let guide = BEFORE_GUIDE.load(Relaxed);
    [
        RGB.load(Relaxed).min(8) | (non_off(LAST_ON.load(Relaxed)) << 4),
        (if guide < MODE_COUNT { guide } else { 15 })
            | (non_off(BEFORE_GUIDE_ON.load(Relaxed)) << 4),
        BRIGHT.load(Relaxed).min(100),
        HUE.load(Relaxed),
        SAT.load(Relaxed),
        SPEED.load(Relaxed),
    ]
}
fn install_profile(bytes: [u8; 6]) {
    RGB.store(bytes[0] & 15, Relaxed);
    LAST_ON.store(bytes[0] >> 4, Relaxed);
    BEFORE_GUIDE.store(
        if bytes[1] & 15 == 15 {
            255
        } else {
            bytes[1] & 15
        },
        Relaxed,
    );
    BEFORE_GUIDE_ON.store(bytes[1] >> 4, Relaxed);
    BRIGHT.store(bytes[2], Relaxed);
    HUE.store(bytes[3], Relaxed);
    SAT.store(bytes[4], Relaxed);
    SPEED.store(bytes[5], Relaxed);
}
fn valid_profile(bytes: &[u8]) -> bool {
    let on = bytes[0] >> 4;
    let before = bytes[1] & 15;
    let before_on = bytes[1] >> 4;
    bytes[0] & 15 < MODE_COUNT
        && on < MODE_COUNT
        && on != 4
        && (before < MODE_COUNT || before == 15)
        && before_on < MODE_COUNT
        && before_on != 4
        && bytes[2] <= 100
}
/// Switch RAM profiles only. Explicit panda_persist::save() writes every slot.
pub fn profile(index: u8) -> bool {
    if index >= PROFILE_COUNT {
        return false;
    }
    let old = PROFILE.load(Relaxed).min(PROFILE_COUNT - 1);
    PROFILES[old as usize].write(capture_profile());
    if old != index {
        install_profile(PROFILES[index as usize].read());
    }
    PROFILE.store(index, Relaxed);
    true
}
/// Compact, versioned extension stored in the unused PC04 page tail.
pub fn snapshot_profiles(out: &mut [u8; PROFILE_STATE_BYTES]) {
    let selected = PROFILE.load(Relaxed).min(PROFILE_COUNT - 1);
    PROFILES[selected as usize].write(capture_profile());
    for (bytes, slot) in out[..30].chunks_exact_mut(6).zip(&PROFILES) {
        bytes.copy_from_slice(&slot.read());
    }
    out[30] = PROFILE_MARKER | selected;
    use crate::panda_system as system;
    out[31] = system::POWER.load(Relaxed).min(2)
        | (system::TIMEOUT.load(Relaxed).min(3) << 2)
        | (u8::from(system::DISPLAY.load(Relaxed)) << 4)
        | (system::ANIMATION.load(Relaxed).min(2) << 5);
    out[32] = system::CONTRAST.load(Relaxed);
    out[33] = system::MENU_TIMEOUT.load(Relaxed).min(3);
}
pub fn restore_profiles(bytes: &[u8; PROFILE_STATE_BYTES]) -> bool {
    if bytes[30] & 0xf8 != PROFILE_MARKER
        || bytes[30] & 7 >= PROFILE_COUNT
        || !bytes[..30].chunks_exact(6).all(valid_profile)
        || bytes[31] & 0x80 != 0
        || bytes[31] & 3 > 2
        || (bytes[31] >> 5) & 3 > 2
        || bytes[33] > 3
    {
        return false;
    }
    for (source, slot) in bytes[..30].chunks_exact(6).zip(&PROFILES) {
        slot.write(source.try_into().unwrap());
    }
    let selected = bytes[30] & 7;
    install_profile(PROFILES[selected as usize].read());
    PROFILE.store(selected, Relaxed);
    use crate::panda_system as system;
    system::POWER.store(bytes[31] & 3, Relaxed);
    system::TIMEOUT.store((bytes[31] >> 2) & 3, Relaxed);
    system::DISPLAY.store(bytes[31] & 16 != 0, Relaxed);
    system::ANIMATION.store((bytes[31] >> 5) & 3, Relaxed);
    system::CONTRAST.store(bytes[32], Relaxed);
    system::MENU_TIMEOUT.store(bytes[33], Relaxed);
    true
}
/// Old PC04 records contain only the active five lighting fields. Preserve them
/// in Default; no invented OFF/GUIDE history is recovered from the legacy byte.
pub fn restore_legacy(mode: u8, bright: u8, hue: u8, sat: u8, speed: u8) {
    let defaults = [
        [0x33, 0x3f, 20, 0, 255, 128],
        [0x33, 0x3f, 33, 0, 255, 128],
        [0x38, 0x3f, 44, 0, 255, 128],
        [0x33, 0x3f, 11, 0, 255, 128],
        [0x35, 0x3f, 22, 170, 128, 128],
    ];
    for (slot, bytes) in PROFILES.iter().zip(defaults) {
        slot.write(bytes);
    }
    install_profile([
        mode.min(8) | (3 << 4),
        0x3f,
        bright.min(100),
        hue,
        sat,
        speed,
    ]);
    PROFILE.store(0, Relaxed);
    PROFILES[0].write(capture_profile());
    use crate::panda_system as system;
    system::POWER.store(0, Relaxed);
    system::TIMEOUT.store(0, Relaxed);
    system::CONTRAST.store(95, Relaxed);
    system::DISPLAY.store(true, Relaxed);
    system::ANIMATION.store(0, Relaxed);
    system::MENU_TIMEOUT.store(0, Relaxed);
}
fn vial_mode(mode: u8) -> u16 {
    match mode {
        4 => 0,
        0 => 3,
        2 => 14,
        6 => 6,
        7 => 13,
        _ => 2,
    }
}
fn vial_sat(mode: u8) -> u8 {
    if mode == 3 { 0 } else { SAT.load(Relaxed) }
}

pub fn adjust_brightness(increase: bool) {
    let value = BRIGHT.load(Relaxed);
    let next = if increase {
        BRIGHTNESS_LEVELS
            .iter()
            .copied()
            .find(|level| *level > value)
            .unwrap_or(100)
    } else {
        BRIGHTNESS_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|level| *level < value)
            .unwrap_or(0)
    };
    BRIGHT.store(next, Relaxed);
}
pub fn saturation_step(value: u8, increase: bool) -> u8 {
    if increase {
        SAT_LEVELS
            .iter()
            .copied()
            .find(|v| *v > value)
            .unwrap_or(255)
    } else {
        SAT_LEVELS
            .iter()
            .copied()
            .rev()
            .find(|v| *v < value)
            .unwrap_or(0)
    }
}

pub fn from_keycode(code: u16) -> Option<LightAction> {
    use LightAction::*;
    Some(match code {
        0x7800 => BacklightOn,
        0x7801 => BacklightOff,
        0x7802 => BacklightToggle,
        0x7803 => BacklightDown,
        0x7804 => BacklightUp,
        0x7805 => BacklightStep,
        0x7806 => BacklightToggleBreathing,
        0x7820 => RgbTog,
        0x7821 => RgbModeForward,
        0x7822 => RgbModeReverse,
        0x7823 => RgbHui,
        0x7824 => RgbHud,
        0x7825 => RgbSai,
        0x7826 => RgbSad,
        0x7827 => RgbVai,
        0x7828 => RgbVad,
        0x7829 => RgbSpi,
        0x782a => RgbSpd,
        0x782b => RgbModePlain,
        0x782c => RgbModeBreathe,
        0x782d => RgbModeRainbow,
        0x782e => RgbModeSwirl,
        _ => return None,
    })
}
pub fn to_keycode(action: LightAction) -> Option<u16> {
    (0x7800..=0x782e).find(|code| from_keycode(*code) == Some(action))
}
/// Select a mode through any user-facing control, remembering an OFF transition.
pub fn set_mode(mode: u8) {
    let mode = mode.min(MODE_COUNT - 1);
    let old = RGB.swap(mode, Relaxed);
    // OFF/ON and Vial's repeated GUIDE writes (e.g. brightness edits) are
    // transparent to the effect that GUIDE temporarily replaced.
    if mode == 0 && old != 0 && !(old == 4 && LAST_ON.load(Relaxed) == 0) {
        BEFORE_GUIDE.store(old, Relaxed);
        BEFORE_GUIDE_ON.store(LAST_ON.load(Relaxed), Relaxed);
    }
    if mode == 4 && old != 4 {
        LAST_ON.store(old, Relaxed);
    }
    if mode != 0 && mode != 4 {
        BEFORE_GUIDE.store(255, Relaxed);
    }
}
pub fn toggle() {
    if RGB.load(Relaxed) == 4 {
        set_mode(LAST_ON.load(Relaxed));
    } else {
        set_mode(4);
    }
}
pub fn guide_toggle() {
    if RGB.load(Relaxed) == 0 {
        let previous = BEFORE_GUIDE.load(Relaxed);
        set_mode(if previous < MODE_COUNT { previous } else { 3 });
        if previous == 4 {
            LAST_ON.store(BEFORE_GUIDE_ON.load(Relaxed), Relaxed);
        }
    } else {
        let previous = RGB.load(Relaxed);
        BEFORE_GUIDE_ON.store(LAST_ON.load(Relaxed), Relaxed);
        set_mode(0);
        BEFORE_GUIDE.store(previous, Relaxed);
    }
}
pub fn step(next: bool) {
    let old = RGB.load(Relaxed).min(MODE_COUNT - 1);
    set_mode(if next {
        (old + 1) % MODE_COUNT
    } else {
        (old + MODE_COUNT - 1) % MODE_COUNT
    });
}
pub fn action(a: LightAction) {
    use LightAction::*;
    match a {
        BacklightOn => {
            if RGB.load(Relaxed) == 4 {
                set_mode(LAST_ON.load(Relaxed));
            }
        }
        BacklightOff => set_mode(4),
        BacklightToggle | RgbTog => toggle(),
        BacklightStep | RgbModeForward => step(true),
        RgbModeReverse => step(false),
        BacklightUp | RgbVai => adjust_brightness(true),
        BacklightDown | RgbVad => adjust_brightness(false),
        RgbHui | RgbHud => {
            HUE.store(
                if a == RgbHui {
                    HUE.load(Relaxed).wrapping_add(8)
                } else {
                    HUE.load(Relaxed).wrapping_sub(8)
                },
                Relaxed,
            );
            if RGB.load(Relaxed) <= 4 {
                set_mode(5);
            }
        }
        RgbSai | RgbSad => {
            let value = if RGB.load(Relaxed) == 3 {
                0
            } else {
                SAT.load(Relaxed)
            };
            SAT.store(saturation_step(value, a == RgbSai), Relaxed);
            if RGB.load(Relaxed) <= 4 {
                set_mode(5);
            }
        }
        RgbSpi | RgbSpd => {
            SPEED.store(
                if a == RgbSpi {
                    SPEED.load(Relaxed).saturating_add(8)
                } else {
                    SPEED.load(Relaxed).saturating_sub(8)
                },
                Relaxed,
            );
        }
        RgbModePlain => set_mode(5),
        RgbModeBreathe | BacklightToggleBreathing => set_mode(6),
        RgbModeRainbow => set_mode(7),
        RgbModeSwirl => set_mode(2),
        _ => {}
    }
}
/// Handle the exact 32-byte packets used by Vial 0.7.5. Unsupported writes return 0xff.
pub fn packet(request: &[u8; 32], reply: &mut [u8; 32]) {
    match (request[0], request[1]) {
        (0x08, 0x40) => {
            reply[2..].fill(0);
            reply[2] = 1;
            reply[4] = 255;
        }
        (0x08, 0x41) => {
            reply[2..].fill(0);
            let mode: u16 = vial_mode(RGB.load(Relaxed));
            reply[2..4].copy_from_slice(&mode.to_le_bytes());
            reply[4] = SPEED.load(Relaxed);
            reply[5] = HUE.load(Relaxed);
            reply[6] = vial_sat(RGB.load(Relaxed));
            reply[7] = ((BRIGHT.load(Relaxed) as u16 * 255 + 50) / 100) as u8;
        }
        (0x08, 0x42) => {
            reply[2..].fill(255);
            let after = u16::from_le_bytes([request[2], request[3]]);
            let mut pos = 2;
            for mode in [2u16, 3, 6, 13, 14] {
                if mode > after {
                    reply[pos..pos + 2].copy_from_slice(&mode.to_le_bytes());
                    pos += 2;
                }
            }
        }
        (0x07, 0x41) => {
            let mode = u16::from_le_bytes([request[2], request[3]]);
            let mapped = match mode {
                0 => 4,
                2 => 5,
                3 => 0,
                6 => 6,
                13 => 7,
                14 => 2,
                _ => {
                    reply[0] = 255;
                    return;
                }
            };
            let current = RGB.load(Relaxed);
            // Vial repeats its reported effect and HSV while moving the brightness
            // slider. Mode 2 is the wire alias for local LAYER/WHITE/PER KEY; retain
            // that richer local mode when the other reported controls are unchanged.
            let brightness_only = matches!(current, 1 | 3 | 8)
                && mode == vial_mode(current)
                && request[4] == SPEED.load(Relaxed)
                && request[5] == HUE.load(Relaxed)
                && request[6] == vial_sat(current);
            if !brightness_only {
                set_mode(mapped);
                SPEED.store(request[4], Relaxed);
                HUE.store(request[5], Relaxed);
                SAT.store(request[6], Relaxed);
            }
            BRIGHT.store(((request[7] as u16 * 100 + 127) / 255) as u8, Relaxed);
        }
        // Persistence is handled by the dedicated asynchronous Save path; never
        // acknowledge it from this synchronous packet handler.
        _ => {
            reply[0] = 255;
        }
    }
}
fn hue(h: u8) -> [u8; 3] {
    let region = h / 43;
    let rem = (h % 43) as u16 * 6;
    match region {
        0 => [255, rem as u8, 0],
        1 => [(255 - rem) as u8, 255, 0],
        2 => [0, 255, rem as u8],
        3 => [0, (255 - rem) as u8, 255],
        4 => [rem as u8, 0, 255],
        _ => [255, 0, (255 - rem) as u8],
    }
}
pub fn color(mode: u8, bright: u8, layer: u8, tick: u64, index: usize) -> [u8; 3] {
    const GROUP: [u8; 36] = [
        255, 255, 255, 255, 255, 255, 255, 4, 0, 0, 0, 0, 0, 0, 0, 0, 4, 4, 1, 1, 1, 1, 2, 2, 2, 2,
        4, 4, 3, 3, 3, 3, 3, 3, 3, 3,
    ];
    const PALETTE: [[u8; 3]; 5] = [
        [185, 160, 196],
        [212, 179, 107],
        [128, 170, 167],
        [149, 180, 123],
        [199, 214, 194],
    ];
    const LAYERS: [[u8; 3]; 8] = [
        [180, 210, 255],
        [255, 130, 50],
        [80, 190, 255],
        [210, 100, 255],
        [100, 230, 120],
        [255, 110, 170],
        [240, 210, 70],
        [170, 160, 255],
    ];
    let speed = 80 - SPEED.load(Relaxed) as u64 * 75 / 255;
    let mut value = match mode {
        0 => {
            if GROUP[index] < 5 {
                PALETTE[GROUP[index] as usize]
            } else {
                [0; 3]
            }
        }
        1 => LAYERS[(layer as usize).min(7)],
        2 => hue(((tick / speed) as u8).wrapping_add((index as u8).wrapping_mul(7))),
        3 => [255; 3],
        5 | 6 => hue(HUE.load(Relaxed)),
        7 => hue((tick / speed) as u8),
        8 => crate::panda_colors::color(layer, index, tick),
        _ => [0; 3],
    };
    if matches!(mode, 2 | 5 | 6 | 7) {
        let s = SAT.load(Relaxed) as u32;
        value = value.map(|v| (255 - (255 - v as u32) * s / 255) as u8);
    }
    let factor = if mode == 6 {
        let phase = (tick / (speed * 4) % 510) as u32;
        if phase < 255 { phase } else { 510 - phase }
    } else {
        255
    };
    value.map(|v| (v as u32 * bright.min(100) as u32 * 48 * factor / (255 * 100 * 255)) as u8)
}

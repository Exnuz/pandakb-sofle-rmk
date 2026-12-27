//! Shared lighting implementation for OLED menu, VialRGB packets and RGB keycodes.
use crate::panda_ui::{BRIGHT, RGB};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use rmk_types::action::LightAction;
pub static HUE: AtomicU8 = AtomicU8::new(0);
pub static SAT: AtomicU8 = AtomicU8::new(255);
pub static SPEED: AtomicU8 = AtomicU8::new(128);
// Independent coalescing signals. Waiting on RGB_WAKE from the OLED task
// would consume notifications intended for the SPI renderer.
pub static OLED_WAKE: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
pub static RGB_WAKE: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
pub static SPLIT_WAKE: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
pub fn wake() {
    OLED_WAKE.signal(());
    RGB_WAKE.signal(());
    SPLIT_WAKE.signal(());
}
static LAST_ON: AtomicU8 = AtomicU8::new(3);
static BEFORE_GUIDE: AtomicU8 = AtomicU8::new(255);
static BEFORE_GUIDE_ON: AtomicU8 = AtomicU8::new(3);
pub const MODE_COUNT: u8 = 17;
pub const SAT_LEVELS: [u8; 10] = [0, 28, 57, 85, 113, 142, 170, 198, 227, 255];
pub const BRIGHTNESS_LEVELS: [u8; 10] = [0, 11, 22, 33, 44, 56, 67, 78, 89, 100];

pub static PROFILE: AtomicU8 = AtomicU8::new(0);
pub const PROFILE_COUNT: u8 = 5;
pub const PROFILE_STATE_BYTES: usize = 34;
const PROFILE_MARKER: u8 = 0xad;
pub static ZONE: AtomicU8 = AtomicU8::new(0);
pub static CAPS_INDICATOR: AtomicBool = AtomicBool::new(false);
pub static LOW_BATTERY: AtomicBool = AtomicBool::new(false);
static BATTERY: AtomicU8 = AtomicU8::new(255);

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
// A pair stores a mode and the mode to resume from OFF. The latter is
// meaningful only in OFF. Keep old encodings including 3F (no Guide history).
// E0..E6 are effects 10..16, E7..ED are OFF with resume 10..16.
fn pair(mode: u8, on: u8) -> u8 {
    if mode == 255 {
        return 0x3f;
    }
    if mode >= 10 {
        return 0xe0 + mode - 10;
    }
    if on >= 10 && mode == 4 {
        return 0xe7 + on - 10;
    }
    mode | (if on >= 10 { 3 } else { non_off(on) } << 4)
}
fn unpack(b: u8) -> (u8, u8) {
    match b {
        0xe0..=0xe6 => (b - 0xe0 + 10, 3),
        0xe7..=0xed => (4, b - 0xe7 + 10),
        _ => (if b & 15 == 15 { 255 } else { b & 15 }, b >> 4),
    }
}
pub fn legacy_profiles(state: &mut [u8; PROFILE_STATE_BYTES]) {
    for slot in state[..30].chunks_exact_mut(6) {
        for b in &mut slot[..2] {
            *b = match *b {
                0xe0..=0xe6 => 0x38,
                0xe7..=0xed => 0x84,
                v => v,
            };
        }
    }
}
fn capture_profile() -> [u8; 6] {
    [
        pair(RGB.load(Relaxed).min(MODE_COUNT - 1), LAST_ON.load(Relaxed)),
        pair(BEFORE_GUIDE.load(Relaxed), BEFORE_GUIDE_ON.load(Relaxed)),
        BRIGHT.load(Relaxed).min(100),
        HUE.load(Relaxed),
        SAT.load(Relaxed),
        SPEED.load(Relaxed),
    ]
}
fn install_profile(bytes: [u8; 6]) {
    let (mode, on) = unpack(bytes[0]);
    let (before, before_on) = unpack(bytes[1]);
    RGB.store(mode, Relaxed);
    LAST_ON.store(on, Relaxed);
    BEFORE_GUIDE.store(before, Relaxed);
    BEFORE_GUIDE_ON.store(before_on, Relaxed);
    BRIGHT.store(bytes[2], Relaxed);
    HUE.store(bytes[3], Relaxed);
    SAT.store(bytes[4], Relaxed);
    SPEED.store(bytes[5], Relaxed);
}
pub fn export_slots() -> [u8; 26] {
    let mut out = [0; 26];
    let selected = PROFILE.load(Relaxed);
    for (i, p) in PROFILES.iter().enumerate() {
        let v = if i as u8 == selected {
            capture_profile()
        } else {
            p.read()
        };
        out[i * 5] = unpack(v[0]).0;
        out[i * 5 + 1..i * 5 + 5].copy_from_slice(&v[2..]);
    }
    out[25] = selected;
    out
}
pub fn valid_slots(data: &[u8]) -> bool {
    if data.len() != 26
        || data[25] >= 5
        || data[..25]
            .chunks_exact(5)
            .any(|p| p[0] >= MODE_COUNT || p[1] > 100)
    {
        return false;
    }
    true
}
pub fn import_slots(data: &[u8]) -> bool {
    if !valid_slots(data) {
        return false;
    }
    if data == export_slots() {
        return true;
    }
    PROFILES[PROFILE.load(Relaxed) as usize].write(capture_profile());
    for (p, v) in PROFILES.iter().zip(data[..25].chunks_exact(5)) {
        let mut slot = p.read();
        let old = unpack(slot[0]).0;
        if old != v[0] {
            slot[0] = pair(v[0], old);
            slot[1] = 0x3f;
        }
        slot[2..].copy_from_slice(&v[1..]);
        p.write(slot);
    }
    PROFILE.store(data[25], Relaxed);
    install_profile(PROFILES[data[25] as usize].read());
    crate::panda_system::mark_rgb_dirty();
    wake();
    true
}
fn valid_profile(bytes: &[u8]) -> bool {
    let valid = |b: u8, guide: bool| {
        (0xe0..=0xed).contains(&b)
            || ((b & 15 < 10 || (guide && b & 15 == 15)) && b >> 4 < 10 && b >> 4 != 4)
    };
    valid(bytes[0], false) && valid(bytes[1], true) && bytes[2] <= 100
}
/// Switch RAM profiles only. Explicit panda_persist::save_all() writes every slot.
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
    if old != index {
        crate::panda_system::mark_rgb_dirty();
    }
    wake();
    true
}
/// Compact, versioned extension stored in the unused PC04 page tail.
pub fn snapshot_profiles(out: &mut [u8; PROFILE_STATE_BYTES]) {
    let selected = PROFILE.load(Relaxed).min(PROFILE_COUNT - 1);
    PROFILES[selected as usize].write(capture_profile());
    for (bytes, slot) in out[..30].chunks_exact_mut(6).zip(&PROFILES) {
        bytes.copy_from_slice(&slot.read());
    }
    for (i, flag) in [
        ZONE.load(Relaxed) & 1 != 0,
        ZONE.load(Relaxed) & 2 != 0,
        CAPS_INDICATOR.load(Relaxed),
        LOW_BATTERY.load(Relaxed),
        crate::panda_input::ACCEL.load(Relaxed),
    ]
    .iter()
    .enumerate()
    {
        out[i * 6 + 2] |= u8::from(*flag) << 7;
    }
    // 0xAD..=0xFC holds exactly 5 profiles x 4 RGB timers x 4 debounce choices.
    // 0xA8..=0xAC remains the original RC8.8 representation.
    out[30] = PROFILE_MARKER
        + selected
        + PROFILE_COUNT
            * (crate::panda_system::RGB_TIMEOUT.load(Relaxed).min(3)
                + 4 * crate::panda_system::DEBOUNCE.load(Relaxed).min(3));
    use crate::panda_system as system;
    out[31] = system::POWER.load(Relaxed).min(2)
        | (system::TIMEOUT.load(Relaxed).min(3) << 2)
        | (u8::from(system::DISPLAY.load(Relaxed)) << 4)
        | (system::ANIMATION.load(Relaxed).min(2) << 5)
        | ((crate::panda_input::SCROLL.load(Relaxed).min(2) >> 1) << 7);
    out[32] = system::CONTRAST.load(Relaxed);
    out[33] = system::MENU_TIMEOUT.load(Relaxed).min(3)
        | (system::GEAR.load(Relaxed).min(6) << 2)
        | (crate::panda_input::GEAR.load(Relaxed).min(2) << 5)
        | ((crate::panda_input::SCROLL.load(Relaxed).min(2) & 1) << 7);
}
pub fn restore_profiles(bytes: &[u8; PROFILE_STATE_BYTES]) -> bool {
    let modern = (PROFILE_MARKER..=0xfc).contains(&bytes[30]);
    let (selected, timers) = if modern {
        let packed = bytes[30] - PROFILE_MARKER;
        (packed % PROFILE_COUNT, packed / PROFILE_COUNT)
    } else if (0xa8..=0xac).contains(&bytes[30]) {
        (bytes[30] & 7, 0)
    } else {
        return false;
    };
    let mut clean = *bytes;
    if modern {
        for i in 0..5 {
            clean[i * 6 + 2] &= 127;
        }
    }
    if (modern
        && ((((bytes[2] >> 7) & 1) | (((bytes[8] >> 7) & 1) << 1)) > 2 || (bytes[33] >> 2) & 7 > 6))
        || !clean[..30].chunks_exact(6).all(valid_profile)
        || bytes[31] & 3 > 2
        || (bytes[31] >> 5) & 3 > 2
        || (!modern && (bytes[31] & 128 != 0 || bytes[33] > 3))
        || (modern && ((bytes[33] >> 5) & 3 > 2 || ((bytes[31] >> 7) << 1 | bytes[33] >> 7) > 2))
    {
        return false;
    }
    for (source, slot) in clean[..30].chunks_exact(6).zip(&PROFILES) {
        slot.write(source.try_into().unwrap());
    }
    ZONE.store(
        if modern {
            ((bytes[2] >> 7) & 1) | (((bytes[8] >> 7) & 1) << 1)
        } else {
            0
        },
        Relaxed,
    );
    CAPS_INDICATOR.store(modern && bytes[14] & 128 != 0, Relaxed);
    LOW_BATTERY.store(modern && bytes[20] & 128 != 0, Relaxed);
    crate::panda_input::ACCEL.store(!modern || bytes[26] & 128 != 0, Relaxed);
    crate::panda_input::GEAR.store(if modern { (bytes[33] >> 5) & 3 } else { 1 }, Relaxed);
    crate::panda_input::SCROLL.store(
        if modern {
            ((bytes[31] >> 7) << 1) | (bytes[33] >> 7)
        } else {
            1
        },
        Relaxed,
    );
    install_profile(PROFILES[selected as usize].read());
    PROFILE.store(selected, Relaxed);
    use crate::panda_system as system;
    system::POWER.store(bytes[31] & 3, Relaxed);
    system::TIMEOUT.store((bytes[31] >> 2) & 3, Relaxed);
    system::DISPLAY.store(bytes[31] & 16 != 0, Relaxed);
    system::ANIMATION.store((bytes[31] >> 5) & 3, Relaxed);
    system::CONTRAST.store(bytes[32], Relaxed);
    system::MENU_TIMEOUT.store(bytes[33] & 3, Relaxed);
    system::GEAR.store(if modern { (bytes[33] >> 2) & 7 } else { 0 }, Relaxed);
    system::RGB_TIMEOUT.store(timers % 4, Relaxed);
    system::DEBOUNCE.store(timers / 4, Relaxed);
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
        pair(mode.min(MODE_COUNT - 1), 3),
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
    system::GEAR.store(0, Relaxed);
    system::RGB_TIMEOUT.store(0, Relaxed);
    system::DEBOUNCE.store(0, Relaxed);
    ZONE.store(0, Relaxed);
    CAPS_INDICATOR.store(false, Relaxed);
    LOW_BATTERY.store(false, Relaxed);
    crate::panda_input::GEAR.store(1, Relaxed);
    crate::panda_input::SCROLL.store(1, Relaxed);
    crate::panda_input::ACCEL.store(true, Relaxed);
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
    if next != value {
        crate::panda_system::mark_rgb_dirty();
    }
    BRIGHT.store(next, Relaxed);
    wake();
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
    wake();
    let mode = mode.min(MODE_COUNT - 1);
    let old = RGB.swap(mode, Relaxed);
    if mode != old {
        crate::panda_system::mark_rgb_dirty();
    }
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
    wake();
    use LightAction::*;
    let before = capture_profile();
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
    if before != capture_profile() {
        crate::panda_system::mark_rgb_dirty();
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
            let before = capture_profile();
            wake();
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
            let brightness_only = matches!(current, 1 | 3 | 8..=16)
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
            if before != capture_profile() {
                crate::panda_system::mark_rgb_dirty();
            }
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
// Coordinates are in thirds of a key pitch. Use strip order for the
// seven underside pixels, which have no individual matrix positions.
fn scenery(mode: u8, id: usize, phase: u32) -> [u8; 3] {
    let j = id % 36;
    let (a, b) = position(id);
    let x = if j < 7 {
        j as u32 * 15 / 6
    } else {
        a.min(36 - a) as u32
    };
    let y = if j < 7 { 15 } else { b as u32 };
    let col = if id < 36 { x } else { 36 - x };
    let triangle = |n: u32| (n & 255).abs_diff(128);
    let noise = |n: u32| n.wrapping_mul(2654435769) >> 24;
    let mut h = HUE.load(Relaxed);
    let v;
    match mode {
        10 => {
            h = h.wrapping_add((x * 5) as u8);
            v = 120 + x * 9;
        }
        11 => {
            let t = phase + noise(id as u32) * 13;
            let peak = 128 - triangle(t);
            v = if noise((t >> 8) * 73 + id as u32) < 56 {
                peak.saturating_sub(80) * 5 + 8
            } else {
                8
            };
        }
        12 => {
            let head = phase % 176;
            v = 255u32.saturating_sub(((head + 176 - (15 - x) * 8) % 176) * 5);
        }
        13 => {
            let wave = triangle(phase + col * 5 + y * 3);
            h = h.wrapping_add((wave / 2) as u8);
            v = 88 + triangle(phase / 2 + col * 7);
        }
        14 => v = 255u32.saturating_sub(triangle(phase).abs_diff(col * 128 / 36) * 12),
        15 => {
            let t = phase + noise(col + 3);
            v = 255u32.saturating_sub(((t + 192 - y * 8) % 192) * 6);
        }
        _ => {
            let k = phase / 8;
            let s = id as u32 * 13;
            v = 144 + (noise(k + s) * (8 - phase % 8) + noise(k + s + 1) * (phase % 8)) / 20;
        }
    }
    let sat = SAT.load(Relaxed) as u32;
    hue(h).map(|c| ((255 - (255 - c as u32) * sat / 255) * v / 255) as u8)
}
pub fn raw_color(mode: u8, layer: u8, tick: u64, global_index: usize) -> [u8; 3] {
    let index = global_index % 36;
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
        8 => crate::panda_colors::color(layer, global_index.min(71), tick),
        9 => ripple(tick, global_index.min(71)),
        10..=16 => {
            return scenery(
                mode,
                global_index.min(71),
                (tick as u32 / (10 + speed as u32 / 2)) & 0x00ff_ffff,
            );
        }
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
    value.map(|v| (v as u32 * factor / 255) as u8)
}

/// A fade can contain pixels from the previous zone. Mask the result as well.
pub fn mask_zone(frame: &mut [[u8; 3]; 36]) {
    match ZONE.load(Relaxed) {
        1 => frame[..7].fill([0; 3]),
        2 => frame[7..].fill([0; 3]),
        _ => {}
    }
}
/// Apply optional status and zone overlays before the electrical brightness cap.
pub fn overlays(mut rgb: [u8; 3], index: usize, tick: u64) -> [u8; 3] {
    let glow = index % 36 < 7;
    if (ZONE.load(Relaxed) == 1 && glow) || (ZONE.load(Relaxed) == 2 && !glow) {
        return [0; 3];
    }
    if index % 36 == 0
        && CAPS_INDICATOR.load(Relaxed)
        && crate::panda_ui::LEDS.load(Relaxed) & 2 != 0
    {
        rgb = [255; 3];
    }
    let battery = BATTERY.load(Relaxed);
    if index % 36 == 0 && LOW_BATTERY.load(Relaxed) && battery <= 10 && tick / 500 % 2 == 0 {
        rgb = [255, 0, 0];
    }
    rgb
}
pub fn set_battery(value: Option<u8>) {
    BATTERY.store(value.map(|p| p.min(100)).unwrap_or(255), Relaxed);
}
pub fn visual_key(tick: u64) -> (u8, u8, u32, u32) {
    (
        ZONE.load(Relaxed),
        u8::from(CAPS_INDICATOR.load(Relaxed))
            | (u8::from(LOW_BATTERY.load(Relaxed)) << 1)
            | ((crate::panda_ui::LEDS.load(Relaxed) & 2) << 1),
        BATTERY.load(Relaxed) as u32,
        if LOW_BATTERY.load(Relaxed) && BATTERY.load(Relaxed) <= 10 {
            (tick / 500 % 2) as u32
        } else {
            0
        },
    )
}
pub fn color(mode: u8, bright: u8, layer: u8, tick: u64, index: usize) -> [u8; 3] {
    color_with_overlay_tick(mode, bright, layer, tick, index, tick)
}
pub fn color_with_overlay_tick(
    mode: u8,
    bright: u8,
    layer: u8,
    tick: u64,
    index: usize,
    overlay_tick: u64,
) -> [u8; 3] {
    overlays(raw_color(mode, layer, tick, index), index, overlay_tick)
        .map(|v| (v as u32 * bright.min(100) as u32 * 48 / 25500) as u8)
}
const KEY_LEDS: [[u8; 6]; 10] = [
    [11, 12, 21, 22, 31, 32],
    [10, 13, 20, 23, 30, 33],
    [9, 14, 19, 24, 29, 34],
    [8, 15, 18, 25, 28, 35],
    [7, 16, 17, 26, 27, 255],
    [47, 48, 57, 58, 67, 68],
    [46, 49, 56, 59, 66, 69],
    [45, 50, 55, 60, 65, 70],
    [44, 51, 54, 61, 64, 71],
    [43, 52, 53, 62, 63, 255],
];
static REACTIVE_IDS: [AtomicU8; 8] = [const { AtomicU8::new(255) }; 8];
static REACTIVE_TIMES: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
pub static REACTIVE_REVISION: AtomicU32 = AtomicU32::new(0);
pub fn key_pressed(row: u8, col: u8) {
    wake();
    if let Some(&led) = KEY_LEDS.get(row as usize).and_then(|r| r.get(col as usize)) {
        if led < 72 {
            let i = REACTIVE_REVISION.fetch_add(1, Relaxed) as usize % 8;
            REACTIVE_IDS[i].store(255, Relaxed);
            REACTIVE_TIMES[i].store(embassy_time::Instant::now().as_millis() as u32, Relaxed);
            REACTIVE_IDS[i].store(led, Relaxed);
        }
    }
}
// Full 8-slot ripple snapshot. 7-bit global LED, 9-bit relative age
// in 2 ms units. A missing frame is repaired without replaying key actions.
static REMOTE_RIPPLE: AtomicBool = AtomicBool::new(false);
static RIPPLE_SEQ: AtomicU32 = AtomicU32::new(0);
pub fn remote_ripple() -> bool {
    REMOTE_RIPPLE.load(Relaxed)
}
pub fn enable_remote_ripple() {
    REMOTE_RIPPLE.store(true, Relaxed);
}
pub fn reset_ripple() {
    REMOTE_RIPPLE.store(false, Relaxed);
    RIPPLE_SEQ.store(0, Relaxed);
    for id in &REACTIVE_IDS {
        id.store(255, Relaxed);
    }
    REACTIVE_REVISION.fetch_add(1, Relaxed);
}
pub fn ripple_packet(now: u32, sequence: u32) -> [u8; 24] {
    let mut d = [255; 24];
    for i in 0..8 {
        let id = REACTIVE_IDS[i].load(Relaxed);
        let age = now.wrapping_sub(REACTIVE_TIMES[i].load(Relaxed));
        if id < 72 && age < 900 {
            let item = u16::from(id) | (((age / 2) as u16) << 7);
            d[2 * i..2 * i + 2].copy_from_slice(&item.to_le_bytes());
        }
    }
    d[16..20].copy_from_slice(&sequence.to_le_bytes());
    d
}
pub fn receive_ripple(d: [u8; 24], now: u32) -> bool {
    let seq = u32::from_le_bytes(d[16..20].try_into().unwrap());
    let last = RIPPLE_SEQ.load(Relaxed);
    if seq == 0 || (last != 0 && seq.wrapping_sub(last) as i32 <= 0) {
        return false;
    }
    let slots: [u16; 8] = core::array::from_fn(|i| u16::from_le_bytes([d[2 * i], d[2 * i + 1]]));
    if slots
        .iter()
        .any(|&v| v != 65535 && (v & 127 >= 72 || v >> 7 >= 450))
    {
        return false;
    }
    for (i, v) in slots.into_iter().enumerate() {
        REACTIVE_TIMES[i].store(now.wrapping_sub(u32::from(v >> 7) * 2), Relaxed);
        REACTIVE_IDS[i].store(if v == 65535 { 255 } else { (v & 127) as u8 }, Relaxed);
    }
    RIPPLE_SEQ.store(seq, Relaxed);
    REMOTE_RIPPLE.store(true, Relaxed);
    REACTIVE_REVISION.fetch_add(1, Relaxed);
    RGB_WAKE.signal(());
    true
}
pub fn expire_ripples(now:u32) {
    for i in 0..8 {
        if now.wrapping_sub(REACTIVE_TIMES[i].load(Relaxed)) >= 900 {
            REACTIVE_IDS[i].store(255,Relaxed);
        }
    }
}
pub fn reactive_active(tick: u64) -> bool {
    (0..8).any(|i| {
        REACTIVE_IDS[i].load(Relaxed) < 72
            && (tick as u32).wrapping_sub(REACTIVE_TIMES[i].load(Relaxed)) < 900
    })
}
const POSITIONS: [(i16, i16); 72] = [
    (3, 6),
    (3, 6),
    (3, 6),
    (3, 6),
    (3, 6),
    (3, 6),
    (3, 6),
    (0, 12),
    (0, 9),
    (0, 6),
    (0, 3),
    (0, 0),
    (3, 0),
    (3, 3),
    (3, 6),
    (3, 9),
    (3, 12),
    (6, 12),
    (6, 9),
    (6, 6),
    (6, 3),
    (6, 0),
    (9, 0),
    (9, 3),
    (9, 6),
    (9, 9),
    (9, 12),
    (12, 12),
    (12, 9),
    (12, 6),
    (12, 3),
    (12, 0),
    (15, 0),
    (15, 3),
    (15, 6),
    (15, 9),
    (30, 6),
    (30, 6),
    (30, 6),
    (30, 6),
    (30, 6),
    (30, 6),
    (30, 6),
    (36, 12),
    (36, 9),
    (36, 6),
    (36, 3),
    (36, 0),
    (33, 0),
    (33, 3),
    (33, 6),
    (33, 9),
    (33, 12),
    (30, 12),
    (30, 9),
    (30, 6),
    (30, 3),
    (30, 0),
    (27, 0),
    (27, 3),
    (27, 6),
    (27, 9),
    (27, 12),
    (24, 12),
    (24, 9),
    (24, 6),
    (24, 3),
    (24, 0),
    (21, 0),
    (21, 3),
    (21, 6),
    (21, 9),
];
fn position(led: usize) -> (i16, i16) {
    POSITIONS[led.min(71)]
}
fn ripple(tick: u64, index: usize) -> [u8; 3] {
    let (x, y) = position(index);
    let mut strength = 0u32;
    for i in 0..8 {
        let id = REACTIVE_IDS[i].load(Relaxed);
        if id >= 72 {
            continue;
        }
        let age = (tick as u32).wrapping_sub(REACTIVE_TIMES[i].load(Relaxed));
        if age >= 900 {
            continue;
        }
        let (a, b) = position(id as usize);
        let distance = (x - a).abs() + (y - b).abs();
        let ring = (distance - age as i16 / 30).abs() as u32;
        let v = 255u32.saturating_sub(ring * 64) * (900 - age) / 900;
        strength = strength.max(v);
    }
    let sat = SAT.load(Relaxed) as u32;
    hue(HUE.load(Relaxed)).map(|v| ((255 - (255 - v as u32) * sat / 255) * strength / 255) as u8)
}

//! Shared local display preferences and the public menu schema.
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed};
pub const VERSION: u16 = 0x093d;
// The boot label and protocol version must always refer to the same build.
pub const BOOT_LABEL: &str = {
    let major = (VERSION >> 8) as u8;
    let minor = VERSION as u8;
    core::assert!(major < 10 && minor < 100);
    const LABEL: [u8; 6] = [
        b'R', b'C', b'0' + (VERSION >> 8) as u8, b'.',
        b'0' + VERSION as u8 / 10, b'0' + VERSION as u8 % 10,
    ];
    match core::str::from_utf8(&LABEL) {
        Ok(label) => label,
        Err(_) => core::panic!("invalid boot label"),
    }
};
pub static DEBOUNCE: AtomicU8 = AtomicU8::new(0);
pub fn debounce_ms(default: u16) -> u16 {
    match DEBOUNCE.load(Relaxed) {
        1 => 5,
        2 => 12,
        3 => 16,
        _ => default,
    }
}
pub static RGB_TIMEOUT: AtomicU8 = AtomicU8::new(0);
pub static GESTURE_RATE: AtomicU8 = AtomicU8::new(0);
pub static VOLUME_EVENT: AtomicU8 = AtomicU8::new(0);
pub static FLASH_FAULT: AtomicU8 = AtomicU8::new(0);
pub static LEFT_BATTERY: AtomicU8 = AtomicU8::new(255);
pub static RECONNECTS: AtomicU8 = AtomicU8::new(0);
pub static RETRIES: AtomicU8 = AtomicU8::new(0);
static SYSTEM_DIRTY: AtomicBool = AtomicBool::new(false);
pub static SYS_REV: AtomicU16 = AtomicU16::new(0);
pub static DIRTY: AtomicBool = AtomicBool::new(false);
pub static SAVED: AtomicBool = AtomicBool::new(false);
pub fn settings_revision() -> u32 {
    crate::panda_colors::REVISION
        .load(Relaxed)
        .wrapping_add(SYS_REV.load(Relaxed) as u32)
}
pub fn mark_saved_if(revision: u32) -> bool {
    if settings_revision() == revision {
        mark_saved();
        true
    } else {
        false
    }
}
pub fn mark_dirty() {
    SYS_REV.fetch_add(1, Relaxed);
    SYSTEM_DIRTY.store(true, Relaxed);
    DIRTY.store(true, Relaxed);
    SAVED.store(false, Relaxed);
}
pub fn rgb_saved(rev: u32) {
    if crate::panda_colors::REVISION.load(Relaxed) == rev {
        let other = SYSTEM_DIRTY.load(Relaxed);
        DIRTY.store(other, Relaxed);
        SAVED.store(!other, Relaxed);
    }
}
pub fn mark_rgb_dirty() {
    crate::panda_colors::invalidate();
    DIRTY.store(true, Relaxed);
    SAVED.store(false, Relaxed);
}
pub fn mark_saved() {
    SYSTEM_DIRTY.store(false, Relaxed);
    DIRTY.store(false, Relaxed);
    SAVED.store(true, Relaxed);
}
pub static RUSSIAN: AtomicBool = AtomicBool::new(false);
pub static GEAR: AtomicU8 = AtomicU8::new(0);
pub static RIGHT_VERSION: AtomicU16 = AtomicU16::new(0);
pub static RECEIVER_VERSION: AtomicU16 = AtomicU16::new(0);
pub static RIGHT_BATTERY: AtomicU8 = AtomicU8::new(255);
pub static PHASE_OFFSET: AtomicU32 = AtomicU32::new(0);
pub static POWER: AtomicU8 = AtomicU8::new(0);
pub static TIMEOUT: AtomicU8 = AtomicU8::new(0);
pub static MENU_TIMEOUT: AtomicU8 = AtomicU8::new(0);
pub static CONTRAST: AtomicU8 = AtomicU8::new(95);
pub static DISPLAY: AtomicBool = AtomicBool::new(true);
pub static ANIMATION: AtomicU8 = AtomicU8::new(0);
// Keep absolute local uptime. Only the split protocol and timeout consumers
// need a 32-bit timestamp. Keep very old stamps stable between heartbeats,
// moving them forward by whole 2^30 ms blocks before their age can wrap.
static LAST_ACTIVITY: embassy_sync::blocking_mutex::Mutex<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    core::cell::Cell<u64>,
> = embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new(0));
pub(crate) fn record_activity(at: u64) {
    LAST_ACTIVITY.lock(|v| v.set(at));
}
pub fn activity_at(now: u64) -> u32 {
    let age = now.saturating_sub(LAST_ACTIVITY.lock(|v| v.get()));
    let age = if age >= 1 << 31 {
        (1 << 30) | (age & ((1 << 30) - 1))
    } else {
        age
    };
    (now as u32).wrapping_sub(age as u32)
}
pub(crate) fn activity() -> u32 {
    activity_at(embassy_time::Instant::now().as_millis())
}
pub static TEST: AtomicBool = AtomicBool::new(false);
pub static TEST_COUNT: AtomicU8 = AtomicU8::new(0);
pub static TEST_ROW: AtomicU8 = AtomicU8::new(255);
pub static TEST_COL: AtomicU8 = AtomicU8::new(255);
pub static TEST_ENCODER: AtomicU8 = AtomicU8::new(255);
pub(crate) static PAIR_SLOT: AtomicU8 = AtomicU8::new(255);
pub(crate) static SAVE_STATE: AtomicU8 = AtomicU8::new(0);

pub fn menu_title(page: u8) -> &'static str {
    match page {
        1 => "LINK",
        2 => "RGB",
        3 => "BRIGHT",
        4 => match PAIR_SLOT.load(Relaxed) {
            0 => "CLR BT1",
            1 => "CLR BT2",
            2 => "CLR BT3",
            3 => "CLR DG",
            _ => "CANCEL",
        },
        5 => "SYSTEM",
        6 => "VERSION",
        7 => "BATTERY",
        8 => "POWER",
        9 => "DISPLAY",
        10 => "TEST",
        11 => "PROFILE",
        12 => "CONTRAST",
        13 => "SLEEP",
        14 => "MENU",
        15 => "ANIM",
        16 => "PET",
        17 => "MENU",
        18 => "INPUT",
        19 => "STATS",
        20 => "CLR XP?",
        21 => "DFU L?",
        22 => "LIGHT",
        23 => "MOUSE",
        24 => "SCROLL",
        25 => "ZONE",
        26 => "RGB OFF",
        27 => "DEBOUNCE",
        28 => "CLR R?",
        29 => "XP LOG",
        30 => "GESTURES",
        31 => "LANG",
        32 => "HUE",
        33 => "SAT",
        34 => "SPEED",
        _ => "",
    }
}
pub fn lines(page: u8) -> &'static [&'static str] {
    match page {
        1 => &[
            "DONGLE", "BT1", "BT2", "BT3", "USB", "PAIR", "BACK",
        ],
        2 => &[
            "BRIGHT", "HUE", "SAT", "SPEED", "GUIDE", "LAYER", "WAVE", "WHITE",
            "OFF", "SOLID", "BREATHE", "RAINBOW", "PER KEY", "PROFILE", "MORE", "BACK",
        ],
        4 => &["CANCEL", "RESET"],
        5 => &[
            "VERSION", "BATTERY", "POWER", "DISPLAY", "TEST", "PROFILE", "SAVE", "STATS", "DFU L",
            "XP LOG", "BACK",
        ],
        8 => &["AUTO", "ECO", "NORMAL", "BACK"],
        9 => &[
            "OLED", "CONTRAST", "SLEEP", "MENU", "ANIM", "PET", "GESTURE", "BACK",
        ],
        11 => &["DEFAULT", "WORK", "GAMING", "NIGHT", "CUSTOM", "BACK"],
        13 => &["AUTO", "SHORT", "LONG", "NEVER", "BACK"],
        14 => &["30S", "10S", "60S", "NEVER", "BACK"],
        15 => &["NORMAL", "SLOW", "STILL", "BACK"],
        16 => &[
            "PLAIN", "GLASSES", "HEADSET", "CROWN", "TOP HAT", "MIC", "FLOWER", "BACK",
        ],
        17 => &["LINK", "LIGHT", "OLED", "POWER", "INPUT", "SYSTEM", "LANG", "BACK"],
        18 => &["MOUSE", "SCROLL", "ACCEL", "WINLOCK", "DEBOUNCE", "BACK"],
        19 => &[
            "SPEED", "SESSION", "TOTAL", "LEVEL", "HANDS", "COMBO", "AWARDS", "FINGERS", "CLR XP",
            "BACK",
        ],
        20 | 21 | 28 => &["CANCEL", "CONFIRM"],
        22 => &[
            "RIPPLE", "ZONE", "CAPS", "LOW BAT", "SLEEP", "GRADIENT", "STARS", "COMETS", "AURORA",
            "SCANNER", "RAIN", "CANDLE", "BACK",
        ],
        23 => &["SLOW", "NORMAL", "FAST", "BACK"],
        24 => &["SLOW", "NORMAL", "FAST", "BACK"],
        25 => &["ALL", "KEYS", "GLOW", "BACK"],
        26 => &["AUTO", "20 SEC", "5 MIN", "NEVER", "BACK"],
        27 => &["8 MS", "5 MS", "12 MS", "16 MS", "BACK"],
        30 => &["NORMAL", "RARE", "OFTEN", "OFF", "BACK"],
        31 => &["EN", "RU", "BACK"],
        _ => &[],
    }
}
pub fn menu_line(page: u8, index: u8) -> &'static str {
    match (page, index) {
        (5, 6) => match SAVE_STATE.load(Relaxed) {
            1 => "SAVED",
            2 => "FAILED",
            3 => "WAIT",
            4 => "XP FAIL",
            5 => "CFG FAIL",
            6 => "CHANGED",
            _ => "SAVE",
        },
        (9, 0) => {
            if DISPLAY.load(Relaxed) {
                "OLED ON"
            } else {
                "OLED OFF"
            }
        }
        _ => lines(page).get(index as usize).copied().unwrap_or(""),
    }
}

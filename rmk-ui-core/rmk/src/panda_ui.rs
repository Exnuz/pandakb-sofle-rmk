//! PandaKB UI state and menu commands. No keymap or encoder assignments are overwritten.
use crate::event::{KeyboardEvent, KeyboardEventPos};
use crate::input_device::rotary_encoder::Direction;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed};
pub static LAYER: AtomicU8 = AtomicU8::new(0);
pub static MODS: AtomicU8 = AtomicU8::new(0);
pub static LEDS: AtomicU8 = AtomicU8::new(0);
pub static WPM: AtomicU16 = AtomicU16::new(0);
pub static RGB: AtomicU8 = AtomicU8::new(3);
pub static BRIGHT: AtomicU8 = AtomicU8::new(20);
pub static PAGE: AtomicU8 = AtomicU8::new(0);
pub static SELECTION: AtomicU8 = AtomicU8::new(0);
// Include the page and the highlighted choice to avoid confirming a changed
// target if the other encoder moves or reopens the menu during a click.
static MENU_BUTTONS: [AtomicU16; 2] = [const { AtomicU16::new(0) }; 2];
static ESC_RELEASE: AtomicBool = AtomicBool::new(false);
static LAST_INPUT: AtomicU32 = AtomicU32::new(0);
fn now() -> u32 {
    embassy_time::Instant::now().as_millis() as u32
}
pub fn connection() -> crate::types::connection::ConnectionStatus {
    crate::state::current_connection_status()
}
pub fn battery() -> crate::types::battery::BatteryStatus {
    crate::input_device::battery::current_battery_status()
}
pub fn usb_powered() -> bool {
    embassy_nrf::pac::POWER.usbregstatus().read().vbusdetect()
}
use crate::{panda_lighting as light, panda_system as sys};
static ENCODER_CAPTURE: AtomicU8 = AtomicU8::new(0);
static TEST_HELD: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static TEST_SEEN: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static ESC_AT: AtomicU32 = AtomicU32::new(0);
pub fn touch() {
    let tick = embassy_time::Instant::now().as_millis();
    light::wake();
    LAST_INPUT.store(tick as u32, Relaxed);
    sys::record_activity(tick);
}
pub fn timeout() {
    if PAGE.load(Relaxed) == 0 {
        return;
    }
    if sys::TEST.load(Relaxed) {
        // Also allow a broken Escape switch to recover without a reset.
        if now().wrapping_sub(LAST_INPUT.load(Relaxed)) >= 120_000
            || (TEST_HELD[0].load(Relaxed) & 1 != 0
                && now().wrapping_sub(ESC_AT.load(Relaxed)) >= 2000)
        {
            open(0);
        }
        return;
    }
    let limit = match sys::MENU_TIMEOUT.load(Relaxed) {
        1 => 10000,
        2 => 60000,
        3 => return,
        _ => 30000,
    };
    if now().wrapping_sub(LAST_INPUT.load(Relaxed)) >= limit {
        open(0);
    }
}
const HISTORY_LEN: usize = 8;
static HISTORY: [AtomicU16; HISTORY_LEN] = [const { AtomicU16::new(0) }; HISTORY_LEN];
static HISTORY_DEPTH: AtomicU8 = AtomicU8::new(0);
fn open(page: u8) {
    let current = PAGE.load(Relaxed);
    if page == 0 {
        HISTORY_DEPTH.store(0, Relaxed);
    } else if current != 0 && current != page {
        let depth = HISTORY_DEPTH.load(Relaxed) as usize;
        if depth == HISTORY_LEN {
            for i in 1..HISTORY_LEN {
                HISTORY[i - 1].store(HISTORY[i].load(Relaxed), Relaxed);
            }
        }
        HISTORY[depth.min(HISTORY_LEN - 1)].store(
            u16::from_be_bytes([current, SELECTION.load(Relaxed)]),
            Relaxed,
        );
        HISTORY_DEPTH.store((depth + 1).min(HISTORY_LEN) as u8, Relaxed);
    }
    show(page, None);
}
// Freeze the OLED list while navigating it, including AUTO USB changes
// between an encoder press and release. Refresh on each new visit.
static WPM_MENU: AtomicBool = AtomicBool::new(false);
fn show(page: u8, restore: Option<u8>) {
    if page == 9 && restore.is_none() {
        WPM_MENU.store(crate::panda_link::dashboard() == 1, Relaxed);
    }
    if page == 10 {
        for item in &TEST_SEEN {
            item.store(0, Relaxed);
        }
        sys::TEST_COUNT.store(0, Relaxed);
        for item in [&sys::TEST_ROW, &sys::TEST_COL, &sys::TEST_ENCODER] {
            item.store(255, Relaxed);
        }
    }
    for button in &MENU_BUTTONS {
        // Keep ownership of any pending release, but invalidate its selection.
        if button.load(Relaxed) != 0 {
            button.store(u16::MAX, Relaxed);
        }
    }
    sys::TEST.store(page == 10, Relaxed);
    sys::SAVE_STATE.store(0, Relaxed);
    let selected = match page {
        4 => {
            sys::PAIR_SLOT.store(connection().ble.profile, Relaxed);
            0
        }
        8 => sys::POWER.load(Relaxed),
        11 => light::PROFILE.load(Relaxed),
        13 => sys::TIMEOUT.load(Relaxed),
        14 => sys::MENU_TIMEOUT.load(Relaxed),
        15 => sys::ANIMATION.load(Relaxed),
        16 => sys::GEAR.load(Relaxed).min(crate::panda_stats::unlocked()),
        23 => crate::panda_input::GEAR.load(Relaxed),
        24 => crate::panda_input::SCROLL.load(Relaxed),
        25 => light::ZONE.load(Relaxed),
        26 => sys::RGB_TIMEOUT.load(Relaxed),
        27 => sys::DEBOUNCE.load(Relaxed),
        19 => crate::panda_stats::snapshot(now()).page.min(7),
        30 => sys::GESTURE_RATE.load(Relaxed),
        31 => sys::RUSSIAN.load(Relaxed) as u8,
        _ => 0,
    };
    SELECTION.store(restore.unwrap_or(selected), Relaxed);
    PAGE.store(page, Relaxed);
    touch();
}
fn back() {
    let depth = HISTORY_DEPTH.load(Relaxed);
    if depth > 0 {
        HISTORY_DEPTH.store(depth - 1, Relaxed);
        let [page, choice] = HISTORY[(depth - 1) as usize].load(Relaxed).to_be_bytes();
        show(page, Some(choice));
        return;
    }
    let (parent, selection) = match PAGE.load(Relaxed) {
        31 => (17, 6),
        1 => (17, 0),
        2 => (17, 1),
        5 => (17, 5),
        18 => (17, 4),
        4 => (1, 5),
        16 | 30 => (9, 5),
        19 | 21 | 29 => (5, 7),
        20 => (19, 8),
        22 => (2, 14),
        23 | 24 | 27 => (18, 0),
        25 | 26 => (22, 1),
        3 => (2, 0),
        32..=34 => (2, PAGE.load(Relaxed) - 31),
        8 => (17, 3),
        9 => (17, 2),
        6 | 7 | 10 | 11 => (5, 0),
        12..=15 => (9, 0),
        _ => (0, 0),
    };
    show(parent, Some(selection));
}
fn settings_fingerprint() -> [u8; 24] {
    [
        RGB.load(Relaxed),
        BRIGHT.load(Relaxed),
        light::HUE.load(Relaxed),
        light::SAT.load(Relaxed),
        light::SPEED.load(Relaxed),
        light::PROFILE.load(Relaxed),
        sys::POWER.load(Relaxed),
        sys::TIMEOUT.load(Relaxed),
        sys::MENU_TIMEOUT.load(Relaxed),
        sys::CONTRAST.load(Relaxed),
        u8::from(sys::DISPLAY.load(Relaxed)),
        sys::ANIMATION.load(Relaxed),
        sys::GEAR.load(Relaxed),
        sys::GESTURE_RATE.load(Relaxed),
        sys::RGB_TIMEOUT.load(Relaxed),
        sys::DEBOUNCE.load(Relaxed),
        crate::panda_input::GEAR.load(Relaxed),
        crate::panda_input::SCROLL.load(Relaxed),
        u8::from(crate::panda_input::ACCEL.load(Relaxed)),
        u8::from(crate::panda_input::WIN_LOCK.load(Relaxed)),
        light::ZONE.load(Relaxed),
        u8::from(light::CAPS_INDICATOR.load(Relaxed)),
        u8::from(light::LOW_BATTERY.load(Relaxed)),
        0,
    ]
}
fn track_changes(before: [u8; 24]) {
    let after = settings_fingerprint();
    if before[6..14] != after[6..14] || before[15..19] != after[15..19] {
        sys::mark_dirty();
    }
    if before[14] != after[14] || before[20..23] != after[20..23] {
        sys::mark_rgb_dirty();
    }
}
pub fn menu_current_mask(page: u8) -> u16 {
    let choice = match page {
        1 => {
            let c = connection();
            match c.decide_active().unwrap_or(c.preferred) {
                crate::types::connection::ConnectionType::Usb => 4,
                _ => {
                    if c.ble.profile == crate::ble::profile::DONGLE_PROFILE {
                        0
                    } else {
                        c.ble.profile.min(2) + 1
                    }
                }
            }
        }
        2 => match RGB.load(Relaxed) {
            mode @ 0..=8 => mode + 4,
            9..=16 => 14,
            _ => 255,
        },
        8 => sys::POWER.load(Relaxed),
        11 => light::PROFILE.load(Relaxed),
        13 => sys::TIMEOUT.load(Relaxed),
        14 => sys::MENU_TIMEOUT.load(Relaxed),
        15 => sys::ANIMATION.load(Relaxed),
        16 => sys::GEAR.load(Relaxed),
        19 => crate::panda_stats::snapshot(now()).page.min(7),
        23 => crate::panda_input::GEAR.load(Relaxed),
        24 => crate::panda_input::SCROLL.load(Relaxed),
        25 => light::ZONE.load(Relaxed),
        26 => sys::RGB_TIMEOUT.load(Relaxed),
        27 => sys::DEBOUNCE.load(Relaxed),
        30 => sys::GESTURE_RATE.load(Relaxed),
        31 => sys::RUSSIAN.load(Relaxed) as u8,
        _ => 255,
    };
    let mut mask = if choice < 16 { 1u16 << choice } else { 0 };
    if page == 9 && sys::DISPLAY.load(Relaxed) {
        mask |= 1;
    }
    if page == 18 {
        if crate::panda_input::ACCEL.load(Relaxed) {
            mask |= 1 << 2;
        }
        if crate::panda_input::WIN_LOCK.load(Relaxed) {
            mask |= 1 << 3;
        }
    }
    if page == 22 {
        let mode = RGB.load(Relaxed);
        if (10..=16).contains(&mode) {
            mask |= 1 << (mode - 5);
        }
        if mode == 9 {
            mask |= 1;
        }
        if light::CAPS_INDICATOR.load(Relaxed) {
            mask |= 1 << 2;
        }
        if light::LOW_BATTERY.load(Relaxed) {
            mask |= 1 << 3;
        }
    }
    mask
}
pub fn menu_line(page: u8, index: u8) -> &'static str {
    match (page, index) {
        (9, 5..) if WPM_MENU.load(Relaxed) => if index == 5 { "BACK" } else { "" },
        (19, i @ 0..=7) if crate::panda_prefs::extra()[7] & (1 << i) == 0 => "HIDDEN",
        (19, 8) => match crate::panda_stats::SAVE_STATE.load(Relaxed) {
            1 => "WAIT",
            3 => "FAILED",
            _ => "CLR XP",
        },
        (16, i @ 1..=6) if i > crate::panda_stats::unlocked() => [
            "", "LVL 20", "LVL 30", "LVL 50", "LVL 100", "LVL 125", "LVL 150",
        ][i as usize],
        (18, 2) => {
            if crate::panda_input::ACCEL.load(Relaxed) {
                "ACC ON"
            } else {
                "ACC OFF"
            }
        }
        (18, 3) => {
            if crate::panda_input::WIN_LOCK.load(Relaxed) {
                "LOCK ON"
            } else {
                "LOCKOFF"
            }
        }
        (22, 2) => {
            if light::CAPS_INDICATOR.load(Relaxed) {
                "CAPS ON"
            } else {
                "CAP OFF"
            }
        }
        (22, 3) => {
            if light::LOW_BATTERY.load(Relaxed) {
                "BAT ON"
            } else {
                "BAT OFF"
            }
        }
        _ => sys::menu_line(page, index),
    }
}
fn contrast(next: bool) {
    let old = sys::CONTRAST.load(Relaxed);
    const LEVELS: [u8; 21] = [1, 2, 4, 7, 11, 16, 23, 31, 40, 51, 64, 79, 95, 111, 127, 143, 159, 183, 207, 231, 255];
    let level = if next {
        LEVELS.into_iter().find(|&v| v > old).unwrap_or(255)
    } else {
        LEVELS.into_iter().rev().find(|&v| v < old).unwrap_or(1)
    };
    sys::CONTRAST.store(level, Relaxed);
}
pub async fn command(id: u8) {
    let before = settings_fingerprint();
    touch();
    match id {
        5 => open(4),
        7 => open(28),
        9 => light::set_mode(8),
        10 => light::set_mode(3),
        11 => light::set_mode(1),
        12 => {
            sys::DISPLAY.fetch_xor(true, Relaxed);
        }
        13 | 14 => contrast(id == 13),
        15 => sys::POWER.store(if sys::POWER.load(Relaxed) == 1 { 0 } else { 1 }, Relaxed),
        16 => open(if PAGE.load(Relaxed) == 0 { 17 } else { 0 }),
        17 => rotate(false),
        18 => rotate(true),
        19 => select().await,
        20 => back(),
        21 => light::step(true),
        22 | 23 => light::adjust_brightness(id == 22),
        24 => light::guide_toggle(),
        25 => open(2),
        27 => open(7),
        28 => open(5),
        29 => open(10),
        34 => crate::panda_link::cycle_dashboard(),
        32 | 33 => crate::panda_stats::change_page(id == 32),
        30 | 31 => {
            light::profile((light::PROFILE.load(Relaxed) + if id == 30 { 1 } else { 4 }) % 5);
        }
        _ => {}
    }
    track_changes(before);
}

pub fn rotate(next: bool) {
    touch();
    let page = PAGE.load(Relaxed);
    sys::SAVE_STATE.store(0, Relaxed);
    if page == 3 {
        light::adjust_brightness(next);
        return;
    }
    if page == 12 {
        let old = sys::CONTRAST.load(Relaxed);
        contrast(next);
        if old != sys::CONTRAST.load(Relaxed) {
            sys::mark_dirty();
        }
        return;
    }
    if (32..=34).contains(&page) {
        use rmk_types::action::LightAction::*;
        light::action(match (page, next) {
            (32, true) => RgbHui, (32, false) => RgbHud,
            (33, true) => RgbSai, (33, false) => RgbSad,
            (_, true) => RgbSpi, (_, false) => RgbSpd,
        });
        return;
    }
    let count = if page == 9 && WPM_MENU.load(Relaxed) { 6 } else { sys::lines(page).len() as u8 };
    if count == 0 {
        return;
    }
    let old = SELECTION.load(Relaxed) % count;
    SELECTION.store(
        if next {
            (old + 1) % count
        } else {
            (old + count - 1) % count
        },
        Relaxed,
    );
}
async fn prefer(transport: crate::types::connection::ConnectionType) {
    crate::state::set_preferred_connection(transport);
    crate::channel::FLASH_CHANNEL
        .send(crate::storage::FlashOperationMessage::ConnectionType(
            transport,
        ))
        .await;
}
pub async fn select() {
    let before = settings_fingerprint();
    use crate::{
        ble::profile::BleProfileAction, channel::BLE_PROFILE_CHANNEL,
        types::connection::ConnectionType,
    };
    touch();
    let choice = SELECTION.load(Relaxed);
    match PAGE.load(Relaxed) {
        0 => open(17),
        1 => match choice {
            0..=3 => {
                prefer(ConnectionType::Ble).await;
                let profile = if choice == 0 {
                    crate::ble::profile::DONGLE_PROFILE
                } else {
                    choice - 1
                };
                BLE_PROFILE_CHANNEL
                    .send(BleProfileAction::Switch(profile))
                    .await;
                open(0);
            }
            4 => {
                prefer(ConnectionType::Usb).await;
                open(0);
            }
            5 => open(4),
            _ => back(),
        },
        2 => match choice {
            0 => open(3),
            1..=3 => open(choice + 31),
            4..=12 => {
                light::set_mode(choice - 4);
                open(0);
            }
            13 => open(11),
            14 => open(22),
            _ => back(),
        },
        4 => {
            let slot = sys::PAIR_SLOT.load(Relaxed);
            if choice == 1
                && slot <= crate::ble::profile::DONGLE_PROFILE
                && connection().ble.profile == slot
            {
                BLE_PROFILE_CHANNEL
                    .send(BleProfileAction::ClearSlot(slot))
                    .await;
                open(0);
            } else {
                back();
            }
        }
        5 => match choice {
            0..=5 => open(choice + 6),
            6 => {
                sys::SAVE_STATE.store(3, Relaxed);
                let system = sys::SYS_REV.load(Relaxed);
                let rgb = crate::panda_colors::REVISION.load(Relaxed);
                let saved = crate::panda_persist::save_all(system, rgb).await;
                let changed = system != sys::SYS_REV.load(Relaxed)
                    || rgb != crate::panda_colors::REVISION.load(Relaxed);
                if !saved || changed {
                    sys::SAVED.store(false, Relaxed);
                }
                sys::SAVE_STATE.store(
                    if changed {
                        6
                    } else if saved {
                        1
                    } else {
                        2
                    },
                    Relaxed,
                );
                touch();
            }
            7 => open(19),
            8 => open(21),
            9 => open(29),
            _ => back(),
        },
        8 => {
            if choice < 3 {
                sys::POWER.store(choice, Relaxed);
            }
            back();
        }
        9 => match choice {
            0 => {
                sys::DISPLAY.fetch_xor(true, Relaxed);
            }
            1..=4 => open(choice + 11),
            5.. if WPM_MENU.load(Relaxed) => back(),
            5 => open(16),
            6 => open(30),
            _ => back(),
        },
        11 => {
            if choice < 5 {
                light::profile(choice);
                open(0);
            } else {
                back();
            }
        }
        13 => {
            if choice < 4 {
                sys::TIMEOUT.store(choice, Relaxed);
            }
            back();
        }
        14 => {
            if choice < 4 {
                sys::MENU_TIMEOUT.store(choice, Relaxed);
            }
            back();
        }
        15 => {
            if choice < 3 {
                sys::ANIMATION.store(choice, Relaxed);
            }
            back();
        }
        16 => {
            if choice == 7 {
                back();
            } else if choice <= crate::panda_stats::unlocked() {
                sys::GEAR.store(choice, Relaxed);
                open(0);
            }
        }
        17 => open(
            [1, 2, 9, 8, 18, 5, 31]
                .get(choice as usize)
                .copied()
                .unwrap_or(0),
        ),
        18 => match choice {
            0 | 1 => open(23 + choice),
            2 => {
                crate::panda_input::ACCEL.fetch_xor(true, Relaxed);
            }
            3 => {
                crate::panda_input::WIN_LOCK.fetch_xor(true, Relaxed);
            }
            4 => open(27),
            _ => back(),
        },
        19 => match choice {
            0..=7 => {
                if crate::panda_prefs::extra()[7] & (1 << choice) != 0 {
                    crate::panda_stats::set_page(choice);
                    open(0);
                }
            }
            8 => match crate::panda_stats::SAVE_STATE.load(Relaxed) {
                1 => {}
                3 => {
                    crate::panda_persist::save_stats().await;
                }
                _ => open(20),
            },
            _ => back(),
        },
        20 => {
            if choice == 1 {
                crate::panda_stats::reset();
                sys::GEAR.store(0, Relaxed);
            }
            back();
        }
        21 => {
            if choice == 1 {
                crate::boot::jump_to_bootloader();
            }
            back();
        }
        22 => match choice {
            0 => {
                light::set_mode(9);
                open(0);
            }
            1 => open(25),
            2 => {
                light::CAPS_INDICATOR.fetch_xor(true, Relaxed);
            }
            3 => {
                light::LOW_BATTERY.fetch_xor(true, Relaxed);
            }
            4 => open(26),
            5..=11 => {
                light::set_mode(choice + 5);
                open(0);
            }
            _ => back(),
        },
        28 => {
            if choice == 1 {
                #[cfg(all(feature = "split", feature = "_ble"))]
                crate::event::publish_event(crate::event::ClearPeerEvent);
            }
            open(0);
        }
        27 => {
            if choice < 4 {
                sys::DEBOUNCE.store(choice, Relaxed);
            }
            back();
        }
        26 => {
            if choice < 4 {
                sys::RGB_TIMEOUT.store(choice, Relaxed);
            }
            back();
        }
        30 => {
            if choice < 4 {
                crate::panda_stats::set_gesture_rate(choice);
            }
            back();
        }
        31 => {
            if choice < 2 && sys::RUSSIAN.swap(choice == 1, Relaxed) != (choice == 1) {
                sys::mark_dirty();
            }
            back();
        }
        page @ 23..=25 => {
            if choice < 3 {
                match page {
                    23 => &crate::panda_input::GEAR,
                    24 => &crate::panda_input::SCROLL,
                    _ => &light::ZONE,
                }
                .store(choice, Relaxed);
            }
            back();
        }
        _ => back(),
    }
    track_changes(before);
}
/// Never forward restored test or menu controls to the host. A real release
/// of a key held *before* TEST must still reach its original owner.
pub fn intercept_recovery(event: KeyboardEvent) -> bool {
    match event.pos {
        KeyboardEventPos::Key(pos) if !event.pressed => cancel_recovery(pos.row, pos.col),
        KeyboardEventPos::Key(pos) if pos.row < 10 && pos.col < 6 => {
            if sys::TEST.load(Relaxed)
                || (PAGE.load(Relaxed) != 0 && pos.col == 5 && matches!(pos.row, 4 | 9))
            {
                let id = pos.row * 6 + pos.col;
                TEST_HELD[usize::from(id / 32)].fetch_or(1 << (id % 32), Relaxed);
                true
            } else {
                false
            }
        }
        KeyboardEventPos::RotaryEncoder(e) if e.id < 2 && e.direction != Direction::None => {
            let bit = 1 << (2 * e.id + u8::from(e.direction == Direction::Clockwise));
            if event.pressed {
                ENCODER_CAPTURE.fetch_or(bit, Relaxed);
                true
            } else {
                ENCODER_CAPTURE.fetch_and(!bit, Relaxed) & bit != 0
            }
        }
        _ => false,
    }
}

/// Drop a captured button without confirming a menu action on transport loss.
pub fn cancel_recovery(row: u8, col: u8) -> bool {
    if row >= 10 || col >= 6 {
        return false;
    }
    let position = row * 6 + col;
    let bit = 1u32 << (position % 32);
    let captured = TEST_HELD[usize::from(position / 32)].fetch_and(!bit, Relaxed) & bit != 0;
    let button = (row == 4 || row == 9)
        && col == 5
        && MENU_BUTTONS[usize::from(row == 9)].swap(0, Relaxed) != 0;
    captured || button
}

/// Keep releases on the same path as their presses, even across a timeout.
/// A key already held before test mode must still release on the host.
pub async fn intercept(event: KeyboardEvent) -> u8 {
    let menu = PAGE.load(Relaxed) != 0;
    let testing = sys::TEST.load(Relaxed);
    if menu {
        touch();
    }
    if event.pressed {
        sys::SAVE_STATE.store(0, Relaxed);
    }
    match event.pos {
        KeyboardEventPos::RotaryEncoder(e) if e.id < 2 && e.direction != Direction::None => {
            let index = 2 * e.id + u8::from(e.direction == Direction::Clockwise);
            let bit = 1 << index;
            if !event.pressed {
                return u8::from(ENCODER_CAPTURE.fetch_and(!bit, Relaxed) & bit != 0);
            }
            if menu {
                ENCODER_CAPTURE.fetch_or(bit, Relaxed);
                if testing {
                    sys::TEST_ENCODER.store(index, Relaxed);
                } else {
                    rotate(index & 1 != 0);
                }
                return 1;
            }
        }
        KeyboardEventPos::Key(k) if k.row < 10 && k.col < 6 => {
            let position = k.row * 6 + k.col;
            let bank = (position / 32) as usize;
            let bit = 1u32 << (position % 32);
            if !event.pressed && TEST_HELD[bank].fetch_and(!bit, Relaxed) & bit != 0 {
                return 1;
            }
            if testing && event.pressed {
                if position == 0 {
                    ESC_AT.store(now(), Relaxed);
                }
                TEST_HELD[bank].fetch_or(bit, Relaxed);
                if TEST_SEEN[bank].fetch_or(bit, Relaxed) & bit == 0 {
                    sys::TEST_COUNT.fetch_add(1, Relaxed);
                }
                sys::TEST_ROW.store(k.row, Relaxed);
                sys::TEST_COL.store(k.col, Relaxed);
                sys::TEST_ENCODER.store(255, Relaxed);
                return 1;
            }
            if position == 0 {
                if menu && event.pressed {
                    open(0);
                    ESC_RELEASE.store(true, Relaxed);
                    return 1;
                }
                if !event.pressed && ESC_RELEASE.swap(false, Relaxed) {
                    return 1;
                }
            }
            if (k.row == 4 || k.row == 9) && k.col == 5 {
                let button = &MENU_BUTTONS[usize::from(k.row == 9)];
                let target = u16::from_be_bytes([PAGE.load(Relaxed), SELECTION.load(Relaxed)]);
                if event.pressed && menu {
                    button.store(target, Relaxed);
                    return 1;
                }
                if !event.pressed {
                    let captured = button.swap(0, Relaxed);
                    if captured == 0 {
                        return 0;
                    }
                    if captured == target
                        && menu
                        && !testing
                        && (k.row == 4 || crate::DIAGNOSTIC_SPLIT.load(Relaxed) || {
                            #[cfg(all(feature = "split", feature = "_ble"))]
                            {
                                crate::split::hybrid::wired_active()
                            }
                            #[cfg(not(all(feature = "split", feature = "_ble")))]
                            {
                                false
                            }
                        })
                    {
                        select().await;
                    }
                    return 1;
                }
            }
        }
        _ => {}
    }
    0
}

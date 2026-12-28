//! Runs the actual firmware menu and framebuffer code with mocked hardware/transport.
#![allow(dead_code, non_upper_case_globals)]
macro_rules! warn {
    ($($arg:tt)*) => {
        ()
    };
}
extern crate self as embassy_nrf;
extern crate self as embassy_time;
use std::{
    future::Future,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};
#[path = "../../rmk-ui-core/rmk/src/panda_link.rs"]
mod panda_link;
mod split {
    pub mod hybrid {
        pub static ACTIVE: core::sync::atomic::AtomicBool =
            core::sync::atomic::AtomicBool::new(false);
        pub fn last_route() -> u8 { 1 }
        pub fn wired_active() -> bool {
            ACTIVE.load(core::sync::atomic::Ordering::Relaxed)
        }
        pub fn wired_presses() -> u16 {
            0x1234
        }
    }
}
static DIAGNOSTIC_SPLIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
type RawMutex = embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
#[cfg(test)]
static UI_FIXTURE: Mutex<()> = Mutex::new(());
static CLOCK: AtomicU32 = AtomicU32::new(100);
pub struct Instant(u32);
impl Instant {
    pub fn now() -> Self {
        Self(CLOCK.load(Relaxed))
    }
    pub fn as_millis(&self) -> u64 {
        self.0 as u64
    }
}
pub mod pac {
    pub static VBUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub struct Power;
    pub static POWER: Power = Power;
    impl Power {
        pub fn usbregstatus(&self) -> Self {
            Power
        }
        pub fn read(&self) -> Self {
            Power
        }
        pub fn vbusdetect(&self) -> bool {
            VBUS.load(std::sync::atomic::Ordering::Relaxed)
        }
    }
}
pub mod input_device {
    pub mod rotary_encoder {
        #[derive(Clone, Copy, PartialEq)]
        pub enum Direction {
            Clockwise,
            CounterClockwise,
            None,
        }
    }
    pub mod battery {
        pub fn current_battery_status() -> crate::types::battery::BatteryStatus {
            crate::types::battery::BatteryStatus::Unavailable
        }
    }
}
pub mod types {
    pub use rmk_types::{ble, connection};
    pub mod battery {
        pub enum BatteryStatus {
            Unavailable,
        }
    }
}
pub mod event {
    pub struct ClearPeerEvent;
    pub fn publish_event(_: ClearPeerEvent) {
        crate::LOG.lock().unwrap().push("ClearPeer".into());
    }
    use crate::input_device::rotary_encoder::Direction;
    #[derive(Clone, Copy)]
    pub struct KeyPos {
        pub row: u8,
        pub col: u8,
    }
    #[derive(Clone, Copy)]
    pub struct RotaryEncoderPos {
        pub id: u8,
        pub direction: Direction,
    }
    #[derive(Clone, Copy)]
    pub enum KeyboardEventPos {
        Key(KeyPos),
        RotaryEncoder(RotaryEncoderPos),
    }
    #[derive(Clone, Copy)]
    pub struct KeyboardEvent {
        pub pos: KeyboardEventPos,
        pub pressed: bool,
    }
}
pub mod ble {
    pub mod profile {
        pub const DONGLE_PROFILE: u8 = 3;
        #[derive(Debug)]
        pub enum BleProfileAction {
            Switch(u8),
            ClearSlot(u8),
            ClearBond,
        }
    }
}
pub mod storage {
    #[derive(Debug)]
    pub enum FlashOperationMessage {
        ConnectionType(crate::types::connection::ConnectionType),
    }
}
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub mod channel {
    pub struct Sender;
    impl Sender {
        pub async fn send<T: std::fmt::Debug>(&self, value: T) {
            crate::LOG.lock().unwrap().push(format!("{value:?}"));
        }
    }
    pub static FLASH_CHANNEL: Sender = Sender;
    pub static BLE_PROFILE_CHANNEL: Sender = Sender;
}
pub mod state {
    pub static ROUTE:super::AtomicU32=super::AtomicU32::new(0);
    pub fn route_generation()->u32{ROUTE.load(super::Relaxed)}
    use crate::types::connection::*;
    static PREF: std::sync::Mutex<ConnectionType> = std::sync::Mutex::new(ConnectionType::Usb);
    pub fn set_preferred_connection(v: ConnectionType) {
        *PREF.lock().unwrap() = v;
    }
    pub fn current_connection_status() -> ConnectionStatus {
        ConnectionStatus {
            preferred: *PREF.lock().unwrap(),
            ..ConnectionStatus::new()
        }
    }
}
#[path = "../../rmk-ui-core/rmk/src/panda_ui.rs"]
mod menu;
#[path = "../src/transition.rs"]
mod transition;
use menu as panda_ui;
mod boot {
    pub fn jump_to_bootloader() {
        crate::LOG.lock().unwrap().push("DFU".into());
    }
}
#[path = "../../rmk-ui-core/rmk/src/panda_prefs.rs"]
mod panda_prefs;
mod panda_stats {
    pub static READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    pub fn options_ready() -> bool { READY.load(Relaxed) }
    pub fn sync_day(_:u32,_:u32)->bool{false}
    pub fn freeze_activity() -> u32 { 1 }
    pub fn activity_page(_:u8,_:&mut [u8;32])->bool{false}
    pub fn set_link(_: [u8; 11]) {}
    pub fn set_duration(_: u8) {}
    pub fn set_options(_: [u8; 16]) {}
    pub fn preview_page() {
        if super::panda_prefs::extra()[7] & (1 << PAGE.load(Relaxed)) == 0 { set_page(0); }
    }
    pub fn set_page(value: u8) {
        PAGE.store(value, Relaxed);
    }
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
    pub static PAGE: AtomicU8 = AtomicU8::new(0);
    pub static SAVE_STATE: AtomicU8 = AtomicU8::new(0);
    pub static LEVEL_GEAR: AtomicU8 = AtomicU8::new(0);
    pub struct Snapshot {
        pub page: u8,
    }
    pub fn unlocked() -> u8 {
        LEVEL_GEAR.load(Relaxed)
    }
    pub fn change_page(next: bool) {
        PAGE.store(
            super::panda_prefs::next_page(PAGE.load(Relaxed), next),
            Relaxed,
        );
    }
    pub fn snapshot(_: u32) -> Snapshot {
        Snapshot {
            page: PAGE.load(Relaxed),
        }
    }
    pub fn set_gesture_rate(value: u8) {
        super::panda_system::GESTURE_RATE.store(value.min(3), Relaxed);
    }
    pub static PEAK_RESETS:super::AtomicU32=super::AtomicU32::new(0);
    pub fn reset_peak() {PEAK_RESETS.fetch_add(1,Relaxed);}
    pub fn reset() {
        LEVEL_GEAR.store(0, Relaxed);
    }
}
#[path = "../../rmk-ui-core/rmk/src/panda_input.rs"]
mod panda_input;
#[path = "../../rmk-ui-core/rmk/src/panda_system.rs"]
mod panda_system;
use panda_system as system;
mod panda_persist {
    pub static RESULT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    pub static STATS_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    pub async fn save_stats() -> bool {
        STATS_OK.load(super::Relaxed)
    }
    pub static WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    pub async fn save_all(sys:u16,rgb:u32) -> bool {
        assert_eq!(super::system::SYS_REV.load(super::Relaxed),sys);
        assert_eq!(super::panda_colors::REVISION.load(super::Relaxed),rgb);
        if !save_stats().await {return false;}
        WRITES.fetch_add(1,super::Relaxed);
        if RESULT.load(super::Relaxed){super::system::mark_saved();}
        assert_eq!(super::panda_system::menu_line(5, 6), "WAIT");
        RESULT.load(super::Relaxed)
    }
}
#[path = "../src/assets.rs"]
mod assets;
mod display;
#[path = "../src/display_update.rs"]
mod display_update;
mod features;
#[path = "../../rmk-ui-core/rmk/src/host/via/keycode_convert.rs"]
mod keycode_convert;
mod overrides;
#[path = "../../rmk-ui-core/rmk/src/panda_colors.rs"]
mod panda_colors;
#[path = "../../rmk-ui-core/rmk/src/panda_lighting.rs"]
mod panda_lighting;
#[path = "../../rmk-ui-core/rmk/src/panda_maintenance.rs"]
mod panda_maintenance;
#[path = "../../rmk-ui-core/rmk/src/panda_matrix.rs"]
mod panda_matrix;
#[path = "../../rmk-ui-core/rmk/src/panda_override.rs"]
mod panda_override;
#[path = "../../rmk-ui-core/rmk/src/panda_record.rs"]
mod panda_record;
#[path = "../../rmk-ui-core/rmk/src/panda_reply.rs"]
mod panda_reply;
#[path = "../../rmk-ui-core/rmk/src/panda_wpm.rs"]
mod panda_wpm;
mod persistence;
#[path = "../src/pixel_font.rs"]
mod pixel_font;
mod rc4;
#[path = "../src/render.rs"]
mod render;
mod rgb_profiles;
mod system_tests;
fn block_on<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let w = std::task::Waker::noop();
    match f.as_mut().poll(&mut std::task::Context::from_waker(w)) {
        std::task::Poll::Ready(v) => v,
        _ => panic!("Unexpected blocking in mocked command"),
    }
}
fn key(row: u8, col: u8, pressed: bool) -> event::KeyboardEvent {
    event::KeyboardEvent {
        pos: event::KeyboardEventPos::Key(event::KeyPos { row, col }),
        pressed,
    }
}
fn image(path: &str, f: &render::Frame) {
    let mut bytes = b"P4\n32 128\n".to_vec();
    for y in 0..128 {
        for byte in 0..4 {
            let mut b = 0;
            for bit in 0..8 {
                let x = byte * 8 + bit;
                let on = f.pixels[(y / 8) * 32 + x] & (1 << (y % 8)) != 0;
                if !on {
                    b |= 1 << (7 - bit)
                }
            }
            bytes.push(b);
        }
    }
    std::fs::write(path, bytes).unwrap();
}
#[test]
fn live_sender_tracks_right_supply_and_ba253_ages_only_fresh_samples() {
    let _fixture = UI_FIXTURE.lock().unwrap();
    use panda_link as link;
    let saved = link::settings();
    let clock = CLOCK.swap(100, Relaxed);
    let usb = pac::VBUS.swap(true, Relaxed);
    let power = system::POWER.swap(0, Relaxed);
    let version = system::RIGHT_VERSION.swap(0x0935, Relaxed);
    let radio = DIAGNOSTIC_SPLIT.swap(true, Relaxed);
    link::set_role(true);
    link::restore([0; 11]);
    link::forget_peer();
    assert!(link::right_live_eco());
    link::receive_report([1, 13, 0, 0, 0, 0, 0, 0]);
    for age in [3999, 4000, 4001] {
        CLOCK.store(100 + age, Relaxed);
        assert_eq!(link::right_live_eco(), age >= 4000);
    }
    link::receive_report([1, 12, 0, 0, 0, 0, 0, 0]);
    assert!(link::right_live_eco());
    let mut cfg = link::settings();
    cfg[2] = 1;
    link::restore(cfg);
    assert!(!link::right_live_eco());
    pac::VBUS.store(false, Relaxed);
    link::receive_report([1, 13, 0, 0, 0, 0, 0, 0]);
    assert!(link::right_live_eco());
    cfg[2] = 0;
    cfg[7] = 2;
    cfg[8] = 3;
    link::restore(cfg);
    assert!(link::right_live_eco());
    link::forget_peer();
    assert!(!link::right_live_eco());
    let mut req = [0; 32];
    req[..3].copy_from_slice(&[2, 0xba, 253]);
    let read = || {
        let mut reply = [0; 32];
        assert!(link::packet(&req, &mut reply));
        (reply[24], u16::from_le_bytes([reply[25], reply[26]]))
    };
    for sample in [55u16, 65534, 65535] {
        CLOCK.store(5000, Relaxed);
        link::ui_metrics(29, sample, Some(217), 12, true);
        for dt in [0u16, 1, 2, 4999, 5000, 5001] {
            CLOCK.store(5000 + u32::from(dt), Relaxed);
            assert_eq!(read(), if dt < 5000 { (29, sample.saturating_add(dt)) } else { (255, 65535) });
        }
    }
    link::ui_metrics(20, 1, None, 2, true);
    link::forget_peer();
    assert_eq!(read(), (255, 65535));
    link::reset_ui_metrics();
    link::restore(saved);
    pac::VBUS.store(usb, Relaxed);
    CLOCK.store(clock, Relaxed);
    system::POWER.store(power, Relaxed);
    system::RIGHT_VERSION.store(version, Relaxed);
    DIAGNOSTIC_SPLIT.store(radio, Relaxed);
}
fn check_wire_counters() {
    assert_eq!(system::BOOT_LABEL, format!("RC{}.{:02}", system::VERSION >> 8, system::VERSION & 255));
    let saved_clock = CLOCK.swap(100,Relaxed);
    let mut q = [0; 32];
    let mut out = q;
    q[..3].copy_from_slice(&[2,0xba,252]);
    split::hybrid::ACTIVE.store(true,Relaxed);
    DIAGNOSTIC_SPLIT.store(true,Relaxed);
    panda_link::control_drop(false);
    panda_link::control_drop(true);
    panda_link::control_drop(true);
    panda_link::right_counts(Some(0x00040003));
    assert!(panda_link::packet(&q,&mut out));
    assert_eq!(&out[3..11], &[57,3,1,1,0,2,0,0]);
    DIAGNOSTIC_SPLIT.store(false,Relaxed);
    for dt in [3999,4000,4001] {
        panda_link::right_counts(Some(0x00040003));
        CLOCK.fetch_add(dt,Relaxed);
        assert!(panda_link::packet(&q,&mut out));
        assert_eq!(out[10],u8::from(dt<4000));
        if dt<4000 { assert_eq!(&out[11..15], &[3,0,4,0]); }
    }
    panda_link::right_counts(Some(1));
    panda_link::reset_ui_metrics();
    assert!(panda_link::packet(&q,&mut out));
    assert_eq!(out[10],0);
    for _ in 0..65536 { panda_link::control_drop(false); }
    assert_eq!(panda_link::control_counts(),0x0002ffff);
    CLOCK.store(saved_clock,Relaxed);
    split::hybrid::ACTIVE.store(false,Relaxed);
    DIAGNOSTIC_SPLIT.store(true,Relaxed);
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--rgb-vectors") {
        rc4::vectors();
        return;
    }
    assert_eq!(
        pixel_font::glyph('.'),
        (1, [0, 0, 0, 0, 1]),
        "Release separator must be visible"
    );
    assert_eq!(menu::RGB.load(Relaxed), 3, "Default must be dim white");
    assert_eq!(block_on(menu::intercept(key(1, 1, true))), 0);
    // EC11 is fully passed through, including a five-second press.
    for duration in [100, 700, 4999, 5000, 8000] {
        CLOCK.store(1000, Relaxed);
        assert_eq!(block_on(menu::intercept(key(4, 5, true))), 0);
        CLOCK.store(1000 + duration, Relaxed);
        assert_eq!(block_on(menu::intercept(key(4, 5, false))), 0);
        assert_eq!(menu::PAGE.load(Relaxed), 0);
    }
    block_on(menu::command(26));
    assert_eq!(
        menu::PAGE.load(Relaxed),
        0,
        "Legacy hold-toggle cannot restore the removed gesture"
    );
    block_on(menu::command(16));
    assert_eq!(
        menu::PAGE.load(Relaxed),
        17,
        "Assignable Menu opens immediately on command"
    );
    block_on(menu::command(19)); // LINK
    let rotate = event::KeyboardEvent {
        pressed: true,
        pos: event::KeyboardEventPos::RotaryEncoder(event::RotaryEncoderPos {
            id: 0,
            direction: input_device::rotary_encoder::Direction::Clockwise,
        }),
    };
    assert_eq!(block_on(menu::intercept(rotate)), 1);
    assert_eq!(menu::SELECTION.load(Relaxed), 1);
    block_on(menu::command(19));
    assert!(LOG.lock().unwrap().iter().any(|s| s == "Switch(0)"));
    assert_eq!(menu::PAGE.load(Relaxed), 0);
    assert_eq!(
        state::current_connection_status().preferred,
        types::connection::ConnectionType::Ble
    );
    block_on(menu::command(16));
    assert_eq!(block_on(menu::intercept(key(0, 0, true))), 1);
    assert_eq!(block_on(menu::intercept(key(0, 0, false))), 1);
    assert_eq!(menu::PAGE.load(Relaxed), 0);
    for index in 0..5 {
        block_on(menu::command(25));
        menu::SELECTION.store(index + 4, Relaxed);
        block_on(menu::command(19));
        assert_eq!(menu::RGB.load(Relaxed), index);
    }
    block_on(menu::command(25));
    menu::SELECTION.store(0, Relaxed);
    block_on(menu::command(19));
    assert_eq!(menu::PAGE.load(Relaxed), 3);
    menu::BRIGHT.store(100, Relaxed);
    block_on(menu::intercept(rotate));
    assert_eq!(menu::BRIGHT.load(Relaxed), 100);
    menu::rotate(false);
    assert_eq!(menu::BRIGHT.load(Relaxed), 89);
    block_on(menu::command(20));
    assert_eq!(menu::PAGE.load(Relaxed), 2);
    block_on(menu::command(20));
    assert_eq!(menu::PAGE.load(Relaxed), 17);
    block_on(menu::command(20));
    assert_eq!(menu::PAGE.load(Relaxed), 0);
    block_on(menu::command(16));
    for _ in 0..6 { menu::rotate(true); }
    block_on(menu::select());
    assert_eq!(menu::PAGE.load(Relaxed), 31);
    menu::rotate(true);
    block_on(menu::select());
    assert!(system::RUSSIAN.load(Relaxed));
    assert_eq!(menu::PAGE.load(Relaxed), 17);
    assert_eq!(menu::SELECTION.load(Relaxed), 6);
    block_on(menu::select());
    assert_eq!(menu::SELECTION.load(Relaxed), 1);
    menu::rotate(false);
    block_on(menu::select());
    block_on(menu::command(20));
    assert!(!system::RUSSIAN.load(Relaxed));
    let saved = system::CONTRAST.load(Relaxed);
    menu::PAGE.store(12, Relaxed);
    system::CONTRAST.store(1, Relaxed);
    for _ in 0..21 { menu::rotate(true); }
    assert_eq!(system::CONTRAST.load(Relaxed), 255);
    for _ in 0..21 { menu::rotate(false); }
    assert_eq!(system::CONTRAST.load(Relaxed), 1);
    menu::PAGE.store(0, Relaxed);
    system::CONTRAST.store(saved, Relaxed);
    let mut lang = [0x05; panda_record::PAGE];
    assert!(!panda_record::russian(&lang));
    panda_record::pack_language(&mut lang, true);
    assert!(panda_record::russian(&lang));
    assert!(lang.iter().all(|v| v & 15 == 5));
    panda_record::strip_extra(&mut lang);
    assert!(!panda_record::russian(&lang));
    // A click started before opening the menu must still release normally.
    assert_eq!(block_on(menu::intercept(key(9, 5, true))), 0);
    block_on(menu::command(16));
    assert_eq!(block_on(menu::intercept(key(9, 5, false))), 0);
    // A consumed button press remains consumed if the menu times out before release.
    assert_eq!(block_on(menu::intercept(key(9, 5, true))), 1);
    CLOCK.store(50000, Relaxed);
    menu::timeout();
    assert_eq!(menu::PAGE.load(Relaxed), 0);
    assert_eq!(block_on(menu::intercept(key(9, 5, false))), 1);
    block_on(menu::command(16));
    block_on(menu::command(19)); // LINK
    menu::SELECTION.store(4, Relaxed);
    block_on(menu::command(19));
    assert_eq!(
        state::current_connection_status().preferred,
        types::connection::ConnectionType::Usb
    );
    assert_eq!(block_on(menu::intercept(key(4, 5, true))), 0);
    assert_eq!(block_on(menu::intercept(key(4, 5, false))), 0);
    let history = std::array::from_fn(|i| 20 + (i * 3 % 33) as u8);
    let mut model = render::Model {
        wpm: 42,
        layer: 0,
        mods: 0x22,
        leds: 2,
        battery: Some(82),
        usb: false,
        mode: 0,
        link: 2,
        page: 0,
        selection: 0,
        brightness: 20,
        history: &history,
    };
    for wpm in [0, 10, 11, 59, 60, 99, 100, 255] {
        model.wpm = wpm;
        for layer in 0..8 {
            model.layer = layer;
            for left in [true, false] {
                let f = render::Frame::draw(left, &model, 1000);
                let hw = f.hardware();
                for y in 0..128 {
                    for x in 0..32 {
                        let a = f.pixels[(y / 8) * 32 + x] & (1 << (y % 8)) != 0;
                        let b = hw[(x / 8) * 128 + 127 - y] & (1 << (x % 8)) != 0;
                        assert_eq!(a, b, "RC2 orientation changed a pixel");
                    }
                }
            }
        }
    }
    // A single top-left logical pixel moves to the opposite physical corner vs RC1.
    let mut corner = render::Frame::new();
    corner.px(0, 0, true);
    let hw = corner.hardware();
    assert_eq!(hw[127], 1);
    assert_eq!(hw.iter().map(|v| v.count_ones()).sum::<u32>(), 1);
    assert!(render::Frame::text_width("DONGLE", 1) <= 28);
    model.wpm = 42;
    model.layer = 0;
    image("left.pbm", &render::Frame::draw(true, &model, 1000));
    model.battery = Some(64);
    image("right.pbm", &render::Frame::draw(false, &model, 1000));
    model.page = 1;
    model.selection = 0;
    image("menu.pbm", &render::Frame::draw(true, &model, 1000));
    for page in 1..=3 {
        for choice in 0..8 {
            model.page = page;
            model.selection = choice;
            let _ = render::Frame::draw(true, &model, 1000);
        }
    }
    model.page = 0;
    model.link = 1;
    assert_ne!(
        render::Frame::draw(true, &model, 0).pixels,
        render::Frame::draw(true, &model, 650).pixels,
        "Connecting must blink"
    );
    model.link = 2;
    assert_eq!(
        render::Frame::draw(false, &model, 0).pixels,
        render::Frame::draw(false, &model, 650).pixels,
        "Connected must not blink"
    );
    println!(
        "PASS: 100..8000 ms EC11 presses pass through; only assigned Menu command opens menu; RC2 display is flipped 180 degrees vs RC1; real menu commands, paired button events, brightness, timeout, USB/BLE, 128 frame rotations, menus, connection blink states"
    );
    features::verify();
    rgb_profiles::verify();
    rc4::verify();
    persistence::verify();
    overrides::verify();
    system_tests::verify();
    let mut reply=[0;32];
    let mut req=[0;32];
    req[..2].copy_from_slice(&[2,0xb6]);
    panda_link::restore([0;11]);
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(reply[16],49);
    req=reply;
    req[1]=0xb7;
    req[17..19].copy_from_slice(&0x0e51u16.to_le_bytes());
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(req,reply);
    assert_eq!(panda_prefs::typing(),(5,true));
    req[17]=2;
    panda_link::packet(&req,&mut reply);
    assert_eq!(reply[0],255);
    assert_eq!(panda_link::display_options(),0x0e51);
    req[13..15].copy_from_slice(&panda_system::SYS_REV.load(Relaxed).to_le_bytes());
    req[17]=3;
    panda_link::packet(&req,&mut reply);
    assert_eq!(reply[0],255);
    panda_link::restore_display(0);
    println!("PASS RC9.53 B6/B7 settings, stale revision, reserved value, WPM options");
    display::verify();
    let mut req=[0;32];
    req[..2].copy_from_slice(&[2,0xb6]);
    assert!(panda_link::packet(&req,&mut reply));
    req=reply;
    req[1]=0xb7;
    req[19]=1;
    let before=panda_link::display_options();
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(reply,req);
    assert_eq!(panda_stats::PEAK_RESETS.load(Relaxed),1);
    req[13]^=1;
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(reply[0],255);
    assert_eq!(panda_stats::PEAK_RESETS.load(Relaxed),1);
    assert_eq!(before,panda_link::display_options());
    req=[0;32];
    req[..3].copy_from_slice(&[2,0xba,253]);
    system::RIGHT_VERSION.store(0x0935,Relaxed);
    DIAGNOSTIC_SPLIT.store(true,Relaxed);
    for delta in [4999,5000,5001,1u64<<32] {
        assert_eq!(panda_link::metrics_fresh(20,20+delta),delta<5000);
    }
    panda_link::reset_ui_metrics();
    panda_link::ui_metrics(29,55,Some(217),12,true);
    panda_link::queue_overflow();
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(&reply[23..31],&[53,29,55,0,217,0,1,0]);
    CLOCK.fetch_add(5000,Relaxed);
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(&reply[24..27],&[255;3]);
    panda_link::forget_peer();
    assert!(panda_link::packet(&req,&mut reply));
    assert_eq!(&reply[24..29],&[255;5]);
    use panda_lighting as l;
    l::reset_ripple();
    CLOCK.store(u32::MAX-50,Relaxed);
    l::key_pressed(5,3);
    let packet=l::ripple_packet(49,u32::MAX);
    let pixels=|t|core::array::from_fn::<_,36,_>(|i|l::raw_color(9,0,t,i+36));
    let first=pixels(49);
    assert!(first.iter().flatten().any(|&v|v>0));
    l::reset_ripple();
    assert!(l::receive_ripple(packet,1000));
    assert_eq!(first,pixels(1000));
    assert!(!l::receive_ripple(packet,1100));
    assert!(l::reactive_active(1799));
    assert!(!l::reactive_active(1800));
    l::expire_ripples(1800);
    assert!(!l::reactive_active((1u64<<32)+1000));
    let next=l::ripple_packet(1800,1);
    assert!(l::receive_ripple(next,1900));
    assert!(!l::receive_ripple(packet,2000));
    assert_eq!(pixels(2000),[[0u8;3];36]);
    check_wire_counters();
    println!("PASS RC9.61 PEAK, diagnostics, ripple recovery and wrap");
}

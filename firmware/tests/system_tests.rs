use super::*;
use input_device::rotary_encoder::Direction;
use panda_system as sys;

fn turn(id: u8, cw: bool, pressed: bool) -> u8 {
    let direction = if cw {
        Direction::Clockwise
    } else {
        Direction::CounterClockwise
    };
    block_on(menu::intercept(event::KeyboardEvent {
        pressed,
        pos: event::KeyboardEventPos::RotaryEncoder(event::RotaryEncoderPos { id, direction }),
    }))
}
fn pick(index: u8) {
    menu::SELECTION.store(index, Relaxed);
    block_on(menu::select());
}
fn page() -> u8 {
    menu::PAGE.load(Relaxed)
}
fn cmd(n: u8) {
    block_on(menu::command(n));
}
fn close() {
    if page() != 0 {
        cmd(16);
    }
}
fn root() {
    close();
    cmd(16);
}
pub fn verify() {
    check_pages();
    use types::connection::{ConnectionStatus, ConnectionType, UsbState};
    let mut link = ConnectionStatus::new();
    link.ble.state = types::ble::BleState::Connected;
    link.ble.profile = 3;
    link.preferred = ConnectionType::Ble;
    link.on_usb_change(UsbState::Enabled);
    assert_eq!(link.decide_active(), Some(ConnectionType::Ble));
    link.on_usb_change(UsbState::Configured);
    assert_eq!(link.decide_active(), Some(ConnectionType::Usb));
    link.preferred = ConnectionType::Ble;
    link.on_usb_change(UsbState::Suspended);
    link.on_usb_change(UsbState::Configured);
    assert_eq!(link.decide_active(), Some(ConnectionType::Ble));
    link.on_usb_change(UsbState::Disabled);
    assert_eq!(link.ble.profile, 3);
    assert_eq!(link.decide_active(), Some(ConnectionType::Ble));
    menu::PAGE.store(0, Relaxed);
    // Clear any in-flight menu rotation from the legacy harness.
    let _ = turn(0, true, false);
    for id in 0..=1 {
        for cw in [true, false] {
            assert_eq!(turn(id, cw, true), 0);
            cmd(16);
            assert_eq!(turn(id, cw, false), 0);
            assert_eq!(turn(id, cw, true), 1);
            cmd(16);
            assert_eq!(turn(id, cw, false), 1);
            cmd(16);
            assert_eq!(turn(id, cw, true), 1);
            CLOCK.fetch_add(30001, Relaxed);
            menu::timeout();
            assert_eq!(page(), 0);
            assert_eq!(turn(id, cw, false), 1);
        }
    }
    LOG.lock().unwrap().clear();
    assert_eq!(sys::lines(1), &["DONGLE","BT1","BT2","BT3","USB","PAIR","BACK"]);
    root(); pick(0); pick(6);
    assert_eq!(page(),17);
    let cfg = panda_link::settings();
    let mut wpm = cfg;
    wpm[1] = 1;
    panda_link::restore(wpm);
    root(); pick(2);
    assert_eq!(menu::menu_line(9,5),"BACK");
    assert_eq!(menu::menu_line(9,6),"");
    menu::rotate(false);
    assert_eq!(menu::SELECTION.load(Relaxed),5);
    menu::rotate(true);
    assert_eq!(menu::SELECTION.load(Relaxed),0);
    pick(5);
    assert_eq!(page(),17);
    panda_link::restore(cfg);
    for mode in 0..=16 {
        menu::RGB.store(mode, Relaxed);
        assert_eq!(menu::menu_current_mask(2),1 << if mode < 9 {mode+4} else {14});
    }
    menu::RGB.store(8, Relaxed);
    for (choice, target) in [(1,&panda_lighting::HUE),(2,&panda_lighting::SAT),(3,&panda_lighting::SPEED)] {
        let saved=target.load(Relaxed);
        target.store(128,Relaxed);
        root(); pick(1); pick(choice);
        assert_eq!(page(),31+choice);
        assert_eq!(turn(0,true,true),1);
        assert_eq!(turn(0,true,false),1);
        assert!(target.load(Relaxed)>128);
        assert_eq!(turn(1,false,true),1);
        assert_eq!(turn(1,false,false),1);
        assert!(target.load(Relaxed)<=128);
        assert_eq!(menu::RGB.load(Relaxed),8);
        cmd(19);
        assert_eq!((page(),menu::SELECTION.load(Relaxed)),(2,choice));
        target.store(saved,Relaxed);
    }
    // Every Back returns to the exact origin, including nested LIGHT pages.
    root();
    pick(1);
    assert_eq!(page(), 2);
    pick(14);
    assert_eq!(page(), 22);
    pick(1);
    assert_eq!(page(), 25);
    pick(2);
    assert_eq!(page(), 22);
    assert_eq!(menu::SELECTION.load(Relaxed), 1);
    cmd(20);
    assert_eq!((page(), menu::SELECTION.load(Relaxed)), (2, 14));
    cmd(20);
    assert_eq!((page(), menu::SELECTION.load(Relaxed)), (17, 1));
    pick(1);
    pick(15);
    assert_eq!((page(), menu::SELECTION.load(Relaxed)), (17, 1));
    for id in 10..=16 {
        root();
        pick(1);
        pick(14);
        pick(id - 5);
        assert_eq!(menu::RGB.load(Relaxed), id);
        assert_ne!(menu::menu_current_mask(22) & (1 << (id - 5)), 0);
    }
    root();
    // Current setting is independent of the highlighted candidate.
    pick(1);
    menu::RGB.store(3, Relaxed);
    assert_eq!(menu::menu_current_mask(2), 1 << 7);
    menu::SELECTION.store(0, Relaxed);
    assert_eq!(menu::menu_current_mask(2), 1 << 7);
    sys::mark_saved();
    pick(9);
    assert!(sys::DIRTY.load(Relaxed));
    assert!(!sys::SAVED.load(Relaxed));
    root();
    pick(5);
    pick(6);
    assert_eq!(sys::menu_line(5, 6), "SAVED");
    assert!(!sys::DIRTY.load(Relaxed));
    assert!(sys::SAVED.load(Relaxed));
    cmd(20);
    assert_eq!(page(), 17);
    assert!(sys::SAVED.load(Relaxed));
    let revision = sys::settings_revision();
    sys::mark_dirty();
    assert!(!sys::mark_saved_if(revision));
    assert!(sys::DIRTY.load(Relaxed));
    assert!(!sys::SAVED.load(Relaxed));
    // A failed save does not claim that changes were saved.
    sys::mark_dirty();
    root();
    pick(5);
    panda_persist::RESULT.store(false, Relaxed);
    pick(6);
    assert_eq!(sys::menu_line(5, 6), "FAILED");
    assert!(sys::DIRTY.load(Relaxed));
    let before = panda_persist::WRITES.load(Relaxed);
    panda_persist::STATS_OK.store(false, Relaxed);
    pick(6);
    assert_eq!(sys::menu_line(5, 6), "FAILED");
    panda_persist::RESULT.store(true, Relaxed);
    pick(6);
    assert_eq!(sys::menu_line(5, 6), "FAILED");
    assert_eq!(panda_persist::WRITES.load(Relaxed), before);
    panda_persist::STATS_OK.store(true, Relaxed);
    // Explicit destructive commands open cancellation-first confirmation.
    close();
    cmd(5);
    assert_eq!(page(), 4);
    pick(0);
    close();
    cmd(7);
    assert_eq!((page(), menu::SELECTION.load(Relaxed)), (28, 0));
    pick(0);
    assert_eq!(page(), 0);
    assert!(LOG.lock().unwrap().is_empty());
    cmd(7);
    pick(1);
    assert_eq!(LOG.lock().unwrap().pop().as_deref(), Some("ClearPeer"));
    root();
    pick(0);
    pick(5);
    let slot = sys::PAIR_SLOT.load(Relaxed);
    sys::PAIR_SLOT.store((slot + 1) % 4, Relaxed);
    pick(1);
    assert!(LOG.lock().unwrap().is_empty());
    assert_eq!(page(), 1);
    pick(5);
    menu::SELECTION.store(1, Relaxed);
    assert_eq!(block_on(menu::intercept(key(4, 5, true))), 1);
    menu::rotate(true);
    assert_eq!(block_on(menu::intercept(key(4, 5, false))), 1);
    assert_eq!(page(), 4);
    assert!(LOG.lock().unwrap().is_empty());
    menu::SELECTION.store(1, Relaxed);
    assert_eq!(block_on(menu::intercept(key(9, 5, true))), 1);
    DIAGNOSTIC_SPLIT.store(false, Relaxed);
    assert_eq!(block_on(menu::intercept(key(9, 5, false))), 1);
    assert!(LOG.lock().unwrap().is_empty());
    assert_eq!(block_on(menu::intercept(key(9, 5, true))), 1);
    assert!(menu::cancel_recovery(9, 5));
    assert!(!menu::cancel_recovery(9, 5));
    assert!(LOG.lock().unwrap().is_empty());
    crate::split::hybrid::ACTIVE.store(true, Relaxed);
    assert_eq!(block_on(menu::intercept(key(9, 5, true))), 1);
    assert_eq!(block_on(menu::intercept(key(9, 5, false))), 1);
    assert_eq!(LOG.lock().unwrap().len(), 1);
    LOG.lock().unwrap().clear();
    crate::split::hybrid::ACTIVE.store(false, Relaxed);
    DIAGNOSTIC_SPLIT.store(true, Relaxed);
    root();
    pick(0);
    pick(5);
    pick(1);
    assert_eq!(LOG.lock().unwrap().len(), 1);
    LOG.lock().unwrap().clear();
    sys::TEST.store(true, Relaxed);
    assert!(menu::intercept_recovery(key(7, 3, true)));
    sys::TEST.store(false, Relaxed);
    assert!(menu::intercept_recovery(key(7, 3, false)));
    assert!(!menu::intercept_recovery(key(7, 3, false)));
    // Shortcuts retain Vial IDs and the same effect mapping.
    for i in 9..13 {
        close();
        cmd(25);
        pick(i);
        assert_eq!(menu::RGB.load(Relaxed), i - 4);
    }
    for (id, mode) in [(9, 8), (10, 3), (11, 1)] {
        cmd(id);
        assert_eq!(menu::RGB.load(Relaxed), mode);
    }
    root();
    pick(2);
    pick(5);
    assert_eq!(page(), 16);
    assert_eq!(menu::menu_line(16, 2), "LVL 30");
    pick(2);
    assert_eq!(sys::GEAR.load(Relaxed), 0);
    panda_stats::LEVEL_GEAR.store(2, Relaxed);
    pick(2);
    assert_eq!(sys::GEAR.load(Relaxed), 2);
    root();
    pick(2);
    pick(6);
    assert_eq!(page(), 30);
    pick(2);
    assert_eq!(
        (
            page(),
            sys::GESTURE_RATE.load(Relaxed),
            menu::SELECTION.load(Relaxed)
        ),
        (9, 2, 6)
    );
    for selected in 0..8 {
        root();
        pick(5);
        pick(7);
        assert_eq!(page(), 19);
        pick(selected);
        assert_eq!(panda_stats::PAGE.load(Relaxed), selected);
        assert_eq!(page(), 0);
    }
    root();
    pick(5);
    pick(7);
    pick(8);
    assert_eq!(page(), 20);
    pick(0);
    assert_eq!(sys::GEAR.load(Relaxed), 2);
    assert_eq!((page(), menu::SELECTION.load(Relaxed)), (19, 8));
    pick(8);
    pick(1);
    assert_eq!(sys::GEAR.load(Relaxed), 0);
    root();
    pick(5);
    pick(9);
    assert_eq!(page(), 29);
    cmd(20);
    assert_eq!((page(), menu::SELECTION.load(Relaxed)), (5, 9));
    pick(8);
    pick(0);
    assert!(LOG.lock().unwrap().is_empty());
    root();
    pick(4);
    pick(4);
    pick(2);
    assert_eq!(sys::debounce_ms(8), 12);
    pick(3);
    assert!(panda_input::WIN_LOCK.load(Relaxed));
    pick(3);
    root();
    pick(1);
    pick(14);
    pick(4);
    pick(2);
    assert_eq!(sys::RGB_TIMEOUT.load(Relaxed), 2);
    root();
    pick(2);
    pick(3);
    pick(1);
    assert_eq!(sys::MENU_TIMEOUT.load(Relaxed), 1);
    CLOCK.store(u32::MAX - 4000, Relaxed);
    menu::touch();
    CLOCK.store(6000, Relaxed);
    menu::timeout();
    assert_eq!(page(), 0);
    close();
    cmd(28);
    pick(5);
    pick(2);
    assert_eq!(panda_lighting::PROFILE.load(Relaxed), 2);
    cmd(31);
    assert_eq!(panda_lighting::PROFILE.load(Relaxed), 1);
    cmd(30);
    // Keys held before TEST still release; all new keys are isolated across exit.
    assert_eq!(block_on(menu::intercept(key(1, 2, true))), 0);
    cmd(29);
    assert_eq!(block_on(menu::intercept(key(1, 2, false))), 0);
    for _ in 0..2 {
        for row in 0..10 {
            for col in 0..6 {
                for down in [true, false] {
                    assert_eq!(block_on(menu::intercept(key(row, col, down))), 1);
                }
            }
        }
    }
    assert_eq!(sys::TEST_COUNT.load(Relaxed), 60);
    for id in 0..2 {
        for cw in [false, true] {
            assert_eq!(turn(id, cw, true), 1);
            assert_eq!(sys::TEST_ENCODER.load(Relaxed), id * 2 + cw as u8);
            assert_eq!(turn(id, cw, false), 1);
        }
    }
    assert_eq!(block_on(menu::intercept(key(0, 0, true))), 1);
    CLOCK.fetch_add(2001, Relaxed);
    menu::timeout();
    assert_eq!(page(), 0);
    assert_eq!(block_on(menu::intercept(key(0, 0, false))), 1);
    cmd(29);
    CLOCK.fetch_add(120_000, Relaxed);
    menu::timeout();
    assert_eq!(page(), 0);
    for n in 9..=34 {
        let code = 0x7e00 + n;
        assert_eq!(
            keycode_convert::to_via_keycode(keycode_convert::from_via_keycode(code)),
            code
        );
    }
    let mut rate = panda_wpm::Estimator::new();
    for usage in [4, 27, 30, 44, 55, 89] {
        rate.record_at(usage, 2, 1, 0);
    }
    for usage in [40, 41, 42, 43, 57, 58, 79, 224] {
        rate.record_at(usage, 0, 1, 0);
    }
    for mods in [1, 4, 8, 16, 128] {
        rate.record_at(4, mods, 1, 0);
    }
    assert_eq!(rate.sample_at(250, 0, 2), 6 * 6);
    assert_eq!(rate.sample_at(2250, 0, 2), 0);
    println!(
        "PASS RC9.14: paired encoders, menu & pairing guard, 60-key test isolation, RGB profiles, time wrap, Vial IDs and text-only WPM"
    );
}

// Use the same menu strings as the adapter, including the last entry of each
// scrolling page. The optional PBM strip contains synthetic status data.
fn check_pages() {
    let history = core::array::from_fn(|i| (i * 19 % 81) as u8);
    let mut m = render::Model {
        wpm: 72,
        layer: 0,
        mods: 0,
        leds: 0,
        battery: Some(84),
        usb: false,
        mode: 0,
        link: 2,
        page: 0,
        selection: 0,
        brightness: 100,
        history: &history,
    };
    let mut s = render::SystemModel {
        version: sys::VERSION,
        right_version: sys::VERSION,
        receiver_version: sys::VERSION,
        right_battery: Some(72),
        test_count: 35,
        test_row: 3,
        test_col: 2,
        test_encoder: 3,
        ..Default::default()
    };
    let mut frames = Vec::new();
    sys::PAIR_SLOT.store(3, Relaxed);
    for page in 0..=34 {
        m.page = page;
        s.title = sys::menu_title(page);
        s.lines = core::array::from_fn(|i| sys::menu_line(page, i as u8));
        let count = sys::lines(page).len();
        assert!(count <= if page == 2 { 16 } else { s.lines.len() });
        assert!(render::Frame::text_width(s.title, 1) <= 32);
        for i in 0..count.max(1) {
            m.selection = i as u8;
            if count != 0 {
                assert!(!sys::menu_line(page, i as u8).is_empty());
                let (lo, hi) = render::menu_window(count, i as u8);
                assert!((lo..hi).contains(&i));
            }
            let frame = render::Frame::draw_with_system(true, &m, &s, 3000);
            assert!(frame.pixels.iter().any(|b| *b != 0));
            if i == match page {
                1 => 7,
                2 => 12,
                5 => 6,
                9 => 1,
                11 => 2,
                _ => 0,
            } {
                frames.push(frame);
            }
        }
    }
    m.page = 0;
    frames.push(render::Frame::draw_with_system(false, &m, &s, 3000));
    if let Some(path) = std::env::var_os("SOFLE_PREVIEW_PBM") {
        let mut bytes = format!("P4\n{} 128\n", frames.len() * 40).into_bytes();
        for y in 0..128 {
            for frame in &frames {
                for x in (0..32).step_by(8) {
                    let mut byte = 0;
                    for dx in 0..8 {
                        if frame.pixels[(y / 8) * 32 + x + dx] & (1 << (y % 8)) == 0 {
                            byte |= 1 << (7 - dx);
                        }
                    }
                    bytes.push(byte);
                }
                bytes.push(255);
            }
        }
        std::fs::write(path, bytes).unwrap();
    }
}

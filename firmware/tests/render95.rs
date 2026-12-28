//! Standalone tests/preview of the actual RC9.61 renderer, without USB/BLE devices.
#![allow(dead_code, unexpected_cfgs)]
extern crate self as embassy_time;
pub struct Instant;
impl Instant {
    pub fn now() -> Self {
        Self
    }
    pub fn as_millis(&self) -> u64 {
        100
    }
}
#[path = "../../rmk-ui-core/rmk/src/panda_history.rs"]
mod panda_history;
pub mod panda_colors {
    pub static REVISION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    pub fn invalidate() {
        REVISION.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
}
pub mod types {
    pub use rmk_types::{ble, connection};
}
#[path = "../src/display_update.rs"]
mod display_update;
#[path = "../src/pixel_font.rs"]
mod pixel_font;
#[path = "../src/render.rs"]
mod render;
#[path = "../../rmk-ui-core/rmk/src/panda_system.rs"]
mod system;
#[path = "../src/transition.rs"]
mod transition;
use render::{Frame, Model, Stats, SystemModel, frame_key};

fn model(history: &[u8; 30]) -> Model<'_> {
    Model {
        wpm: 54,
        layer: 0,
        mods: 0,
        leds: 0,
        battery: Some(84),
        usb: false,
        mode: 0,
        link: 2,
        page: 0,
        selection: 0,
        brightness: 20,
        history,
    }
}
fn settings() -> SystemModel {
    SystemModel {
        stats: Stats {
            physical: 352408,
            session_physical: 2896,
            total: 299950,
            session: 2640,
            active_secs: 720,
            lifetime_secs: 31320,
            best: 100,
            session_best: 72,
            left_keys: 190000,
            right_keys: 162408,
            combo: 42,
            combo_best: 81,
            achievements: 0b10110101,
            lost_ms: u32::MAX,
            record_ms: u32::MAX,
            avg: 44,
            ..Stats::default()
        },
        ..SystemModel::default()
    }
}
fn pixel(f: &Frame, x: usize, y: usize) -> bool {
    f.pixels[y / 8 * 32 + x] & (1 << (y % 8)) != 0
}
fn region(f: &Frame, x: usize, y: usize, w: usize, h: usize) -> Vec<bool> {
    (y..y + h)
        .flat_map(|yy| (x..x + w).map(move |xx| pixel(f, xx, yy)))
        .collect()
}

#[test]
fn route_uses_real_split_state_and_preserves_charge_and_host() {
    let history = [0; 30];
    let mut m = model(&history);
    m.battery = Some(100);
    let s = settings();
    for left in [true, false] {
        for mode in 0..=4 {
            m.mode = mode;
            for page in [0, 1, 6, 10] {
                m.page = page;
                let base = Frame::draw_with_system(left, &m, &s, 0);
                let base_key = frame_key(left, &m, &s, 0);
                for (wired_active, split_connected, label) in [
                    (true, true, "TRRS"),
                    (false, true, "BLE"),
                    (true, false, "TRRS"),
                    (false, false, "--"),
                ] {
                    let route = SystemModel {
                        split_connected,
                        wired_active,
                        ..s
                    };
                    let frame = Frame::draw_with_system(left, &m, &route, 0);
                    let mut expected = Frame::new();
                    expected.text(label, 1, 1, 1, true);
                    expected.rect(18, 1, 1, 5, true);
                    expected.px(17, 2, true);
                    expected.text("00%", 20, 1, 1, true);
                    assert_eq!(region(&frame, 0, 0, 32, 7), region(&expected, 0, 0, 32, 7));
                    if left || split_connected {
                        assert_eq!(
                            region(&frame, 0, 117, 32, 11),
                            region(&base, 0, 117, 32, 11)
                        );
                    } else {
                        expected.badge(if wired_active { "HOST?" } else { "NO LEFT" }, 117, false);
                        assert_eq!(
                            region(&frame, 0, 117, 32, 11),
                            region(&expected, 0, 117, 32, 11)
                        );
                    }
                    if frame.pixels != base.pixels {
                        assert_ne!(frame_key(left, &m, &route, 0), base_key);
                    }
                }
            }
        }
    }
}

#[test]
fn right_without_ble_never_presents_stale_telemetry() {
    let history = [120; 30];
    let mut m = model(&history);
    let mut s = settings();
    s.split_connected = false;
    s.wired_active = true;
    let frame = Frame::draw_with_system(false, &m, &s, 0);
    let key = frame_key(false, &m, &s, 0);
    s.stats.award = 2;
    s.stats.award_ms = 250;
    s.stats.page = 3;
    m.wpm += 50;
    assert_eq!(frame_key(false, &m, &s, 700), key);
    assert_eq!(
        Frame::draw_with_system(false, &m, &s, 700).pixels,
        frame.pixels
    );
    s.split_connected = true;
    let recovered = Frame::draw_with_system(false, &m, &s, 700);
    assert_ne!(frame_key(false, &m, &s, 700), key);
    assert_ne!(
        region(&recovered, 0, 10, 32, 100),
        region(&frame, 0, 10, 32, 100)
    );
}

#[test]
fn layout_header_footer_and_physical_orientation() {
    let h = [40; 30];
    let m = model(&h);
    let s = settings();
    let base = Frame::draw_with_system(true, &m, &s, 0);
    for mods in [0, 0x11, 0x22, 0x33] {
        for gear in 0..5 {
            for action in 0..5 {
                let mut current = s;
                current.stats.total = 999950;
                current.stats.gear = gear;
                current.stats.action = action;
                current.stats.action_ms = 225;
                let mut mm = model(&h);
                mm.mods = mods;
                let f = Frame::draw_with_system(true, &mm, &current, 900);
                assert_eq!(region(&base, 0, 0, 32, 7), region(&f, 0, 0, 32, 7));
                assert_eq!(region(&base, 0, 117, 32, 11), region(&f, 0, 117, 32, 11));
                let hw = f.hardware();
                for y in 0..128 {
                    for x in 0..32 {
                        assert_eq!(
                            pixel(&f, x, y),
                            hw[x / 8 * 128 + 127 - y] & (1 << (x % 8)) != 0
                        );
                    }
                }
            }
        }
    }
    let mut combined = settings();
    combined.stats.total = 137;
    combined.stats.idle_ms = 5500;
    combined.stats.action = 1;
    combined.stats.action_ms = 225;
    let mut shifted = model(&h);
    shifted.mods = 0x22;
    assert_eq!(
        region(&base, 0, 0, 32, 8),
        region(
            &Frame::draw_with_system(true, &shifted, &combined, 0),
            0,
            0,
            32,
            8
        )
    );
}
#[test]
fn paws_follow_only_physical_side_not_wpm_or_modifiers() {
    let h = [0; 30];
    let mut m = model(&h);
    m.wpm = 0;
    let mut s = settings();
    s.animation = 2;
    let plain = Frame::draw_with_system(true, &m, &s, 0);
    s.stats.paws = 1;
    let left = Frame::draw_with_system(true, &m, &s, 0);
    assert_ne!(region(&plain, 0, 37, 16, 19), region(&left, 0, 37, 16, 19));
    assert_eq!(
        region(&plain, 17, 37, 15, 19),
        region(&left, 17, 37, 15, 19)
    );
    s.stats.paws = 2;
    let right = Frame::draw_with_system(true, &m, &s, 0);
    assert_ne!(
        region(&plain, 17, 37, 15, 19),
        region(&right, 17, 37, 15, 19)
    );
    assert_eq!(region(&plain, 0, 37, 16, 19), region(&right, 0, 37, 16, 19));
    s.stats.paws = 0;
    m.wpm = 200;
    let fast = Frame::draw_with_system(true, &m, &s, 0);
    assert_eq!(region(&plain, 0, 37, 32, 19), region(&fast, 0, 37, 32, 19));
}
#[test]
fn accessories_unlock_exactly_at_their_levels_and_have_distinct_pixels() {
    let h = [0; 30];
    let m = model(&h);
    let mut s = settings();
    s.animation = 2;
    s.stats.total = 999950;
    let mut frames = Vec::new();
    for gear in 0..5 {
        s.stats.gear = gear;
        let f = Frame::draw_with_system(true, &m, &s, 0);
        assert!(!frames.contains(&f.pixels));
        frames.push(f.pixels);
    }
    for (gear, threshold) in [(1, 190000), (2, 290000), (3, 490000), (4, 990000)] {
        assert!(!render::gear_unlocked(gear, threshold - 1));
        assert!(render::gear_unlocked(gear, threshold));
    }
    s.stats.total = 0;
    s.stats.gear = 4;
    assert_eq!(Frame::draw_with_system(true, &m, &s, 0).pixels, frames[0]);
}
#[test]
fn menus_have_no_panda_and_keep_the_six_row_window() {
    let h = [0; 30];
    let mut m = model(&h);
    m.page = 17;
    let mut s = settings();
    s.title = system::menu_title(17);
    s.lines = core::array::from_fn(|i| system::menu_line(17, i as u8));
    let plain = Frame::draw_with_system(true, &m, &s, 0);
    s.stats = Stats {
        total: 999950,
        gear: 4,
        paws: 3,
        action: 1,
        action_ms: 225,
        award: 1,
        award_value: 100,
        award_ms: 700,
        link_ms: 500,
        idle_ms: 65000,
        ..Stats::default()
    };
    assert_eq!(
        plain.pixels,
        Frame::draw_with_system(true, &m, &s, 800).pixels
    );
    assert_eq!(
        frame_key(true, &m, &settings(), 0),
        frame_key(
            true,
            &m,
            &SystemModel {
                stats: s.stats,
                ..settings()
            },
            800
        )
    );
    for count in 1..=12 {
        for selected in 0..count {
            let (a, b) = render::menu_window(count, selected as u8);
            assert!(a <= selected && selected < b && b - a <= 8 && b <= count);
        }
    }
}
#[test]
fn mirrored_headers_keep_power_separate_from_host() {
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    let mut m = model(&[0; 30]);
    for wired in [true, false] {
        s.wired_active = wired;
        for usb in [true, false] {
            m.usb = usb;
            for level in [None, Some(0), Some(84), Some(99), Some(100)] {
                m.battery = level;
                let left = Frame::draw_with_system(true, &m, &s, 0);
                let right = Frame::draw_with_system(false, &m, &s, 0);
                assert_eq!(region(&left, 0, 0, 32, 7), region(&right, 0, 0, 32, 7));
                for x in [0, 16, 31] {
                    assert!(!region(&left, x, 0, 1, 7).contains(&true));
                }
                let mut expected = Frame::new();
                if usb {
                    expected.text("USB", 20, 1, 1, true);
                    assert_eq!(region(&left, 17, 1, 14, 5), region(&expected, 17, 1, 14, 5));
                }
                expected.tile("DONGLE", 1, 118, 30, 9, true);
                assert_eq!(
                    region(&left, 0, 118, 32, 10),
                    region(&expected, 0, 118, 32, 10)
                );
            }
        }
    }
}
#[test]
fn speed_digits_have_clear_edges_and_do_not_touch_labels() {
    let mut m = model(&[0; 30]);
    let mut s = settings();
    s.route_progress = 16;
    for v in [0, 1, 9, 10, 54, 99, 100, 101, 888, 999, 1000, u16::MAX] {
        m.wpm = v;
        let f = Frame::draw_with_system(false, &m, &s, 0);
        for x in [0, 31] {
            assert!(!region(&f, x, 0, 1, 128).contains(&true));
        }
        for y in [8, 14, 35, 41, 43] {
            assert!(!region(&f, 0, y, 32, 1).contains(&true));
        }
        if v == 54 || v == 888 {
            for x in [1, 30] {
                assert!(region(&f, x, 15, 1, 20).contains(&true));
            }
        }
        if v < 100 {
            assert!(!region(&f, 15, 15, 2, 20).contains(&true));
        } else {
            for x in [9, 20] {
                assert!(!region(&f, x, 15, 3, 20).contains(&true));
            }
        }
    }
}
#[test]
fn fixed_graph_has_overflow_marker_and_an_independent_mean() {
    let mut h = [180; 30];
    let m = model(&h);
    let s = settings();
    let base = Frame::draw_with_system(false, &m, &s, 0);
    assert!(region(&base, 29, 44, 1, 54).iter().all(|v| *v));
    h[29] = 220;
    let high = Frame::draw_with_system(false, &model(&h), &s, 0);
    assert_ne!(region(&base, 28, 42, 4, 1), region(&high, 28, 42, 4, 1));
    assert_eq!(region(&base, 29, 44, 1, 54), region(&high, 29, 44, 1, 54));
    let different = Frame::draw_with_system(
        false,
        &model(&h),
        &SystemModel {
            stats: Stats { avg: 12, ..s.stats },
            ..s
        },
        0,
    );
    assert_ne!(
        region(&high, 0, 103, 32, 5),
        region(&different, 0, 103, 32, 5)
    );
    assert_eq!(
        region(&high, 0, 42, 32, 58),
        region(&different, 0, 42, 32, 58)
    );
    assert_eq!(render::graph_scale(&h, 999), 180);
}
#[test]
fn history_mean_excludes_empty_startup_and_uses_samples_not_bucket_peaks() {
    let mut h = display_update::History::new();
    assert_eq!(h.average(), 0);
    h.update(0, 100);
    assert_eq!(h.average(), 100);
    h.update(500, 250);
    assert_eq!(h.average(), 100);
    h.update(1000, 0);
    assert_eq!(h.average(), 50);
    let mut rolling = display_update::History::new();
    for sec in 0..=61 {
        rolling.update(sec * 1000, sec as u16);
    }
    assert_eq!(rolling.average(), 31);
    rolling.update(120000, 80);
    assert_eq!(rolling.average(), 70);
    rolling.update(121000, 81);
    assert_eq!(rolling.average(), 80);
}
#[test]
fn no_whole_screen_shift_in_any_power_policy() {
    for mode in 0..3 {
        for timeout in 0..4 {
            for time in [0, 30000, 60000, 120000, 300000, 900000, u32::MAX] {
                let p = display_update::power_plan(
                    display_update::PowerSettings {
                        mode,
                        timeout,
                        contrast: 95,
                        display: true,
                        animation: 0,
                    },
                    time,
                    0,
                    false,
                    0,
                    20,
                );
                assert_eq!(p.shift, (0, 0));
            }
        }
    }
}
#[test]
fn all_menu_pages_and_idle_gesture_boundaries_have_safe_cache_keys() {
    let h = [40; 30];
    let mut m = model(&h);
    for page in 1..=34 {
        m.page = page;
        let s = SystemModel {
            title: system::menu_title(page),
            lines: core::array::from_fn(|i| system::menu_line(page, i as u8)),
            ..settings()
        };
        for selection in 0..16 {
            m.selection = selection;
            let mut previous = None;
            for tick in [0, 100, 350, 600, 1000] {
                let key = frame_key(true, &m, &s, tick);
                let frame = Frame::draw_with_system(true, &m, &s, tick);
                if let Some((old, pixels)) = &previous {
                    if *old == key {
                        assert_eq!(*pixels, frame.pixels);
                    }
                }
                previous = Some((key, frame.pixels));
            }
        }
    }
    m.page = 0;
    for animation in 0..3 {
        for total in [0, 41000, 100000] {
            let mut previous = None;
            for idle_ms in [
                0, 1, 4999, 5000, 5001, 5199, 5200, 6999, 7000, 9999, 10000, 29999, 30000, 59999,
                60000, 65000,
            ] {
                let s = SystemModel {
                    animation,
                    stats: Stats {
                        total,
                        idle_ms,
                        ..settings().stats
                    },
                    ..settings()
                };
                let key = frame_key(true, &m, &s, 100);
                let frame = Frame::draw_with_system(true, &m, &s, 100);
                if let Some((old, pixels)) = &previous {
                    if *old == key {
                        assert_eq!(*pixels, frame.pixels);
                    }
                }
                previous = Some((key, frame.pixels));
            }
        }
    }
}
#[test]
fn cache_hit_always_means_identical_pixels_across_age_boundaries() {
    let h = [70; 30];
    let mut m = model(&h);
    let ages = [
        0, 1, 50, 74, 75, 99, 100, 149, 150, 199, 200, 224, 225, 399, 400, 524, 525, 999, 1000,
        1799, 1800, 1999, 2000, 3499, 3500,
    ];
    for left in [true, false] {
        for page in 0..7 {
            for action in 0..5 {
                for award in 0..5 {
                    let mut last = None;
                    for age in ages {
                        let mut s = settings();
                        s.stats.page = page;
                        s.stats.action = action;
                        s.stats.action_ms = age;
                        s.stats.award = award;
                        s.stats.award_value = 2;
                        s.stats.award_ms = age;
                        s.stats.link_ms = age;
                        s.stats.idle_ms = 5000 + age as u32;
                        m.page = 0;
                        let key = frame_key(left, &m, &s, age as u64);
                        let frame = Frame::draw_with_system(left, &m, &s, age as u64);
                        if let Some((old_key, old_frame)) = &last {
                            if *old_key == key {
                                assert_eq!(*old_frame, frame.pixels);
                            }
                        }
                        last = Some((key, frame.pixels));
                    }
                }
            }
        }
    }
    let s = settings();
    let mut nearby = s;
    nearby.stats.idle_ms = 1;
    assert_eq!(frame_key(true, &m, &s, 0), frame_key(true, &m, &nearby, 0));
}
#[test]
fn award_cards_are_distinct_and_end_at_3500ms() {
    let h = [0; 30];
    let m = model(&h);
    let mut s = settings();
    let regular = Frame::draw_with_system(false, &m, &s, 0);
    let mut cards = Vec::new();
    for award in 1..5 {
        s.stats.award = award;
        s.stats.award_value = if award == 1 {
            30
        } else if award == 2 {
            2
        } else if award == 3 {
            100
        } else {
            7
        };
        s.stats.award_ms = 700;
        let f = Frame::draw_with_system(false, &m, &s, 0);
        assert!(!cards.contains(&f.pixels));
        cards.push(f.pixels);
        assert_eq!(region(&regular, 0, 0, 32, 7), region(&f, 0, 0, 32, 7));
        assert_eq!(region(&regular, 0, 117, 32, 11), region(&f, 0, 117, 32, 11));
        s.stats.award_ms = 3500;
        assert_eq!(
            Frame::draw_with_system(false, &m, &s, 0).pixels,
            regular.pixels
        );
    }
}

fn svg(f: &Frame) -> String {
    let mut out = String::from(
        "<svg viewBox='0 0 32 128' xmlns='http://www.w3.org/2000/svg' shape-rendering='crispEdges'><rect width='32' height='128' fill='#030609'/><g fill='#edfbff'>",
    );
    for y in 0..128 {
        let mut x = 0;
        while x < 32 {
            if !pixel(f, x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < 32 && pixel(f, x, y) {
                x += 1;
            }
            out.push_str(&format!(
                "<rect x='{start}' y='{y}' width='{}' height='1'/>",
                x - start
            ));
        }
    }
    out.push_str("</g></svg>");
    out
}
#[test]
fn export_actual_framebuffer_preview() {
    let Ok(path) = std::env::var("PANDA_RC95_PREVIEW") else {
        return;
    };
    let h = core::array::from_fn(|i| {
        [16, 24, 33, 55, 74, 60, 30, 18, 26, 37, 48, 66, 92, 76, 54][i / 2]
    });
    let mut examples: Vec<(&str, SystemModel, u8, u8, u8, u64)> = Vec::new();
    let base = settings();
    examples.push(("Home / speed", base, 0, 0, 0, 100));
    for (event, label) in [
        (1, "Caps"),
        (2, "Layer"),
        (3, "Brightness"),
        (4, "Volume up"),
        (5, "Volume down"),
        (6, "Wake"),
    ] {
        let mut s = base;
        s.stats.event = event;
        s.stats.event_ms = 600;
        examples.push((label, s, 0, if event == 1 { 2 } else { 0 }, 0, 600));
    }
    for (gear, label) in [
        (1, "Glasses · L20"),
        (2, "Headset · L30"),
        (3, "Crown · L50"),
        (4, "Top hat · L100"),
        (5, "Mic · L125"),
        (6, "Flower · L150"),
    ] {
        examples.push((
            label,
            SystemModel {
                stats: Stats {
                    gear,
                    total: 1499950,
                    ..base.stats
                },
                ..base
            },
            0,
            0,
            0,
            100,
        ));
    }
    for (paws, label) in [
        (1, "Physical left paw"),
        (2, "Physical right paw"),
        (3, "Both paws"),
    ] {
        examples.push((
            label,
            SystemModel {
                stats: Stats { paws, ..base.stats },
                ..base
            },
            0,
            0,
            0,
            100,
        ));
    }
    for (mods, label) in [
        (0x11, "Ctrl · hiding"),
        (0x22, "Shift · ears"),
        (0x33, "Ctrl + Shift"),
    ] {
        examples.push((label, base, mods, 0, 0, 100));
    }
    examples.push(("Caps", base, 0, 2, 0, 100));
    for (action, label) in [
        (1, "Space · jump"),
        (2, "Backspace · shake"),
        (3, "Encoder left"),
        (4, "Encoder right"),
    ] {
        examples.push((
            label,
            SystemModel {
                stats: Stats {
                    action,
                    action_ms: 225,
                    ..base.stats
                },
                ..base
            },
            0,
            0,
            0,
            100,
        ));
    }
    for (total, label) in [
        (0, "Yawn"),
        (137, "Stretch"),
        (274, "Scratch ear"),
        (41000, "Bamboo · L5"),
        (100000, "Emotes · L10"),
    ] {
        examples.push((
            label,
            SystemModel {
                stats: Stats {
                    idle_ms: 5500,
                    total,
                    ..base.stats
                },
                ..base
            },
            0,
            0,
            0,
            100,
        ));
    }
    examples.push((
        "Connected · wave",
        SystemModel {
            stats: Stats {
                link_ms: 500,
                ..base.stats
            },
            ..base
        },
        0,
        0,
        0,
        100,
    ));
    for (event, label) in [
        (0, "Connection lost"),
        (1, "Charging"),
        (2, "Session record"),
    ] {
        let mut current = base;
        match event {
            0 => current.stats.lost_ms = 400,
            1 => {
                current.stats.charging = true;
                current.stats.charge_ms = 400;
            }
            _ => current.stats.record_ms = 400,
        }
        examples.push((label, current, 0, 0, 0, 100));
    }
    examples.push((
        "Sleeping",
        SystemModel {
            stats: Stats {
                idle_ms: 65000,
                ..base.stats
            },
            ..base
        },
        0,
        0,
        0,
        100,
    ));
    for (page, label) in [
        (1, "Session"),
        (2, "Lifetime"),
        (3, "Level progress"),
        (4, "Hands / lifetime"),
        (5, "Combo / session"),
        (6, "Awards / earned"),
        (7, "Fingers / session"),
    ] {
        examples.push((
            label,
            SystemModel {
                stats: Stats {
                    page,
                    fingers: [25, 57, 42, 99, 36, 32, 49, 60, 78, 94],
                    ..base.stats
                },
                ..base
            },
            0,
            0,
            0,
            100,
        ));
    }
    for (award, value, label) in [
        (1, 30, "Level up"),
        (2, 2, "Unlock headset"),
        (3, 100, "Minute speed award"),
        (4, 7, "Bamboo achievement"),
    ] {
        examples.push((
            label,
            SystemModel {
                stats: Stats {
                    award,
                    award_value: value,
                    award_ms: 700,
                    ..base.stats
                },
                ..base
            },
            0,
            0,
            0,
            100,
        ));
    }
    for (page, label) in [
        (16, "PET preview / locked accessory"),
        (30, "Gesture frequency"),
        (17, "Main menu · no panda"),
        (2, "RGB menu · MORE"),
        (6, "Versions"),
        (7, "Batteries"),
        (10, "Key test"),
    ] {
        let s = SystemModel {
            title: system::menu_title(page),
            lines: core::array::from_fn(|i| system::menu_line(page, i as u8)),
            test_count: 60,
            test_row: 9,
            test_col: 5,
            ..base
        };
        examples.push((label, s, 0, 0, page, 100));
    }
    let mut html = String::from(
        "<!doctype html><meta charset='utf-8'><title>RC9.61 actual framebuffer preview</title><style>body{background:#121720;color:#e8f1fa;font:14px system-ui;margin:28px}.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(240px,1fr));gap:20px}.card{background:#1d2633;border-radius:12px;padding:12px}.pair{display:flex;gap:22px;justify-content:center}svg{width:96px;height:384px;border:6px solid #060a10;image-rendering:pixelated}h2{font-size:14px}</style><h1>RC9.61 · actual Rust framebuffer</h1><p>Top left shows the key path between halves (TRRS, BLE, or --). Bottom shows the host. HOST? means RIGHT awaits fresh status. Q is wire quality. MS is round-trip time in milliseconds. TR and BT count presses delivered by each path, ER counts errors. Default graph shows 15 × 4-second bars. Logical 32×128 view; hardware rotation is tested separately. No hardware connected.</p><div class='grid'>",
    );
    for (label, screen, event, page) in [
        ("Panda · cable connected", 0, 7, 0),
        ("Compact · RGB and power", 1, 0, 0),
        ("Link · counters and quality", 2, 0, 0),
        ("Battery estimates and USB", 0, 0, 7),
        ("Panda · wireless fallback", 0, 8, 0),
        ("Panda · split disconnected", 0, 9, 0),
    ] {
        let mut s = settings();
        s.diagnostics = sample_diagnostics(screen);
        s.stats.event = event;
        s.stats.event_ms = 450;
        s.wired_active = event != 8 && event != 9;
        s.split_connected = event != 9;
        s.right_battery = Some(76);
        if event != 0 {
            s.route_progress = 10;
        }
        let mut m = model(&h);
        m.usb = true;
        m.mode = 4;
        m.mods = 1;
        m.page = page;
        let l = Frame::draw_with_system(true, &m, &s, 450);
        m.usb = false;
        m.battery = s.right_battery;
        m.page = 0;
        let r = Frame::draw_with_system(false, &m, &s, 450);
        html.push_str(&format!(
            "<section class='card'><h2>{label}</h2><div class='pair'>{}{}</div></section>",
            svg(&l),
            svg(&r)
        ));
    }
    for (label, wired_active, split_connected) in [
        ("USB · TRRS keys + BLE control", true, true),
        ("USB · BLE keys + control", false, true),
        ("USB · TRRS keys, awaiting control", true, false),
        ("USB · halves disconnected", false, false),
    ] {
        let s = SystemModel {
            split_connected,
            wired_active,
            ..base
        };
        let mut m = model(&h);
        m.usb = true;
        m.mode = 4;
        m.battery = Some(100);
        let l = Frame::draw_with_system(true, &m, &s, 100);
        m.usb = false;
        m.battery = Some(76);
        let r = Frame::draw_with_system(false, &m, &s, 100);
        html.push_str(&format!(
            "<section class='card'><h2>{label}</h2><div class='pair'>{}{}</div></section>",
            svg(&l),
            svg(&r)
        ));
    }
    for (label, s, mods, leds, page, tick) in examples {
        let mut m = model(&h);
        m.mods = mods;
        m.leds = leds;
        m.page = page;
        m.selection = if page == 2 {
            11
        } else if page == 16 {
            4
        } else {
            0
        };
        let l = Frame::draw_with_system(true, &m, &s, tick);
        m.page = 0;
        m.battery = Some(76);
        let r = Frame::draw_with_system(false, &m, &s, tick);
        html.push_str(&format!(
            "<section class='card'><h2>{label}</h2><div class='pair'>{}{}</div></section>",
            svg(&l),
            svg(&r)
        ));
    }
    html.push_str("</div>");
    let path = std::path::Path::new(&path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, html).unwrap();
}

#[test]
fn new_statistics_pages_keep_edges_and_respond_to_their_data() {
    let h = [0; 30];
    let m = model(&h);
    let s = settings();
    let home = Frame::draw_with_system(false, &m, &s, 0);
    let mut frames = Vec::new();
    for page in 0..7 {
        let mut current = s;
        current.stats.page = page;
        let frame = Frame::draw_with_system(false, &m, &current, 0);
        assert!(!frames.contains(&frame.pixels));
        frames.push(frame.pixels);
        assert_eq!(region(&home, 0, 0, 32, 8), region(&frame, 0, 0, 32, 8));
        assert_eq!(
            region(&home, 0, 117, 32, 11),
            region(&frame, 0, 117, 32, 11)
        );
    }
    for (page, field) in [(1, 0), (4, 1), (4, 2), (5, 3), (5, 4), (6, 5)] {
        let mut before = s;
        before.stats.page = page;
        let mut after = before;
        match field {
            0 => after.stats.session_best += 1,
            1 => after.stats.left_keys += 9000,
            2 => after.stats.right_keys += 9000,
            3 => after.stats.combo += 1,
            4 => after.stats.combo_best += 1,
            _ => after.stats.achievements ^= 1,
        }
        let a = Frame::draw_with_system(false, &m, &before, 0);
        let b = Frame::draw_with_system(false, &m, &after, 0);
        assert_ne!(a.pixels, b.pixels, "page {page} field {field}");
        assert_ne!(
            frame_key(false, &m, &before, 0),
            frame_key(false, &m, &after, 0),
            "data change requires cache miss"
        );
    }
    // Wide values and empty balance remain bounded and do not touch shared edges.
    let mut maximum = s;
    maximum.stats.left_keys = u32::MAX;
    maximum.stats.right_keys = u32::MAX;
    maximum.stats.combo = u32::MAX;
    maximum.stats.combo_best = u32::MAX;
    for page in 4..7 {
        maximum.stats.page = page;
        let frame = Frame::draw_with_system(false, &m, &maximum, 0);
        assert_eq!(
            region(&home, 0, 117, 32, 11),
            region(&frame, 0, 117, 32, 11)
        );
    }
}
#[test]
fn pet_events_are_distinct_bounded_and_idle_rate_can_be_disabled() {
    let h = [0; 30];
    let m = model(&h);
    let base = settings();
    let plain = Frame::draw_with_system(true, &m, &base, 100);
    let mut frames = Vec::new();
    for event in 0..3 {
        let mut s = base;
        match event {
            0 => s.stats.lost_ms = 400,
            1 => {
                s.stats.charging = true;
                s.stats.charge_ms = 400;
            }
            _ => s.stats.record_ms = 400,
        };
        let f = Frame::draw_with_system(true, &m, &s, 100);
        assert_ne!(f.pixels, plain.pixels);
        assert!(!frames.contains(&f.pixels));
        frames.push(f.pixels);
        assert_eq!(region(&plain, 0, 0, 32, 8), region(&f, 0, 0, 32, 8));
        assert_eq!(region(&plain, 0, 59, 32, 69), region(&f, 0, 59, 32, 69));
    }
    let mut idle = base;
    idle.stats.total = 0;
    idle.stats.idle_ms = 5500;
    idle.stats.gesture_rate = 3;
    let off = Frame::draw_with_system(true, &m, &idle, 100);
    idle.stats.gesture_rate = 0;
    assert_ne!(
        off.pixels,
        Frame::draw_with_system(true, &m, &idle, 100).pixels
    );
    // The award describes text progress, not the physical switch count.
    let mut s = base;
    s.stats.award = 4;
    s.stats.award_value = 1;
    s.stats.award_ms = 700;
    let card = Frame::draw_with_system(false, &m, &s, 100);
    let mut expected = Frame::new();
    expected.center("CHARS", 84, 1);
    assert_eq!(region(&card, 0, 84, 32, 5), region(&expected, 0, 84, 32, 5));
}

#[test]
fn pet_menu_preview_preserves_title_rule_and_is_static_for_cache() {
    let h = [0; 30];
    let mut m = model(&h);
    m.page = 16;
    let mut s = settings();
    s.title = system::menu_title(16);
    s.lines = core::array::from_fn(|i| system::menu_line(16, i as u8));
    let mut reference = Frame::new();
    reference.center("PET", 10, 1);
    reference.rect(1, 17, 30, 1, true);
    for gear in 0..5 {
        m.selection = gear;
        let a = Frame::draw_with_system(true, &m, &s, 0);
        let b = Frame::draw_with_system(true, &m, &s, 2800);
        assert_eq!(region(&a, 0, 9, 32, 17), region(&reference, 0, 9, 32, 17));
        assert_eq!(a.pixels, b.pixels);
    }
}

#[test]
fn pet_menu_unlock_label_is_part_of_cache_identity() {
    let h = [0; 30];
    let mut m = model(&h);
    m.page = 16;
    m.selection = 1;
    let mut s = settings();
    s.stats.total = 189999;
    s.title = "PET";
    s.lines = core::array::from_fn(|i| system::menu_line(16, i as u8));
    let mut unlocked = s;
    unlocked.stats.total = 190000;
    assert_ne!(
        Frame::draw_with_system(true, &m, &s, 0).pixels,
        Frame::draw_with_system(true, &m, &unlocked, 0).pixels
    );
    assert_ne!(
        frame_key(true, &m, &s, 0),
        frame_key(true, &m, &unlocked, 0)
    );
}

#[test]
fn preview_913_and_event_frames() {
    let h = core::array::from_fn(|i| {
        [16, 24, 33, 55, 74, 60, 30, 18, 26, 37, 48, 66, 92, 76, 54][i / 2]
    });
    let m = model(&h);
    let mut s = settings();
    s.stats.total = 1_499_950;
    s.stats.fingers = [25, 57, 42, 99, 36, 32, 49, 60, 78, 94];
    let mut frames = Vec::new();
    for gear in 0..7 {
        s.stats.gear = gear;
        let frame = Frame::draw_with_system(true, &m, &s, 500);
        assert!(!frames.contains(&frame.pixels));
        frames.push(frame.pixels);
    }
    for page in 0..8 {
        s.stats.page = page;
        let mut right = model(&h);
        right.battery = Some(76);
        let frame = Frame::draw_with_system(false, &right, &s, 500);
        assert!(!frames.contains(&frame.pixels));
        frames.push(frame.pixels);
    }
    for event in 1..=6 {
        s.stats.event = event;
        s.stats.event_ms = 600;
        let frame = Frame::draw_with_system(true, &m, &s, 500);
        assert_ne!(frame.pixels, frames[6]);
        frames.push(frame.pixels);
    }
    let left_history =
        core::array::from_fn(|i| [9, 12, 16, 30, 37, 32, 14, 7, 10, 19, 23, 34, 46, 39, 28][i / 2]);
    for (screen, event) in [(1, 0), (2, 0), (0, 7), (0, 8), (0, 9)] {
        let mut sample = settings();
        sample.wired_active = event < 8;
        sample.split_connected = event == 8;
        sample.right_battery = Some(76);
        sample.diagnostics = sample_diagnostics(screen);
        sample.stats.autoscale = true;
        sample.stats.event = event;
        sample.stats.event_ms = 600;
        let mut m = model(&left_history);
        m.wpm = 28;
        m.mode = 4;
        m.usb = true;
        let frame = Frame::draw_with_system(true, &m, &sample, 500);
        assert!(!frames.contains(&frame.pixels));
        frames.push(frame.pixels);
    }
    for (page, usb) in [(7, true), (0, false)] {
        let mut sample = settings();
        sample.right_battery = Some(76);
        sample.diagnostics = sample_diagnostics(1);
        sample.stats.autoscale = true;
        sample.diagnostics.usb[0] = usb;
        sample.diagnostics.mode = 2;
        if !usb {
            sample.diagnostics.mv[0] = 4070;
        }
        let mut m = model(&left_history);
        m.wpm = 28;
        m.page = page;
        m.usb = usb;
        m.brightness = 0;
        let frame = Frame::draw_with_system(true, &m, &sample, 500);
        assert!(!frames.contains(&frame.pixels));
        frames.push(frame.pixels);
    }
    let mut live = settings();
    live.stats.page = 8;
    live.live_keys = (1 << 14) | (1 << 44);
    live.live_peak = 3;
    let mut right = model(&h);
    right.battery = Some(76);
    let frame = Frame::draw_with_system(false, &right, &live, 500);
    assert_eq!(frames.len(), 28);
    assert!(!frames.contains(&frame.pixels));
    frames.push(frame.pixels);
    if let Ok(path) = std::env::var("SOFLE_WEB_FRAMES") {
        use std::fmt::Write;
        let mut module = String::from(
            "// SPDX-License-Identifier: MIT\n// Generated by render95::preview_913_and_event_frames\nexport const frames=[\n",
        );
        for frame in frames {
            module.push('"');
            for b in frame {
                write!(&mut module, "{b:02x}").unwrap();
            }
            module.push_str("\",\n");
        }
        module.push_str("];\n");
        std::fs::write(path, module).unwrap();
    }
}

fn sample_diagnostics(screen: u8) -> render::Diagnostics {
    render::Diagnostics {
        screen,
        mode: 0,
        quality: 98,
        rtt_tenth_ms: 87,
        errors: 3,
        fault: 0,
        wire_presses: 1324,
        ble_presses: 27,
        mv: [4130, 3980],
        right_rgb: Some(33),
        usb: [true, false],
        shared: true,
    }
}
#[test]
fn diagnostic_screen_and_compact_are_distinct_and_keep_host_footer() {
    let h = [0; 30];
    let mut m = model(&h);
    let mut s = settings();
    let mut seen = Vec::new();
    m.battery = Some(100);
    m.wpm = 999;
    m.brightness = 100;
    s.right_battery = Some(100);
    for mode in 0..=2 {
        s.diagnostics = sample_diagnostics(mode);
        s.diagnostics.usb = [true, false];
        s.diagnostics.wire_presses = u16::MAX;
        s.diagnostics.ble_presses = u16::MAX;
        s.diagnostics.errors = u16::MAX;
        s.diagnostics.rtt_tenth_ms = u16::MAX;
        s.diagnostics.fault = 8;
        let home = Frame::draw_with_system(true, &m, &s, 1);
        assert!(!seen.contains(&home.pixels));
        seen.push(home.pixels);
        let mut expected = Frame::new();
        expected.tile("DONGLE", 1, 118, 30, 9, true);
        assert_eq!(
            region(&home, 0, 117, 32, 11),
            region(&expected, 0, 117, 32, 11)
        );
        let key = frame_key(true, &m, &s, 1);
        if mode == 1 {
            m.wpm = 100;
        } else if mode == 2 {
            s.diagnostics.wire_presses = 0;
        } else {
            continue;
        }
        assert_ne!(key, frame_key(true, &m, &s, 1));
        assert_ne!(home.pixels, Frame::draw_with_system(true, &m, &s, 1).pixels);
    }
    m.page = 7;
    let battery = Frame::draw_with_system(true, &m, &s, 100);
    let key = frame_key(true, &m, &s, 100);
    s.diagnostics.mv = [0, 0];
    assert_ne!(
        battery.pixels,
        Frame::draw_with_system(true, &m, &s, 100).pixels
    );
    assert_ne!(key, frame_key(true, &m, &s, 100));
}
#[test]
fn actual_input_path_and_wired_only_telemetry_are_independent() {
    let h = [10; 30];
    let m = model(&h);
    let mut s = settings();
    s.wired_active = true;
    for (path, label) in [(0, "TRRS"), (1, "BLE"), (2, "TRRS")] {
        s.key_route = path;
        let mut expected = Frame::new();
        expected.text(label, 1, 1, 1, true);
        for left in [false, true] {
            let f = Frame::draw_with_system(left, &m, &s, 20);
            assert_eq!(region(&f, 0, 0, 16, 7), region(&expected, 0, 0, 16, 7));
        }
    }
    s.split_connected = false;
    let waiting = Frame::draw_with_system(false, &m, &s, 10);
    s.control_ready = true;
    let wire_only = Frame::draw_with_system(false, &m, &s, 10);
    assert_ne!(waiting.pixels, wire_only.pixels);
    s.split_connected = true;
    assert_eq!(
        wire_only.pixels,
        Frame::draw_with_system(false, &m, &s, 10).pixels
    );
}
#[test]
fn link_notice_respects_timeout_off_and_wrap() {
    let mut notice = display_update::RouteNotice::default();
    assert_eq!(
        notice.update(u32::MAX - 1000, true, false, 900, false),
        (0, 0)
    );
    assert_eq!(
        notice.update(u32::MAX - 500, true, true, 900, false),
        (7, 16)
    );
    assert_eq!(notice.update(0, true, true, 900, false), (7, 8));
    assert_eq!(notice.update(400, true, true, 900, false), (0, 0));
    assert_eq!(notice.update(500, true, false, 900, true), (8, 16));
    assert_eq!(notice.update(700, true, false, 900, true), (8, 16));
    assert_eq!(notice.update(800, false, false, 900, true), (9, 16));
    assert_eq!(notice.update(900, false, true, 0, false), (0, 0));
}
#[test]
fn history_pair_reordering_wrapped_epoch_stale_and_reset() {
    use panda_history::*;
    reset();
    reset_sender();
    publish([43; 30], 45, 1);
    let a = part(0);
    publish([98; 30], 99, 1);
    let b = part(1);
    assert_eq!(a, b, "LEFT freezes both parts together");
    for _ in 0..40_000 {
        publish([1; 30], 2, 1);
    }
    assert_eq!(part(0).0, a.0 + 1, "inactive graph cannot skip half the sequence space");
    reset_sender();
    assert_eq!(part(0).0, 0);
    reset();
    receive(1, 65535, [21; 15], 23, 1);
    assert!(read(150, 1).is_none());
    receive(0, 65535, [11; 15], 21, 1);
    assert!(read(150, 1).is_none(), "metadata mismatch");
    receive(0, 65535, [11; 15], 23, 1);
    assert_eq!(read(150, 1).unwrap().0[29], 21);
    assert!(read(150, 0).is_none());
    receive(0, 1, [31; 15], 42, 1);
    receive(1, 65535, [2; 15], 23, 1);
    assert_eq!(read(150, 1).unwrap().1, 23);
    receive(1, 1, [45; 15], 42, 1);
    let (arr, mean) = read(150, 1).unwrap();
    assert_eq!((arr[0], arr[29], mean), (31, 45, 42));
    assert!(read(3101, 1).is_none());
    reset_matrix();
    receive(0, 1, [1; 15], 2, 1);
    receive(1, 1, [2; 15], 2, 1);
    assert_eq!(read(100, 1).unwrap().1, 2);
    let mut baseline = [0; 15];
    baseline[0] = 1;
    baseline[8] = 1;
    baseline[9] = 0x43;
    receive(2, 19, baseline, 0, 0);
    assert_eq!(live_matrix(100), Some((1, 1)));
    clear_matrix();
    receive(2, 19, baseline, 0, 0);
    assert_eq!(live_matrix(101), None, "cached pre-sleep state cannot wake Live");
    baseline[0] = 0;
    receive(2, 20, baseline, 0, 0);
    assert_eq!(live_matrix(101), Some((0, 1)));
    assert_eq!(metrics(), (0, 0));
    presented();
    assert_eq!(metrics(), (1, 0));
    reset();
    assert_eq!(metrics(), (0, u16::MAX));
    assert!(read(150, 1).is_none());
}
#[test]
fn shared_timers_never_raise_the_local_led_limit() {
    use display_update::*;
    let plan = power_plan(
        PowerSettings {
            mode: 0,
            timeout: 0,
            contrast: 95,
            animation: 0,
            display: true,
        },
        200000,
        0,
        true,
        0,
        100,
    );
    assert!(plan.awake);
    assert_eq!(capped_brightness(plan.brightness, 0, false), 50);
    assert_eq!(capped_brightness(plan.brightness, 1, false), 20);
    assert_eq!(capped_brightness(plan.brightness, 0, true), 100);
    assert_eq!(capped_brightness(0, 0, true), 0);
}
#[test]
fn unknown_seconds_do_not_lower_wpm_mean_and_resume_is_immediate() {
    let mut history = display_update::History::new();
    history.update(0, 40);
    history.update(24000, 80);
    assert_eq!(history.average(), 60);
    let mut smooth = display_update::SmoothWpm::new();
    smooth.snap(80, 24000);
    assert_eq!(smooth.update(80, 24000), 80);
}

#[test]
#[ignore = "explicit optimized host benchmark, no device"]
fn benchmark_left_frames() {
    use std::{hint::black_box, time::Instant};
    assert!(!cfg!(debug_assertions), "Use --release");
    for (screen, label) in [(0, "pet"), (1, "compact"), (2, "diagnostics")] {
        let mut m = model(&[0; 30]);
        let mut s = settings();
        s.diagnostics = sample_diagnostics(screen);
        s.right_battery = Some(78);
        s.wired_active = true;
        let mut times = [0; 5];
        // Alternating sides at five presses/sec, WPM changing once/sec.
        let step = |m: &mut Model<'_>, s: &mut SystemModel, i: u64| {
            s.stats.paws = if i % 4 < 2 { 1 << ((i / 4) % 2) } else { 0 };
            m.wpm = 50 + ((i / 20) % 10) as u16;
            s.diagnostics.wire_presses = (i / 8) as u16;
        };
        for time in &mut times {
            let start = Instant::now();
            for i in 0..10_000 {
                step(&mut m, &mut s, i);
                black_box(
                    Frame::draw_with_system(true, black_box(&m), black_box(&s), black_box(i * 50))
                        .hardware(),
                );
            }
            *time = start.elapsed().as_nanos() / 10_000;
        }
        times.sort_unstable();
        let mut previous = [0; 512];
        let mut key = None;
        let mut bytes = 0u64;
        let mut draws = 0;
        for i in 0..1200 {
            step(&mut m, &mut s, i);
            let next_key = frame_key(true, &m, &s, i * 50);
            if key.as_ref() == Some(&next_key) {
                continue;
            }
            key = Some(next_key);
            draws += 1;
            let next = Frame::draw_keyed(&m, &s, i * 50, &next_key).hardware();
            for (prev, page) in previous.chunks_exact(128).zip(next.chunks_exact(128)) {
                bytes += u64::from(
                    display_update::dirty_spans(prev, page, i == 0)
                        .cost()
                        .bus_bytes(),
                );
            }
            previous = next;
        }
        println!(
            "{label}: {} ns/frame incl. hardware packing, {draws}/1200 draws, {bytes} modeled bus bytes/min",
            times[2]
        );
    }
}

#[test]
fn left_grid_has_single_pixel_gutters_and_clear_modifier_insets() {
    let mut m = model(&[0; 30]);
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    for layer in 0..8 {
        m.layer = layer;
        for mods in [0, 0x55, 0xaa, 255] {
            m.mods = mods;
            let f = Frame::draw_with_system(true, &m, &s, 0);
            for y in [77, 87, 97, 107, 117, 127] {
                assert!(!region(&f, 0, y, 32, 1).contains(&true));
            }
            for (x, w) in [(1, 9), (11, 10), (22, 9)] {
                let fill = pixel(&f, x + 1, 79);
                for y in [79, 85] {
                    assert!(region(&f, x + 1, y, w - 2, 1).iter().all(|v| *v == fill));
                }
                if layer < 3 {
                    for y in [80, 84] {
                        assert!(region(&f, x + 1, y, w - 2, 1).contains(&!fill));
                    }
                }
            }
            for y in [78, 86] {
                for x in 0..32 {
                    assert_eq!(pixel(&f, x, y), !matches!(x, 0 | 10 | 21 | 31));
                }
            }
            for (x, y, w, mask) in [
                (1, 88, 15, 0x88),
                (17, 88, 14, 0x44),
                (1, 98, 15, 0x11),
                (17, 98, 14, 0x22),
            ] {
                let on = mods & mask != 0;
                for row in y..y + 9 {
                    for edge in [x, x + w - 1] {
                        assert!(pixel(&f, edge, row));
                    }
                    for gap in [x - 1, x + w] {
                        assert!(!pixel(&f, gap, row));
                    }
                }
                for row in y + 1..y + 8 {
                    for col in x + 1..x + w - 1 {
                        if row == y + 1 || row == y + 7 || col == x + 1 || col == x + w - 2 {
                            assert_eq!(pixel(&f, col, row), on);
                        }
                    }
                }
                assert!(region(&f, x + 2, y + 2, w - 4, 5).contains(&!on));
            }
        }
    }
}

#[test]
fn compact_tracks_local_wpm_usb_and_ignores_hidden_diagnostics() {
    let hist = [0; 30];
    let mut m = model(&hist);
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    s.right_battery = Some(81);
    m.usb = true;
    let key = frame_key(true, &m, &s, 0);
    let original = Frame::draw_keyed(&m, &s, 0, &key);
    let mut expected = Frame::new();
    expected.text("USB", 20, 1, 1, true);
    expected.center("WPM", 9, 1);
    expected.rect(1, 76, 30, 1, true);
    assert_eq!(
        region(&original, 17, 1, 14, 5),
        region(&expected, 17, 1, 14, 5)
    );
    assert_eq!(
        region(&original, 0, 9, 32, 5),
        region(&expected, 0, 9, 32, 5)
    );
    assert_eq!(
        region(&original, 0, 35, 32, 43),
        region(&expected, 0, 35, 32, 43)
    );
    for x in [0, 31] {
        assert!(!region(&original, x, 0, 1, 128).contains(&true));
    }
    s.diagnostics.right_rgb = Some(100);
    s.diagnostics.usb[1] = true;
    s.diagnostics.mv = [0, 0];
    s.diagnostics.mode = 2;
    s.right_battery = None;
    m.brightness = 100;
    s.live_keys = u64::MAX;
    s.live_peak = 58;
    assert_eq!(key, frame_key(true, &m, &s, 0));
    assert_eq!(
        original.pixels,
        Frame::draw_with_system(true, &m, &s, 0).pixels
    );
    m.wpm = 100;
    assert_ne!(key, frame_key(true, &m, &s, 0));
    let fast = Frame::draw_with_system(true, &m, &s, 0);
    assert_ne!(
        region(&fast, 0, 15, 32, 20),
        region(&original, 0, 15, 32, 20)
    );
    assert_eq!(
        region(&fast, 0, 35, 32, 93),
        region(&original, 0, 35, 32, 93)
    );
    let fast_key = frame_key(true, &m, &s, 0);
    m.usb = false;
    assert_ne!(fast_key, frame_key(true, &m, &s, 0));
    assert_ne!(
        region(&fast, 17, 1, 14, 5),
        region(&Frame::draw_with_system(true, &m, &s, 0), 17, 1, 14, 5)
    );
}

#[test]
fn compact_peak_buckets_round_and_stay_inside_the_plot() {
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    s.stats.autoscale = true;
    let baseline = frame_key(true, &model(&[0; 30]), &s, 0);
    for (peak, scale) in [
        (1, 50),
        (49, 50),
        (50, 50),
        (51, 60),
        (59, 60),
        (60, 60),
        (61, 70),
        (255, 260),
    ] {
        for slot in 0..30 {
            let mut hist = [0; 30];
            hist[slot] = peak;
            let m = model(&hist);
            let key = frame_key(true, &m, &s, 0);
            assert_ne!(key, baseline);
            let f = Frame::draw_keyed(&m, &s, 0, &key);
            let height = (usize::from(peak) * 39 + scale / 2) / scale;
            for x in 0..32 {
                for y in 35..76 {
                    assert_eq!(
                        pixel(&f, x, y),
                        x == 1 + slot / 2 * 2 && (75 - height..75).contains(&y)
                    );
                }
            }
        }
    }
}

#[test]
fn live_cache_tracks_hold_peak_release_and_telemetry_reset() {
    let m = model(&[0; 30]);
    let mut s = settings();
    s.stats.page = 8;
    let mut previous = None;
    for (keys, peak) in [(0, 0), (1, 1), (3, 2), (2, 2), (0, 2), (0, 3)] {
        s.live_keys = keys;
        s.live_peak = peak;
        let key = frame_key(false, &m, &s, 0);
        let f = Frame::draw_keyed(&m, &s, 0, &key);
        if let Some((old, pixels)) = previous {
            assert_ne!(old, key);
            assert_ne!(pixels, f.pixels);
        }
        previous = Some((key, f.pixels));
    }
    let live = frame_key(false, &m, &s, 0);
    for page in [0, 1, 2, 3, 4, 5, 6, 7, 9, 255] {
        s.stats.page = page;
        let other = frame_key(false, &m, &s, 0);
        assert_ne!(other, live);
        s.live_keys = 1;
        s.live_peak = 9;
        assert_eq!(other, frame_key(false, &m, &s, 0));
        s.live_keys = 0;
        s.live_peak = 3;
    }
    s.stats.page = 8;
    assert_eq!(live, frame_key(false, &m, &s, 0));
    s.split_connected = false;
    let stale = frame_key(false, &m, &s, 0);
    let waiting = Frame::draw_keyed(&m, &s, 0, &stale);
    s.live_keys = 3;
    s.live_peak = 10;
    assert_eq!(stale, frame_key(false, &m, &s, 0));
    assert_eq!(
        waiting.pixels,
        Frame::draw_with_system(false, &m, &s, 0).pixels
    );
    s.control_ready = true;
    assert_ne!(stale, frame_key(false, &m, &s, 0));
    assert_ne!(
        waiting.pixels,
        Frame::draw_with_system(false, &m, &s, 0).pixels
    );
}
#[test]
fn latency_is_sampled_and_expired_immediately_without_wire() {
    let mut meter = display_update::WireMeter::default();
    let start = u32::MAX - 100;
    for i in 0..250 {
        assert_eq!(
            meter.read(start.wrapping_add(i), true, 94, 4356 + i as u16, false),
            (94, 44)
        );
    }
    assert_eq!(meter.read(149, true, 95, 5099, false), (95, 51));
    assert_eq!(meter.read(150, false, 95, 5099, false), (255, 0));
    assert_eq!(meter.read(151, true, 90, 3599, true), (90, 36));
    assert_eq!(meter.read(650, true, 91, 4600, true), (90, 36));
    assert_eq!(meter.read(651, true, 91, 4600, true), (91, 46));
}

#[test]
fn failed_i2c_retries_back_off_and_recover_with_wrapping_clock() {
    let mut retry = display_update::PanelRetry::default();
    let mut now = u32::MAX - 200;
    for delay in [100, 200, 400, 800, 1600, 2000, 2000] {
        assert!(retry.ready(now));
        retry.finish(now, false);
        now = now.wrapping_add(delay);
        assert!(!retry.ready(now.wrapping_sub(1)));
    }
    assert!(retry.ready(now));
    retry.finish(now, true);
    assert!(retry.ready(now));
    retry.finish(now, false);
    assert!(retry.ready(now + 100));
}

#[test]
fn layer_fade_duration_handles_zero_and_timer_wrap() {
    for duration_ms in [0u16, 50, 100, 150, 200, 300] {
        let mut blend = transition::LayerBlend::new();
        let start = u32::MAX - 31;
        let previous = [[48; 3]; 36];
        blend.step(start, 1, true, None, duration_ms);
        let initial = blend.step(start, 2, true, Some(&previous), duration_ms);
        if duration_ms == 0 {
            assert_eq!(initial, 100);
            continue;
        }
        assert_eq!(initial, 0);
        let mid = start.wrapping_add(u32::from(duration_ms) / 2);
        assert_eq!(blend.step(mid, 2, true, None, duration_ms), 50);
        let end = start.wrapping_add(u32::from(duration_ms));
        assert_eq!(blend.step(end, 2, true, None, duration_ms), 100);
    }
}

#[path = "../../rmk-ui-core/rmk/src/panda_wpm.rs"]
mod panda_wpm;

#[path = "typing49.rs"]
mod typing49;

#[test]
fn paired_oled_preview() {
    let Ok(path) = std::env::var("SOFLE_LIVE_FRAMES") else {
        return;
    };
    let mut frames = Vec::new();
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    s.diagnostics.usb = [false; 2];
    s.stats.page = 8;
    s.stats.autoscale = true;
    let mut h = [
        12, 24, 30, 18, 6, 0, 18, 24, 36, 30, 12, 24, 18, 12, 30, 42, 36, 18, 24, 36, 30, 18, 6,
        12, 36, 24, 30, 18, 12, 0,
    ];
    let mut events = Vec::new();
    for (i, key) in [
        13, 44, 14, 45, 9, 47, 10, 26, 43, 16, 8, 7, 9, 13, 39, 14, 8, 44, 21, 22, 14, 13, 10, 45,
        40, 58, 43, 46, 16, 10, 44, 8, 13, 14, 9, 10, 15, 7, 38, 16, 44, 14,
    ]
    .into_iter()
    .enumerate()
    {
        let start = 300 + 190 * i as u64;
        events.push((start, start + 140 + i as u64 % 3 * 60, key));
    }
    events.extend([
        (8700, 10200, 18),
        (9100, 10500, 12),
        (9400, 9900, 45),
        (10800, 11400, 58),
    ]);
    for tick in (0u64..12000).step_by(100) {
        let mut keys = 0u64;
        let mut speed = 0;
        for &(start, end, key) in &events {
            if (start..end).contains(&tick) {
                keys |= 1u64 << key;
            }
            if start < 8700 && key != 26 && (start..start + 2000).contains(&(tick / 250 * 250)) {
                speed += 6;
            }
        }
        if tick % 2000 == 0 {
            h.rotate_left(1);
            h[29] = 0;
        }
        h[29] = h[29].max(speed);
        let mut m = model(&h);
        m.mods = u8::from(keys & (1 << 18) != 0) | (u8::from(keys & (1 << 12) != 0) << 1);
        m.wpm = speed as u16;
        s.live_keys = keys;
        s.live_peak = s.live_peak.max(keys.count_ones() as u8);
        frames.extend_from_slice(&Frame::draw_with_system(true, &m, &s, tick).pixels);
        m.battery = Some(76);
        frames.extend_from_slice(&Frame::draw_with_system(false, &m, &s, tick).pixels);
    }
    assert_eq!(frames.len(), 120 * 1024);
    std::fs::write(path, frames).unwrap();
}

#[test]
fn shared_route_prefers_valid_wire_and_expires_auto_without_changing_host() {
    use display_update::{RouteNotice, route};
    let mut notice = RouteNotice::default();
    let m = model(&[0; 30]);
    let mut s = settings();
    let mut last = None;
    for (time, ble, wire, mode, fresh, label, event) in [
        (0, true, false, 0, 1, "BLE", 0),
        (100, true, true, 0, 1, "BLE", 0),
        (200, true, true, 2, 1, "BLE", 0),
        (250, true, true, 2, 0, "TRRS", 7),
        (300, true, true, 0, 1, "BLE", 8),
        (400, true, true, 0, 0, "TRRS", 7),
        (500, true, false, 2, 2, "BLE", 8),
        (600, false, false, 2, 2, "--", 9),
        (700, false, true, 2, 1, "TRRS", 7),
        (800, true, true, 1, 2, "BLE", 8),
    ] {
        s.key_route = route(ble, wire, mode, fresh);
        s.wired_active = wire && mode != 1;
        s.split_connected = ble;
        let (action, progress) =
            notice.update(time, s.key_route == 1, s.key_route == 2, 900, false);
        assert_eq!(action, event);
        s.route_progress = progress;
        let mut expected = Frame::new();
        expected.text(label, 1, 1, 1, true);
        for left in [true, false] {
            let frame = Frame::draw_with_system(left, &m, &s, time.into());
            assert_eq!(region(&frame, 0, 0, 17, 7), region(&expected, 0, 0, 17, 7));
            if left {
                let footer = region(&frame, 0, 117, 32, 11);
                if let Some(old) = last.replace(footer.clone()) {
                    assert_eq!(old, footer);
                }
            }
        }
    }
    s.split_connected = false;
    s.key_route = 0;
    for progress in 0..=16 {
        s.route_progress = progress;
        let frame = Frame::draw_with_system(false, &m, &s, 0);
        assert_eq!(
            region(&frame, 1, 1, 9, 5).contains(&true),
            progress & 4 == 0
        );
    }
}

#[test]
fn overview_keeps_a_blank_row_and_honors_scale_marker_and_overflow() {
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    let mut h = [0; 30];
    h[29] = 50;
    let m = model(&h);
    for progress in 0..=16 {
        s.route_progress = progress;
        let f = Frame::draw_with_system(true, &m, &s, 0);
        for y in [8, 14, 35, 75, 77] {
            assert!(!region(&f, 0, y, 32, 1).contains(&true));
        }
    }
    let key = frame_key(true, &m, &s, 0);
    assert!(!pixel(&Frame::draw_keyed(&m, &s, 0, &key), 29, 36));
    s.stats.autoscale = true;
    let auto = frame_key(true, &m, &s, 0);
    assert_ne!(key, auto);
    assert!(pixel(&Frame::draw_keyed(&m, &s, 0, &auto), 29, 36));
    s.stats.best = 25;
    assert_eq!(auto, frame_key(true, &m, &s, 0));
    s.stats.marker = true;
    assert_ne!(auto, frame_key(true, &m, &s, 0));
    let marker = Frame::draw_with_system(true, &m, &s, 0);
    assert!(pixel(&marker, 2, 55));
    s.stats.best = u16::MAX;
    let clamped = Frame::draw_with_system(true, &m, &s, 0);
    assert!(pixel(&clamped, 2, 36));
    assert_ne!(marker.pixels, clamped.pixels);
    s.stats.autoscale = false;
    s.stats.marker = false;
    for peak in [179, 180, 181, 255] {
        h[29] = peak;
        let f = Frame::draw_with_system(true, &model(&h), &s, 0);
        assert_eq!(pixel(&f, 30, 36), peak > 180);
        assert!(!pixel(&f, 31, 36));
    }
}

#[test]
fn new_session_waits_for_current_page_and_matching_telemetry() {
    use display_update::right_page;
    for old_page in [0, 1, 7] {
        for live in [true, false] {
            assert_eq!(right_page(old_page, false, live, true, true), (0, true));
        }
    }
    assert_eq!(right_page(0, true, false, true, false), (0, true));
    assert_eq!(right_page(0, true, false, false, true), (0, false));
    assert_eq!(right_page(0, true, true, false, true), (8, true));
    assert_eq!(right_page(0, true, true, true, false), (8, false));
    assert_eq!(right_page(7, true, true, false, false), (7, false));
    let mut s = settings();
    let mut m = model(&[255; 30]);
    s.waiting = true;
    s.stats.page = 8;
    let key = frame_key(false, &m, &s, 0);
    let pending = Frame::draw_keyed(&m, &s, 0, &key);
    s.stats.award = 2;
    s.stats.award_ms = 80;
    s.live_keys = 3;
    s.live_peak = 7;
    m.wpm += 1;
    assert_eq!(key, frame_key(false, &m, &s, 0));
    assert_eq!(
        pending.pixels,
        Frame::draw_with_system(false, &m, &s, 0).pixels
    );
    let mut label = Frame::new();
    label.center("WAIT", 59, 2);
    assert_eq!(
        region(&pending, 0, 20, 32, 95),
        region(&label, 0, 20, 32, 95)
    );
    s.waiting = false;
    s.stats.award = 0;
    assert_ne!(key, frame_key(false, &m, &s, 0));
    assert_ne!(
        pending.pixels,
        Frame::draw_with_system(false, &m, &s, 0).pixels
    );
}

#[test]
fn idle_right_live_repaints_left_tap_without_waking_or_releasing_a_hold() {
    let m = model(&[0; 30]);
    let mut s = settings();
    s.stats.page = 8;
    let start = (1u64 << 32) - 25;
    for held in [0u64, 1 << 58] {
        s.live_held = Some(held.count_ones() as u8);
        s.live_keys = held;
        let baseline = Frame::draw_with_system(false, &m, &s, 0);
        for duration in [50u8, 80, 120] {
            let mut pulses = panda_history::Pulses::default();
            for age in [0, duration - 1, duration, duration + 1] {
                s.live_keys = held | pulses.show(start + u64::from(age), u64::from(age == 0), duration);
                let pending = display_update::pulse_visible(s.live_keys, s.live_held);
                assert_eq!(pending, age < duration);
                let f = Frame::draw_with_system(false, &m, &s, 0);
                assert_eq!(f.pixels != baseline.pixels, pending);
            }
        }
    }
}

#[test]
fn long_idle_power_stays_asleep_across_clock_wrap_until_input() {
    use display_update::{PowerSettings, power_plan};
    let cfg = PowerSettings { mode: 0, timeout: 0, contrast: 95, display: true, animation: 0 };
    let plan = |t: u64| power_plan(cfg, t as u32, system::activity_at(t), false, 0, 100);
    for start in [0, (1u64 << 32) - 1] {
        system::record_activity(start);
        for age in [0, 59999, 60000, 60001, 179999, 180000, 180001] {
            let p = plan(start + age);
            assert_eq!(p.awake, age < 180000);
            assert_eq!(p.brightness, if age < 60000 { 50 } else { 0 });
        }
        for boundary in [1u64 << 31, 1 << 32, 1 << 33] {
            for age in [boundary - 1, boundary, boundary + 1] {
                let p = plan(start + age);
                assert!(!p.awake);
                assert_eq!(p.brightness, 0);
            }
        }
        let next = start + (1 << 33);
        system::record_activity(next);
        assert!(plan(next).awake);
        assert_eq!(plan(next).brightness, 50);
    }
}

#[test]
fn live_pulses_do_not_inflate_either_counter_and_hidden_counters_are_cached() {
    let mut s = settings();
    let m = model(&[0; 30]);
    s.stats.page = 8;
    s.live_peak = 1;
    s.live_held = Some(0);
    let idle = Frame::draw_with_system(false, &m, &s, 0);
    s.live_keys = 1 | (1 << 58);
    let hit = Frame::draw_with_system(false, &m, &s, 0);
    assert_ne!(region(&hit, 0, 27, 32, 69), region(&idle, 0, 27, 32, 69));
    assert_eq!(region(&hit, 0, 98, 32, 18), region(&idle, 0, 98, 32, 18));
    for flags in 0..4 {
        s.live_flags = flags;
        s.live_peak = 1;
        s.live_held = Some(0);
        let key = frame_key(false, &m, &s, 0);
        let frame = Frame::draw_keyed(&m, &s, 0, &key);
        for (bit, y) in [(1, 101), (2, 110)] {
            assert_eq!(
                region(&frame, 0, y, 32, 5).contains(&true),
                flags & bit != 0
            );
        }
        s.live_held = Some(1);
        assert_eq!(key != frame_key(false, &m, &s, 0), flags & 1 != 0);
        s.live_held = Some(0);
        s.live_peak = 2;
        assert_eq!(key != frame_key(false, &m, &s, 0), flags & 2 != 0);
    }
}

#[test]
fn only_complete_oled_writes_enable_panel_after_sleep_and_i2c_errors() {
    use display_update::{Panel, PanelBus};
    use embassy_futures::block_on;
    #[derive(Default)]
    struct Bus {
        log: Vec<(u8, Vec<u8>)>,
        fail: usize,
    }
    impl PanelBus for Bus {
        async fn transfer(&mut self, prefix: u8, data: &[u8]) -> bool {
            self.log.push((prefix, data.to_vec()));
            self.fail != self.log.len()
        }
    }
    let pixels = [0xa5; 512];
    let mut panel = Panel::default();
    let mut bus = Bus::default();
    assert!(block_on(panel.present(&mut bus, 89, &pixels, &pixels)));
    assert_eq!(panel, Panel::On(89));
    assert_eq!(bus.log[0].1[0], 0xae);
    assert_eq!(bus.log.last().unwrap().1, [0xaf]);
    assert!(bus.log[0].1.windows(2).any(|p| p == [0x81, 89]));
    assert_eq!(
        bus.log
            .iter()
            .filter(|(p, _)| *p == 0x40)
            .flat_map(|(_, b)| b)
            .copied()
            .collect::<Vec<_>>(),
        pixels
    );
    assert!(bus.log[0].1.windows(4).any(|p| p == [0x81, 89, 0xd9, 0xe1]));
    let successful = bus.log;
    for failed in 1..=successful.len() {
        let mut bus = Bus {
            fail: failed,
            ..Default::default()
        };
        let mut panel = Panel::Off;
        assert!(!block_on(panel.present(&mut bus, 89, &pixels, &pixels)));
        assert_eq!(bus.log, successful[..failed]);
        assert_eq!(panel, Panel::Unknown);
        assert!(block_on(panel.sleep(&mut bus)));
        assert_eq!(bus.log.last().unwrap().1, [0xae]);
        assert_eq!(panel, Panel::Off);
        bus.log.clear();
        bus.fail = 0;
        assert!(block_on(panel.present(&mut bus, 89, &pixels, &pixels)));
        assert_eq!(bus.log, successful);
    }
    let mut bus = Bus::default();
    assert!(block_on(panel.present(&mut bus, 89, &pixels, &pixels)));
    assert!(bus.log.is_empty());
    bus.fail = 1;
    assert!(!block_on(panel.present(&mut bus, 90, &pixels, &pixels)));
    assert_eq!(panel, Panel::Unknown);
    assert_eq!(bus.log, [(0, vec![0x81, 90, 0xd9, 0xe1])]);
    bus.log.clear();
    assert!(!block_on(panel.sleep(&mut bus)));
    assert_eq!(panel, Panel::Unknown);
    assert_eq!(bus.log, [(0, vec![0xae])]);
}

#[test]
fn menu_and_light_rc960() {
    use display_update::LightNotice;
    assert_eq!(render::menu_window(8,7),(0,8));
    for ru in [true, false] {
        for page in 1..=34 {
            let name=render::labels::label(system::menu_title(page),ru);
            assert!(Frame::text_width(name,1)<=30, "title {name}");
        }
        for mode in 0..17 {
            let name=render::labels::effect(mode,ru);
            assert!(Frame::text_width(name,1)<=28, "toast {name}");
        }
    }
    let mut notice=LightNotice::default();
    let mut values=[8,100,0,255,128];
    let start=u32::MAX-400;
    assert_eq!(notice.update(start-1,values,true),None);
    values[0]=16;
    assert_eq!(notice.update(start,values,true),Some((0,16)));
    values[1]=80;
    assert_eq!(notice.update(0,values,true),Some((1,80)));
    assert_eq!(notice.update(1999,values,true),Some((1,80)));
    assert_eq!(notice.update(2000,values,true),None);
    assert_eq!(notice.update(2001,values,true),None);
    values[0]=7;
    assert_eq!(notice.update(3000,values,false),None);
    assert_eq!(notice.update(3001,values,true),None);
    let history=core::array::from_fn(|i| (i*23%150+12) as u8);
    let mut m=model(&history);
    m.mode=4;
    m.usb=true;
    let mut s=settings();
    s.diagnostics=sample_diagnostics(1);
    s.right_version=s.version;
    s.receiver_version=0;
    s.dirty=false;
    s.saved=false;
    s.wired_active=false;
    s.split_connected=true;
    s.key_route=1;
    let draw=|m:&Model,s:&SystemModel| Frame::draw_with_system(true,m,s,3000);
    let ok=draw(&m,&s);
    s.right_version-=1;
    let diff=draw(&m,&s);
    assert_ne!(region(&ok,6,50,20,11),region(&diff,6,50,20,11));
    assert_eq!(region(&ok,0,108,32,9),region(&diff,0,108,32,9));
    m.leds=2;
    assert_ne!(region(&ok,0,108,32,9),region(&draw(&m,&s),0,108,32,9));
    let mut frames=vec![diff.pixels];
    for ru in [true,false] {
        s.russian=ru;
        for effect in 0..17 {
            s.light_notice=Some((0,effect));
            let f=draw(&m,&s);
            assert_eq!(region(&f,6,50,20,11),region(&diff,6,50,20,11));
            if ru && effect==16 {frames.push(f.pixels);}
        }
        s.light_notice=None;
        m.page=17;
        m.selection=1;
        frames.push(draw(&m,&s).pixels);
        m.page=0;
    }
    m.page=12;
    s.russian=true;
    s.contrast=31;
    frames.push(draw(&m,&s).pixels);
    if let Some(path)=std::env::var_os("OLED_PREVIEW") {
        std::fs::write(path,frames.concat()).unwrap();
    }
}

#[test]
fn oled_low_light_range() {
    use display_update::oled_drive;
    assert_eq!(oled_drive(1),[0x81,0,0xd9,0x11]);
    assert_eq!(oled_drive(94),[0x81,94,0xd9,0xe1]);
    for i in [95,96,255] {assert_eq!(oled_drive(i),[0x81,i,0xd9,0xf1]);}
    for i in 1..=255 {
        let a=oled_drive(i-1);
        let b=oled_drive(i);
        assert!(a[1]<=b[1] && a[3]<=b[3] && b[3]&15==1 && b[3]>>4>0);
    }
}

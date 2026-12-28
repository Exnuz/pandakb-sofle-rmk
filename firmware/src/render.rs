// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
// Approved 32x128 layout, with original Panda Face and geometric layer tiles.
use super::pixel_font::glyph;
use super::types::{
    ble::BleState,
    connection::{ConnectionStatus, ConnectionType},
};
use core::fmt::Write;
#[cfg(not(feature = "no-pet"))]
#[path = "render_pet.rs"]
mod companion;
#[path = "render_stats.rs"]
mod statistics;
#[path = "render_menu.rs"]
pub(crate) mod labels;
use labels::label;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    pub event: u8,
    pub event_ms: u16,
    pub fingers: [u32; 10],
    pub graph_period: u8,
    pub autoscale: bool,
    pub marker: bool,
    pub compare: bool,
    pub left_keys: u32,
    pub right_keys: u32,
    pub gesture_rate: u8,
    pub session_best: u16,
    pub combo: u32,
    pub combo_best: u32,
    pub achievements: u16,
    pub charging: bool,
    pub charge_ms: u32,
    pub lost_ms: u32,
    pub record_ms: u32,
    pub physical: u32,
    pub session_physical: u32,
    pub total: u32,
    pub session: u32,
    pub active_secs: u32,
    pub lifetime_secs: u32,
    pub best: u16,
    pub avg: u16,
    pub paws: u8,
    pub action: u8,
    pub action_ms: u16,
    pub idle_ms: u32,
    pub award: u8,
    pub award_value: u32,
    pub award_ms: u16,
    pub link_ms: u16,
    pub page: u8,
    pub gear: u8,
}
impl Default for Stats {
    fn default() -> Self {
        Self {
            event: 0,
            event_ms: u16::MAX,
            fingers: [0; 10],
            graph_period: 0,
            autoscale: false,
            marker: false,
            compare: false,
            left_keys: Default::default(),
            right_keys: Default::default(),
            gesture_rate: Default::default(),
            session_best: Default::default(),
            combo: Default::default(),
            combo_best: Default::default(),
            achievements: Default::default(),
            charging: Default::default(),
            charge_ms: Default::default(),
            lost_ms: u32::MAX,
            record_ms: u32::MAX,
            physical: Default::default(),
            session_physical: Default::default(),
            total: Default::default(),
            session: Default::default(),
            active_secs: Default::default(),
            lifetime_secs: Default::default(),
            best: Default::default(),
            avg: Default::default(),
            paws: Default::default(),
            action: Default::default(),
            action_ms: Default::default(),
            idle_ms: Default::default(),
            award: Default::default(),
            award_value: Default::default(),
            award_ms: Default::default(),
            link_ms: Default::default(),
            page: Default::default(),
            gear: Default::default(),
        }
    }
}
pub fn level(total: u32) -> u32 {
    1 + total / 10_000
}
pub fn gear_unlocked(gear: u8, total: u32) -> bool {
    match gear {
        0 => true,
        1 => level(total) >= 20,
        2 => level(total) >= 30,
        3 => level(total) >= 50,
        4 => level(total) >= 100,
        5 => level(total) >= 125,
        6 => level(total) >= 150,
        _ => false,
    }
}

pub fn connection_badge(status: ConnectionStatus, central_reachable: bool) -> (u8, u8) {
    let active = central_reachable.then(|| status.decide_active()).flatten();
    let mode = match active.unwrap_or(status.preferred) {
        ConnectionType::Usb => 4,
        ConnectionType::Ble if status.ble.profile == 3 => 0,
        ConnectionType::Ble => status.ble.profile.min(2) + 1,
    };
    let link = if active.is_some() {
        2
    } else if central_reachable && mode != 4 && status.ble.state == BleState::Advertising {
        1
    } else {
        0
    };
    (mode, link)
}
pub struct Model<'a> {
    pub wpm: u16,
    pub layer: u8,
    pub mods: u8,
    pub leds: u8,
    pub battery: Option<u8>,
    pub usb: bool,
    pub mode: u8,
    pub link: u8,
    pub page: u8,
    pub selection: u8,
    pub brightness: u8,
    pub history: &'a [u8; 30],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemModel {
    pub russian: bool,
    pub light_notice: Option<(u8, u8)>,
    pub diagnostics: Diagnostics,
    pub live_keys: u64,
    pub live_peak: u8,
    /// HELD is the instantaneous count. Short visual pulses affect pixels only.
    pub live_held: Option<u8>,
    pub live_flags: u8,
    pub waiting: bool,
    /// 0 = settled, 1..=16 is the remaining sweep across the link name.
    pub route_progress: u8,
    /// 0 use validated link, 1 BLE, 2 TRRS for the most recent key.
    pub key_route: u8,
    pub control_ready: bool,
    pub stats: Stats,
    pub journal: [u32; 2],
    pub version: u16,
    pub right_version: u16,
    pub receiver_version: u16,
    pub right_battery: Option<u8>,
    pub power: u8,
    pub timeout: u8,
    pub menu_timeout: u8,
    pub contrast: u8,
    pub display: bool,
    pub animation: u8,
    pub eco: bool,
    pub test_count: u8,
    pub test_row: u8,
    pub test_col: u8,
    pub test_encoder: u8,
    /// BLE transport. RIGHT only declares readiness after fresh telemetry.
    pub split_connected: bool,
    /// Validated inter-half key transport, independent of the host connection.
    pub wired_active: bool,
    pub title: &'static str,
    pub lines: [&'static str; 13],
    pub current: u16,
    pub dirty: bool,
    pub saved: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    pub screen: u8,
    pub mode: u8,
    pub quality: u8,
    pub rtt_tenth_ms: u16,
    pub errors: u16,
    pub fault: u8,
    pub wire_presses: u16,
    pub ble_presses: u16,
    pub mv: [u16; 2],
    pub right_rgb: Option<u8>,
    pub usb: [bool; 2],
    pub shared: bool,
}
impl Diagnostics {
    fn screen(&self) -> u8 {
        if cfg!(feature = "no-pet") {
            self.screen.max(1)
        } else {
            self.screen
        }
    }
}
impl Default for SystemModel {
    fn default() -> Self {
        Self {
            diagnostics: Diagnostics::default(),
            live_keys: 0,
            live_peak: 0,
            live_held: None,
            live_flags: 3,
            waiting: false,
            route_progress: 0,
            key_route: 0,
            control_ready: false,
            stats: Stats::default(),
            journal: [0; 2],
            version: super::system::VERSION,
            right_version: 0,
            receiver_version: 0,
            right_battery: None,
            power: 0,
            timeout: 0,
            menu_timeout: 0,
            contrast: 95,
            display: true,
            animation: 0,
            eco: false,
            test_count: 0,
            test_row: 255,
            test_col: 255,
            test_encoder: 255,
            split_connected: true,
            wired_active: false,
            russian: false,
            light_notice: None,
            title: "",
            lines: [""; 13],
            current: 0,
            dirty: false,
            saved: false,
        }
    }
}
/// A dongle is required only when that transport is selected. Unknown is never a mismatch.
pub fn version_status(s: &SystemModel, mode: u8) -> &'static str {
    if (s.right_version != 0 && s.right_version != s.version)
        || (mode == 0 && s.receiver_version != 0 && s.receiver_version != s.version)
    {
        "DIFF"
    } else if s.right_version == 0 || (mode == 0 && s.receiver_version == 0) {
        "WAIT"
    } else {
        "OK"
    }
}
pub fn versions_differ(s: &SystemModel) -> bool {
    [s.right_version, s.receiver_version]
        .iter()
        .any(|v| *v != 0 && *v != s.version)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameKey {
    pub layer_fill: u8,
    left: bool,
    values: [u16; 12],
    system: SystemModel,
    history: [u8; 30],
    #[cfg(not(feature = "no-pet"))]
    pose: companion::Pose,
    phases: [u16; 4],
}
pub fn menu_window(count: usize, selection: u8) -> (usize, usize) {
    let selected = (selection as usize).min(count.saturating_sub(1));
    let first = selected.saturating_sub(3).min(count.saturating_sub(8));
    (first, (first + 8).min(count))
}
fn animation_tick(tick: u64, s: &SystemModel) -> u64 {
    match s.animation {
        2 => 0,
        1 => tick / 3,
        _ => tick,
    }
}
fn scroll_offset(width: i16, available: i16, tick: u64) -> i16 {
    let excess = (width - available).max(0);
    if excess == 0 {
        return 0;
    }
    let phase = (tick / 350 % (excess as u64 * 2 + 8)) as i16;
    (phase - 4)
        .max(0)
        .min(excess)
        .min((excess * 2 + 4 - phase).max(0))
}
fn choices<'a>(page: u8, s: &'a SystemModel) -> &'a [&'static str] {
    if page != 2 && s.lines[0] != "" {
        let count = s
            .lines
            .iter()
            .position(|line| line.is_empty())
            .unwrap_or(s.lines.len());
        return &s.lines[..count];
    }
    super::system::lines(page)
}
pub fn graph_scale(history: &[u8; 30], wpm: u16) -> u16 {
    let _ = (history, wpm);
    180
}
pub fn frame_key(left: bool, m: &Model, s: &SystemModel, tick: u64) -> FrameKey {
    let items = choices(m.page, s);
    let selected = items.get(m.selection as usize).copied().unwrap_or("");
    let mut significant = *s;
    significant.stats = Stats::default();
    significant.live_keys = 0;
    significant.live_peak = 0;
    significant.live_held = None;
    significant.live_flags = 0;
    if m.page == 0 {
        // Voltage and remote battery are only shown on dedicated pages.
        significant.current = 0;
        significant.saved = false;
        significant.dirty = false;
        significant.right_battery = None;
        significant.journal = [0; 2];
        significant.test_count = 0;
        significant.test_row = 255;
        significant.test_col = 255;
        significant.test_encoder = 255;
        significant.contrast = 0;
        significant.power = 0;
        significant.timeout = 0;
        significant.menu_timeout = 0;
    }
    if m.page == 16 {
        significant.stats.total = s.stats.total;
    }
    let screen = if left && m.page == 0 {
        s.diagnostics.screen()
    } else {
        0
    };
    if screen == 0 && m.page != 7 {
        significant.diagnostics = Diagnostics::default();
    } else if screen == 1 {
        significant.diagnostics = Diagnostics {
            screen,
            ..Default::default()
        };
    } else if screen == 2 {
        significant.diagnostics.usb = [false; 2];
    }
    let show_tiles = left && m.page == 0 && screen != 2;
    let telemetry = m.page == 0 && !left && (s.split_connected || s.control_ready);
    significant.waiting &= telemetry;
    let award = telemetry && !s.waiting && statistics::award_active(s);
    let speed = screen == 1 || (telemetry && !s.waiting && !award && s.stats.page == 0);
    if screen == 1 {
        significant.stats.autoscale = s.stats.autoscale;
        significant.stats.marker = s.stats.marker;
        if s.stats.marker {
            significant.stats.best = s.stats.best;
        }
    }
    if telemetry {
        if s.waiting {
            significant.stats.page = if s.stats.page == 8 { 8 } else { 0 };
        } else if award {
            significant.stats.award = s.stats.award;
            significant.stats.award_value = s.stats.award_value;
            significant.stats.total = s.stats.total;
            significant.stats.gear = s.stats.gear;
        } else {
            significant.stats.page = if s.stats.page == 8 {
                8
            } else {
                s.stats.page.min(7)
            };
            match significant.stats.page {
                0 => {
                    significant.stats.avg = s.stats.avg;
                    significant.stats.graph_period = s.stats.graph_period;
                    significant.stats.autoscale = s.stats.autoscale;
                    significant.stats.marker = s.stats.marker;
                    significant.stats.compare = s.stats.compare;
                    if s.stats.marker {
                        significant.stats.best = s.stats.best;
                    }
                }
                8 => {
                    significant.live_keys = s.live_keys;
                    significant.live_flags = s.live_flags & 3;
                    if s.live_flags & 1 != 0 {
                        significant.live_held = s.live_held;
                    }
                    if s.live_flags & 2 != 0 {
                        significant.live_peak = s.live_peak;
                    }
                }
                7 => significant.stats.fingers = s.stats.fingers,
                1 => {
                    significant.stats.session_best = s.stats.session_best;
                    significant.stats.session_physical = s.stats.session_physical;
                    significant.stats.session = s.stats.session;
                    significant.stats.active_secs = s.stats.active_secs;
                }
                2 => {
                    significant.stats.total = s.stats.total;
                    significant.stats.physical = s.stats.physical;
                    significant.stats.lifetime_secs = s.stats.lifetime_secs;
                    significant.stats.best = s.stats.best;
                }
                4 => {
                    significant.stats.left_keys = s.stats.left_keys;
                    significant.stats.right_keys = s.stats.right_keys;
                }
                5 => {
                    significant.stats.combo = s.stats.combo;
                    significant.stats.combo_best = s.stats.combo_best;
                }
                6 => significant.stats.achievements = s.stats.achievements,
                _ => significant.stats.total = s.stats.total,
            }
        }
    }
    FrameKey {
        layer_fill: 7,
        left,
        values: [
            if speed { m.wpm } else { 0 },
            if show_tiles { m.layer as u16 } else { 0 },
            if show_tiles { m.mods as u16 } else { 0 },
            if show_tiles { m.leds as u16 } else { 0 },
            m.battery.map_or(255, |v| v as u16),
            m.usb as u16,
            m.mode as u16,
            m.link as u16,
            m.page as u16,
            if m.page != 0 { m.selection as u16 } else { 0 },
            if matches!(m.page, 2 | 3 | 22 | 32..=34) { m.brightness as u16 } else { 0 },
            0,
        ],
        system: significant,
        history: if speed { *m.history } else { [0; 30] },
        #[cfg(not(feature = "no-pet"))]
        pose: if left && m.page == 0 && screen == 0 {
            companion::pose(m, s, tick)
        } else {
            companion::Pose::default()
        },
        phases: [
            if m.link == 1 {
                (tick / 500 % 2) as u16
            } else {
                0
            },
            if m.page != 0 {
                scroll_offset(Frame::text_width(label(selected, s.russian), 1), 28, tick) as u16
            } else {
                0
            },
            if award {
                if s.animation == 2 {
                    6
                } else {
                    s.stats.award_ms / 100
                }
            } else {
                0
            },
            if award {
                statistics::award_bar(s.stats.award_ms)
            } else {
                0
            },
        ],
    }
}
pub struct Frame {
    pub pixels: [u8; 512],
}
impl Frame {
    pub fn startup(rows: u8) -> Self {
        let mut frame = Self::new();
        // Spatial dithering: fixed thresholds, so a lit pixel never blinks
        // while the 64-row ramp moves from the bottom to the top.
        const BAYER: [u8; 64] = [
             0,48,12,60, 3,51,15,63,
            32,16,44,28,35,19,47,31,
             8,56, 4,52,11,59, 7,55,
            40,24,36,20,43,27,39,23,
             2,50,14,62, 1,49,13,61,
            34,18,46,30,33,17,45,29,
            10,58, 6,54, 9,57, 5,53,
            42,26,38,22,41,25,37,21,
        ];
        for depth in 0..rows.min(128) {
            let y = 127 - depth;
            let density = rows - depth;
            let offset = usize::from(y & 7) * 8;
            let base = usize::from(y / 8) * 32;
            for x in 0..32 {
                if density > BAYER[offset + (x & 7)] {
                    frame.pixels[base + x] |= 1 << (y & 7);
                }
            }
        }
        frame
    }
    pub fn new() -> Self {
        Self { pixels: [0; 512] }
    }
    pub fn px(&mut self, x: i16, y: i16, on: bool) {
        if !(0..32).contains(&x) || !(0..128).contains(&y) {
            return;
        }
        let index = (y as usize / 8) * 32 + x as usize;
        let mask = 1 << (y % 8);
        if on {
            self.pixels[index] |= mask
        } else {
            self.pixels[index] &= !mask
        }
    }
    pub fn rect(&mut self, x: i16, y: i16, w: i16, h: i16, on: bool) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.px(xx, yy, on);
            }
        }
    }
    pub fn line(&mut self, mut x: i16, mut y: i16, x2: i16, y2: i16) {
        let dx = (x2 - x).abs();
        let sx = if x < x2 { 1 } else { -1 };
        let dy = -(y2 - y).abs();
        let sy = if y < y2 { 1 } else { -1 };
        let mut e = dx + dy;
        loop {
            self.px(x, y, true);
            if x == x2 && y == y2 {
                break;
            }
            let e2 = e * 2;
            if e2 >= dy {
                e += dy;
                x += sx
            }
            if e2 <= dx {
                e += dx;
                y += sy
            }
        }
    }
    pub fn text_width(t: &str, scale: i16) -> i16 {
        (t.chars().map(|ch| (glyph(ch).0 + 1) * scale).sum::<i16>() - scale).max(0)
    }
    pub fn text(&mut self, t: &str, mut x: i16, y: i16, scale: i16, on: bool) {
        for ch in t.chars() {
            let (w, rows) = glyph(ch);
            for (j, row) in rows.iter().enumerate() {
                for i in 0..w {
                    if row & (1 << (w - 1 - i)) != 0 {
                        self.rect(x + i * scale, y + j as i16 * scale, scale, scale, on);
                    }
                }
            }
            x += (w + 1) * scale;
        }
    }
    pub fn center(&mut self, t: &str, y: i16, scale: i16) {
        let x = (32 - Self::text_width(t, scale)) / 2;
        self.text(t, x, y, scale, true);
    }
    pub fn badge(&mut self, t: &str, y: i16, on: bool) {
        self.rect(0, y, 32, 9, true);
        self.rect(1, y + 1, 30, 7, false);
        if on {
            self.rect(2, y + 2, 28, 5, true);
        }
        let x = (32 - Self::text_width(t, 1)) / 2;
        self.text(t, x, y + 2, 1, !on);
    }
    fn header(&mut self, m: &Model, s: &SystemModel) {
        // Keep both outer columns clear, even for TRRS alongside 100%.
        let route =
            match super::display_update::route(s.split_connected, s.wired_active, 0, s.key_route) {
                2 => "TRRS",
                1 => "BLE",
                _ => "--",
            };
        if route != "--" || s.animation == 2 || s.route_progress & 4 == 0 {
            self.text(route, 1, 1, 1, true);
        }
        if s.route_progress > 0 {
            self.rect(1, 7, s.route_progress.min(16) as i16, 1, true);
        }
        let mut text = heapless::String::<5>::new();
        if m.usb {
            text.push_str("USB").ok();
        } else if let Some(value) = m.battery {
            if value >= 100 {
                // Narrow leading 1 leaves a gap after TRRS.
                self.rect(18, 1, 1, 5, true);
                self.px(17, 2, true);
                text.push_str("00%").ok();
            } else {
                write!(text, "{}%", value).ok();
            }
        } else {
            text.push_str("--").ok();
        }
        self.text(&text, 31 - Self::text_width(&text, 1), 1, 1, true);
    }
    fn pair(&mut self, label: &str, value: &str, y: i16) {
        debug_assert!(Self::text_width(label, 1) + Self::text_width(value, 1) < 32);
        self.text(label, 0, y, 1, true);
        self.text(value, 32 - Self::text_width(value, 1), y, 1, true);
    }
    fn voltage(&mut self, side: &str, mv: u16, y: i16) {
        let mut text = heapless::String::<10>::new();
        if (1000..=9999).contains(&mv) {
            let cv = (mv + 5) / 10;
            write!(text, "{}.{:02}V", cv / 100, cv % 100).ok();
        } else {
            text.push_str("--").ok();
        }
        self.pair(side, &text, y);
    }
    fn compact(&mut self, m: &Model, stats: &Stats) {
        self.center("WPM", 9, 1);
        statistics::speed_digits(self, m.wpm, 15);
        let values = statistics::bars(m.history);
        let scale = if stats.autoscale {
            let maximum = values.iter().copied().max().unwrap_or(0);
            u16::from(maximum.max(50)).div_ceil(10) * 10
        } else {
            graph_scale(m.history, m.wpm)
        };
        if stats.marker && stats.best != 0 {
            let height = ((stats.best.min(scale) * 39 + scale / 2) / scale).max(1);
            for x in (2..31).step_by(4) {
                self.px(x, 75 - height as i16, true);
            }
        }
        for (i, &value) in values.iter().enumerate() {
            let x = 1 + i as i16 * 2;
            let height = ((u16::from(value).min(scale) * 39 + scale / 2) / scale) as i16;
            if height != 0 {
                self.rect(x, 75 - height, 1, height, true);
            }
            if u16::from(value) > scale {
                self.px(x + 1, 36, true);
            }
        }
        self.rect(1, 76, 30, 1, true);
    }
    fn diagnostic(&mut self, s: &SystemModel) {
        let d = s.diagnostics;
        self.badge(
            match d.mode {
                1 => "BLE",
                2 => "WIRE",
                _ => "AUTO",
            },
            11,
            true,
        );
        let mut t = heapless::String::<12>::new();
        if d.quality <= 100 {
            write!(t, "{}%", d.quality).ok();
        } else {
            t.push_str("--").ok();
        }
        self.pair("Q", &t, 24);
        t.clear();
        if d.rtt_tenth_ms != 0 {
            let v = d.rtt_tenth_ms.min(999);
            write!(t, "{}.{}", v / 10, v % 10).ok();
        } else {
            t.push_str("--").ok();
        }
        self.pair("MS", &t, 33);
        self.rect(0, 41, 32, 1, true);
        for (i, (label, value)) in [
            ("TR", d.wire_presses),
            ("BT", d.ble_presses),
            ("ER", d.errors),
        ]
        .into_iter()
        .enumerate()
        {
            t.clear();
            write!(t, "{}", value).ok();
            self.pair(label, &t, 46 + i as i16 * 9);
        }
        self.rect(0, 72, 32, 1, true);
        self.voltage("L", d.mv[0], 76);
        self.voltage("R", d.mv[1], 85);
        if d.fault != 0 {
            t.clear();
            write!(t, "ERR {}", d.fault).ok();
            self.badge(&t, 95, true);
        } else {
            self.center(if d.shared { "SHARED" } else { "LOCAL" }, 96, 1);
        }
        self.center(
            if s.wired_active && s.split_connected {
                "TR + BT"
            } else if s.wired_active {
                "TRRS"
            } else if s.split_connected {
                "BLE"
            } else {
                "NO LINK"
            },
            108,
            1,
        );
    }
    fn home_left(&mut self, m: &Model, s: &SystemModel, _key: &FrameKey) {
        match s.diagnostics.screen() {
            2 => {
                self.diagnostic(s);
                return;
            }
            1 => self.compact(m, &s.stats),
            #[cfg(not(feature = "no-pet"))]
            _ => companion::draw(self, _key.pose),
            #[cfg(feature = "no-pet")]
            _ => self.compact(m, &s.stats),
        }
        let active = match m.layer {
            0 => 1,
            1 => 0,
            2 => 2,
            _ => m.layer % 3,
        };
        let labels: [&str; 3] = if m.layer < 3 {
            ["1", "0", "2"]
        } else if m.layer < 6 {
            ["3", "4", "5"]
        } else {
            ["6", "7", "-"]
        };
        for (index, label) in labels.iter().enumerate() {
            let x = [1, 11, 22][index];
            let on = if m.layer < 3 {
                index as u8 == active
            } else {
                index as u8
                    == if m.layer < 6 {
                        m.layer - 3
                    } else {
                        m.layer - 6
                    }
            };
            let width = [9, 10, 9][index];
            self.tile(label, x, 78, width, 9, on);
            if on {
                // Invert the unfilled rows including the glyph. The outline stays fixed.
                for y in 79..86 - i16::from(_key.layer_fill) {
                    for col in x + 1..x + width - 1 {
                        self.pixels[(y as usize / 8) * 32 + col as usize] ^= 1 << (y % 8);
                    }
                }
            }
        }
        // 30 usable columns = 15 + 1 gap + 14. Compact glyphs leave
        // a clear pixel on either side of the lettering inside each frame.
        for (index, label) in ["WiN", "AlT", "CTL", "SfT"].iter().enumerate() {
            let on = match index {
                0 => m.mods & 0x88 != 0,
                1 => m.mods & 0x44 != 0,
                2 => m.mods & 0x11 != 0,
                _ => m.mods & 0x22 != 0,
            };
            self.tile(
                label,
                1 + (index % 2) as i16 * 16,
                88 + (index / 2) as i16 * 10,
                15 - (index % 2) as i16,
                9,
                on,
            );
        }
        self.tile("CAPS", 1, 108, 30, 9, m.leds & 2 != 0);
        if version_status(s, m.mode) == "DIFF" {
            self.rect(6, 50, 20, 11, false);
            self.tile("VER!", 7, 51, 18, 9, false);
        }
        if let Some((kind, value)) = s.light_notice {
            let mut text = heapless::String::<20>::new();
            let name = match kind {
                0 => labels::effect(value, s.russian),
                2 => {
                    let degrees = u16::from(value) * 180 / 128;
                    write!(text, "H {}", degrees).ok();
                    &text
                }
                _ => {
                    let percent = if kind == 1 { u16::from(value.min(100)) }
                        else { (u16::from(value) * 100 + 127) / 255 };
                    let tag = match (kind, s.russian) {
                        (1, true) => "ЯР", (1, false) => "BR",
                        (3, true) => "НС", (3, false) => "SAT",
                        (_, true) => "СК", _ => "SPD",
                    };
                    write!(text, "{}{}%", tag, percent).ok();
                    &text
                }
            };
            self.rect(0, 35, 32, 11, false);
            self.tile(name, 1, 36, 30, 9, true);
        }
    }
    pub(crate) fn tile(&mut self, text: &str, x: i16, y: i16, width: i16, height: i16, on: bool) {
        self.rect(x, y, width, height, true);
        if !on {
            self.rect(x + 1, y + 1, width - 2, height - 2, false);
        }
        self.text(
            text,
            x + (width - Self::text_width(text, 1)) / 2,
            y + (height - 5) / 2,
            1,
            !on,
        );
    }
    fn connection(&mut self, m: &Model, tick: u64) {
        let name = match m.mode {
            0 => "DONGLE",
            1 => "BT1",
            2 => "BT2",
            3 => "BT3",
            _ => "USB",
        };
        let on = m.link == 2 || (m.link == 1 && (tick / 500) % 2 == 0);
        self.tile(name, 1, 118, 30, 9, on);
    }
    fn window_text(&mut self, t: &str, y: i16, width: i16, offset: i16, on: bool) {
        let mut x = (32 - width) / 2 - offset;
        let left = (32 - width) / 2;
        for ch in t.chars() {
            let (w, rows) = glyph(ch);
            for (j, row) in rows.iter().enumerate() {
                for bit in 0..w {
                    let px = x + bit;
                    if px >= left && px < left + width && row & (1 << (w - 1 - bit)) != 0 {
                        self.px(px, y + j as i16, on);
                    }
                }
            }
            x += w + 1;
        }
    }
    fn menu_badge(&mut self, t: &str, y: i16, on: bool, tick: u64) {
        self.rect(2, y + 1, 28, 7, on);
        let width = Self::text_width(t, 1);
        if width <= 28 {
            self.text(t, (32 - width) / 2, y + 2, 1, !on);
        } else {
            self.window_text(
                t,
                y + 2,
                28,
                if on {
                    scroll_offset(width, 28, tick)
                } else {
                    0
                },
                !on,
            );
        }
    }
    fn version_row(&mut self, label: &str, version: u16, y: i16) {
        let mut text = heapless::String::<12>::new();
        if version == 0 {
            write!(text, "{} --", label).ok();
        } else {
            write!(text, "{} {}.{}", label, version >> 8, version & 255).ok();
        }
        self.center(&text, y, 1);
    }
    fn menu(&mut self, m: &Model, s: &SystemModel, tick: u64) {
        let title = if s.title.is_empty() {
            super::system::menu_title(m.page)
        } else {
            s.title
        };
        let tr = |t: &'static str| label(t, s.russian);
        if matches!(m.page, 2 | 22) {
            self.center(labels::effect(m.brightness, s.russian), 10, 1);
        } else {
            self.center(tr(title), 10, 1);
        }
        self.rect(1, 17, 30, 1, true);
        match m.page {
            16 => {
                let selected = m.selection.min(7);
                #[cfg(not(feature = "no-pet"))]
                if selected < 7 {
                    companion::preview(self, selected, tick);
                }
                self.center(tr(super::system::lines(16)[selected as usize]), 78, 1);
                if selected < 7 && !gear_unlocked(selected, s.stats.total) {
                    let mut text = heapless::String::<12>::new();
                    let needed = [0, 20, 30, 50, 100, 125, 150][selected as usize];
                    write!(text, "LVL {}", needed).ok();
                    self.center(&text, 94, 1);
                } else if s.current & (1 << selected) != 0 {
                    self.center(tr("WORN"), 94, 1);
                } else if selected < 7 {
                    self.center(tr("SELECT"), 94, 1);
                }
                self.center(tr("TURN"), 108, 1);
                return;
            }
            29 => {
                for (i, label) in ["WRITES", "ERRORS"].iter().enumerate() {
                    let y = 38 + i as i16 * 36;
                    self.center(tr(label), y, 1);
                    let mut n = heapless::String::<12>::new();
                    write!(n, "{}", s.journal[i].min(9_999_999)).ok();
                    self.center(&n, y + 12, 1);
                }
                self.center(tr("BACK"), 111, 1);
                return;
            }
            3 | 12 | 32..=34 => {
                let mut text = heapless::String::<5>::new();
                if m.page == 32 {
                    write!(text, "{}", u16::from(m.brightness) * 180 / 128).ok();
                } else if m.page != 12 {
                    let v = u16::from(m.brightness);
                    let pct = if m.page == 3 { v } else { (v * 100 + 127) / 255 };
                    write!(text, "{}%", pct).ok();
                } else {
                    write!(text, "{}", s.contrast).ok();
                    // A fixed white reference area makes changes easier to compare.
                    self.rect(2, 28, 28, 16, true);
                    self.rect(1, 68, 30, 5, true);
                    self.rect(2, 69, 28, 3, false);
                    self.rect(2, 69, 1 + i16::from(s.contrast) * 27 / 255, 3, true);
                }
                self.center(&text, 53, 2);
                self.center(tr("TURN"), 78, 1);
                self.center(tr("BACK"), 96, 1);
                return;
            }
            6 => {
                self.center(super::system::BOOT_LABEL, 31, 1);
                self.version_row("L", s.version, 44);
                self.version_row("R", s.right_version, 58);
                self.version_row("DG", s.receiver_version, 72);
                let status = version_status(s, m.mode);
                self.badge(tr(status), 89, status == "DIFF");
                self.center(tr("BACK"), 110, 1);
                return;
            }
            7 => {
                self.pair("L", "VDDH", 30);
                let mut text = heapless::String::<5>::new();
                if s.diagnostics.usb[0] {
                    text.push_str("USB").ok();
                } else if let Some(value) = m.battery {
                    write!(text, "{}%", value.min(100)).ok();
                } else {
                    text.push_str("--").ok();
                }
                self.center(&text, 40, 2);
                self.voltage("L", s.diagnostics.mv[0], 54);
                self.rect(0, 63, 32, 1, true);
                self.pair("R", "VDDH", 68);
                text.clear();
                if !s.split_connected && !s.wired_active {
                    text.push_str(tr("OFF")).ok();
                } else if s.diagnostics.usb[1] {
                    text.push_str("USB").ok();
                } else if let Some(value) = s.right_battery {
                    write!(text, "{}%", value.min(100)).ok();
                } else {
                    text.push_str("--").ok();
                }
                self.center(&text, 78, 2);
                self.voltage("R", s.diagnostics.mv[1], 92);
                self.center(
                    if s.diagnostics.shared {
                        tr("SHARED")
                    } else {
                        tr("EST.")
                    },
                    102,
                    1,
                );
                self.center(tr("BACK"), 111, 1);
                return;
            }
            10 => {
                let mut text = heapless::String::<12>::new();
                write!(text, "{}", s.test_count.min(60)).ok();
                self.center(&text, 44, 2);
                self.center("/60", 60, 1);
                text.clear();
                if s.test_row == 255 || s.test_col == 255 {
                    text.push_str("R- C-").ok();
                } else {
                    write!(text, "R{} C{}", s.test_row, s.test_col).ok();
                }
                self.center(&text, 78, 1);
                self.center(
                    match s.test_encoder {
                        0 => "L CCW",
                        1 => "L CW",
                        2 => "R CCW",
                        3 => "R CW",
                        _ => "ENC --",
                    },
                    94,
                    1,
                );
                self.center(if s.russian { "ESC 2С" } else { "ESC 2S" }, 112, 1);
                return;
            }
            _ => {}
        }
        let items = choices(m.page, s);
        let (first, last) = menu_window(items.len(), m.selection);
        for (index, t) in items[first..last].iter().enumerate() {
            self.menu_badge(
                tr(t),
                20 + index as i16 * 10,
                m.selection as usize == first + index,
                tick,
            );
            if s.current & (1 << (first + index)) != 0 {
                let y = 22 + index as i16 * 10;
                self.rect(0, y, 1, 5, true);
                self.rect(1, y + 1, 1, 3, true);
            }
        }
        let mut position = heapless::String::<8>::new();
        write!(
            position,
            "{}/{}",
            (m.selection as usize + 1).min(items.len()),
            items.len()
        )
        .ok();
        self.rect(1, 101, 30, 1, true);
        self.center(&position, 106, 1);
        if first > 0 {
            self.text("^", 1, 106, 1, true);
        }
        if last < items.len() {
            self.text("V", 28, 106, 1, true);
        }
    }
    pub fn draw(left: bool, m: &Model, tick: u64) -> Self {
        Self::draw_with_system(left, m, &SystemModel::default(), tick)
    }
    pub fn draw_with_system(left: bool, m: &Model, s: &SystemModel, tick: u64) -> Self {
        Self::draw_keyed(m, s, tick, &frame_key(left, m, s, tick))
    }
    /// Reuse the pose computed during the cache check for this exact frame.
    pub fn draw_keyed(m: &Model, s: &SystemModel, tick: u64, key: &FrameKey) -> Self {
        let left = key.left;
        let mut f = Self::new();
        f.header(m, s);
        if m.page != 0 {
            f.menu(m, s, tick);
        } else if left {
            f.home_left(m, s, key);
        } else if s.split_connected || s.control_ready {
            if s.waiting {
                if s.stats.page == 8 {
                    f.center("LIVE", 10, 1);
                    f.rect(1, 17, 30, 1, true);
                }
                f.center("WAIT", 59, 2);
            } else {
                statistics::draw(&mut f, m, s);
            }
        } else {
            // A valid key path may precede the matching control snapshot.
            // Never display an old WPM, level or award as if it were current.
            f.badge("KEYS", 18, s.wired_active);
            f.center(if s.wired_active { "ON" } else { "OFF" }, 35, 2);
            f.rect(2, 60, 28, 1, true);
            f.center("WAIT", 74, 1);
            f.center("NO SYNC", 87, 1);
        }
        if m.page == 0
            && version_status(s, m.mode) == "DIFF"
            && (left
                || ((s.split_connected || s.control_ready)
                    && (s.waiting || !statistics::award_active(s))))
        {
            if !left || s.diagnostics.screen() == 2 {
                if !left && s.stats.page == 0 {
                    f.rect(0, 110, 32, 7, false);
                    f.center("VER!", 111, 1);
                } else {
                    f.badge("VER!", 105, true);
                }
            }
        }
        if !left && !s.split_connected && !s.control_ready {
            // Wired input can remain live without a current host-status feed.
            f.badge(if s.wired_active { "HOST?" } else { "NO LEFT" }, 117, false);
        } else if m.page != 0 && s.dirty {
            f.badge(label("UNSAVED", s.russian), 117, true);
        } else if m.page != 0 && s.saved {
            f.badge(label("SAVED", s.russian), 117, true);
        } else {
            f.connection(m, tick);
        }
        f
    }
    pub fn shifted(&self, dx: i8, dy: i8) -> Self {
        let mut frame = Self::new();
        for y in 0..128 {
            for x in 0..32 {
                if self.pixels[(y / 8) * 32 + x] & (1 << (y % 8)) != 0 {
                    frame.px(
                        (x as i16 + dx as i16).rem_euclid(32),
                        (y as i16 + dy as i16).rem_euclid(128),
                        true,
                    );
                }
            }
        }
        frame
    }
    /// Rotate into SSD1306 pages, flipped 180 degrees from UI RC1 for the mounted panels.
    pub fn hardware(&self) -> [u8; 512] {
        let mut out = [0; 512];
        for y in 0..128 {
            for x in 0..32 {
                if self.pixels[(y / 8) * 32 + x] & (1 << (y % 8)) != 0 {
                    let px = 127 - y;
                    let py = x;
                    out[(py / 8) * 128 + px] |= 1 << (py % 8);
                }
            }
        }
        out
    }
}

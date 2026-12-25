// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
// Approved 32x128 layout, with original Panda Face and geometric layer tiles.
use super::types::{
    ble::BleState,
    connection::{ConnectionStatus, ConnectionType},
};
use super::{assets, pixel_font::glyph};
use core::fmt::Write;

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
    pub split_connected: bool,
    pub title: &'static str,
    pub lines: [&'static str; 12],
}
impl Default for SystemModel {
    fn default() -> Self {
        Self {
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
            title: "",
            lines: [""; 12],
        }
    }
}
pub fn versions_differ(s: &SystemModel) -> bool {
    [s.right_version, s.receiver_version]
        .iter()
        .any(|v| *v != 0 && *v != s.version)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameKey {
    left: bool,
    values: [u16; 12],
    system: SystemModel,
    history: [u8; 30],
    phases: [u16; 3],
}
pub fn menu_window(count: usize, selection: u8) -> (usize, usize) {
    let selected = (selection as usize).min(count.saturating_sub(1));
    let first = selected.saturating_sub(2).min(count.saturating_sub(6));
    (first, (first + 6).min(count))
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
    if s.lines[0] != "" {
        let count = s
            .lines
            .iter()
            .position(|line| line.is_empty())
            .unwrap_or(12);
        return &s.lines[..count];
    }
    super::system::lines(page)
}
pub fn graph_scale(history: &[u8; 30], wpm: u16) -> u16 {
    let maximum = history.iter().copied().max().unwrap_or(0) as u16;
    maximum.max(wpm.min(255)).max(1).div_ceil(60) * 60
}
pub fn frame_key(left: bool, m: &Model, s: &SystemModel, tick: u64) -> FrameKey {
    let animated = animation_tick(tick, s);
    let pet = if m.wpm <= 10 && m.mods & 0x33 == 0 {
        1
    } else {
        (animated / 200 % 2) as u16
    };
    let items = choices(m.page, s);
    let selected = items.get(m.selection as usize).copied().unwrap_or("");
    FrameKey {
        left,
        values: [
            if left {
                if m.wpm <= 10 {
                    0
                } else if m.wpm < 60 {
                    1
                } else {
                    2
                }
            } else {
                m.wpm
            },
            m.layer as u16,
            m.mods as u16,
            m.leds as u16,
            m.battery.map_or(255, |v| v as u16),
            m.usb as u16,
            m.mode as u16,
            m.link as u16,
            m.page as u16,
            m.selection as u16,
            if matches!(m.page, 3) {
                m.brightness as u16
            } else {
                0
            },
            0,
        ],
        system: *s,
        history: if !left && m.page == 0 {
            *m.history
        } else {
            [0; 30]
        },
        phases: [
            if left || m.page != 0 { pet } else { 0 },
            if m.page == 0 && m.link == 1 {
                (tick / 600 % 2) as u16
            } else {
                0
            },
            if m.page != 0 {
                scroll_offset(Frame::text_width(selected, 1), 28, tick) as u16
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
    fn battery(&mut self, m: &Model) {
        if m.usb {
            self.center("USB", 0, 1);
            return;
        }
        if let Some(value) = m.battery {
            self.rect(0, 0, 9, 6, true);
            self.rect(1, 1, 7, 4, false);
            self.rect(9, 2, 1, 2, true);
            let fill = (value as i16 * 5 / 100).max(0);
            self.rect(2, 2, fill, 2, true);
            let mut text = heapless::String::<5>::new();
            write!(text, "{}%", value).ok();
            self.text(&text, 12, 0, 1, true);
        } else {
            self.center("--%", 0, 1);
        }
    }
    fn pet(&mut self, m: &Model, tick: u64) {
        let data = if m.mods & 0x22 != 0 {
            &assets::BARK
        } else if m.mods & 0x11 != 0 {
            &assets::SNEAK
        } else if m.wpm <= 10 {
            &assets::SIT
        } else if m.wpm < 60 {
            &assets::WALK
        } else {
            &assets::RUN
        };
        let frame = if m.wpm <= 10 && m.mods & 0x33 == 0 {
            1
        } else {
            ((tick / 200) % 2) as usize
        };
        for (i, b) in data[frame * 96..frame * 96 + 96].iter().enumerate() {
            for bit in 0..8 {
                let yy = (i / 32) * 8 + bit;
                if yy < 22 && b & (1 << bit) != 0 {
                    self.px((i % 32) as i16, 7 + yy as i16, true);
                }
            }
        }
    }
    fn layer(&mut self, layer: u8) {
        let data = match layer {
            0 => &assets::BASE,
            1 => &assets::RAISE,
            2 => &assets::LOWER,
            3 => &assets::ADJUST,
            4 => {
                self.badge("LAYER4", 34, true);
                return;
            }
            5 => {
                self.badge("LAYER5", 34, true);
                return;
            }
            6 => {
                self.badge("NAV6", 34, true);
                return;
            }
            7 => {
                self.badge("MOUSE7", 34, true);
                return;
            }
            _ => {
                self.badge("L?", 34, true);
                return;
            }
        };
        for (i, b) in data.iter().enumerate() {
            for bit in 0..8 {
                let yy = (i / 18) * 8 + bit;
                if (3..20).contains(&yy) && b & (1 << bit) != 0 {
                    self.px(7 + (i % 18) as i16, 31 + (yy - 3) as i16, true);
                }
            }
        }
        let digit = [b'0' + layer];
        if let Ok(text) = core::str::from_utf8(&digit) {
            self.text(text, 1, 39, 1, true);
        }
    }
    fn connection(&mut self, m: &Model, tick: u64) {
        let name = match m.mode {
            0 => "DONGLE",
            1 => "BT1",
            2 => "BT2",
            3 => "BT3",
            _ => "USB",
        };
        let on = m.link == 2 || (m.link == 1 && (tick / 600) % 2 == 0);
        self.badge(name, 116, on);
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
        self.rect(0, y, 32, 9, true);
        self.rect(1, y + 1, 30, 7, false);
        if on {
            self.rect(2, y + 2, 28, 5, true);
        }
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
        self.pet(m, animation_tick(tick, s));
        let title = if s.title.is_empty() {
            super::system::menu_title(m.page)
        } else {
            s.title
        };
        self.center(title, 31, 1);
        match m.page {
            3 | 12 => {
                let mut text = heapless::String::<5>::new();
                if m.page == 3 {
                    write!(text, "{}%", m.brightness).ok();
                } else {
                    write!(text, "{}", s.contrast).ok();
                }
                self.center(&text, 53, 2);
                self.center("TURN", 78, 1);
                self.center("BACK", 96, 1);
                return;
            }
            6 => {
                self.version_row("L", s.version, 44);
                self.version_row("R", s.right_version, 58);
                self.version_row("DG", s.receiver_version, 72);
                let mismatch = versions_differ(s);
                self.badge(
                    if mismatch {
                        "DIFF"
                    } else if s.right_version != 0 && s.receiver_version != 0 {
                        "OK"
                    } else {
                        "WAIT"
                    },
                    89,
                    mismatch,
                );
                self.center("BACK", 110, 1);
                return;
            }
            7 => {
                self.center("LEFT", 43, 1);
                let mut text = heapless::String::<5>::new();
                if let Some(value) = m.battery {
                    write!(text, "{}%", value.min(100)).ok();
                } else {
                    text.push_str("--%").ok();
                }
                self.center(&text, 54, 2);
                self.center("RIGHT", 77, 1);
                text.clear();
                if let Some(value) = s.right_battery {
                    write!(text, "{}%", value.min(100)).ok();
                } else {
                    text.push_str("--%").ok();
                }
                self.center(&text, 88, 2);
                self.center("BACK", 111, 1);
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
                self.center("ESC 2S", 112, 1);
                return;
            }
            _ => {}
        }
        let items = choices(m.page, s);
        let (first, last) = menu_window(items.len(), m.selection);
        for (index, t) in items[first..last].iter().enumerate() {
            self.menu_badge(
                t,
                40 + index as i16 * 12,
                m.selection as usize == first + index,
                tick,
            );
        }
        let mut position = heapless::String::<8>::new();
        write!(
            position,
            "{}/{}",
            (m.selection as usize + 1).min(items.len()),
            items.len()
        )
        .ok();
        self.center(&position, 116, 1);
        if first > 0 {
            self.text("^", 1, 116, 1, true);
        }
        if last < items.len() {
            self.text("V", 28, 116, 1, true);
        }
    }
    pub fn draw(left: bool, m: &Model, tick: u64) -> Self {
        Self::draw_with_system(left, m, &SystemModel::default(), tick)
    }
    pub fn draw_with_system(left: bool, m: &Model, s: &SystemModel, tick: u64) -> Self {
        let mut f = Self::new();
        f.battery(m);
        if m.page != 0 {
            f.menu(m, s, tick);
            return f;
        }
        if left {
            f.pet(m, animation_tick(tick, s));
            f.layer(m.layer);
            for (i, label) in ["WIN", "ALT", "CTRL", "SHIFT", "CAPS"].iter().enumerate() {
                let on = match i {
                    0 => m.mods & 0x88 != 0,
                    1 => m.mods & 0x44 != 0,
                    2 => m.mods & 0x11 != 0,
                    3 => m.mods & 0x22 != 0,
                    _ => m.leds & 2 != 0,
                };
                f.badge(label, 50 + i as i16 * 11, on);
            }
        } else {
            f.center("WPM", 12, 1);
            let mut text = heapless::String::<8>::new();
            write!(text, "{:02}", m.wpm.min(999)).ok();
            f.center(&text, 22, if m.wpm >= 100 { 2 } else { 3 });
            let scale = graph_scale(m.history, m.wpm);
            text.clear();
            write!(text, "{}", scale).ok();
            f.text(&text, 1, 42, 1, true);
            f.line(1, 49, 1, 95);
            f.line(1, 95, 30, 95);
            let mut last_y = 95;
            for (i, value) in m.history.iter().enumerate() {
                let y = 95 - *value as i16 * 46 / scale as i16;
                if i > 0 {
                    f.line(i as i16, last_y, i as i16 + 1, y);
                }
                last_y = y;
            }
            f.text("0", 1, 98, 1, true);
            text.clear();
            write!(text, "P{}", m.history.iter().max().unwrap_or(&0)).ok();
            f.text(&text, 9, 98, 1, true);
            f.text("60S", 1, 105, 1, true);
            f.text("0", 28, 105, 1, true);
        }
        if versions_differ(s) {
            f.badge("VER!", 105, true);
        }
        if !left && !s.split_connected {
            f.badge("NO LEFT", 116, false);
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

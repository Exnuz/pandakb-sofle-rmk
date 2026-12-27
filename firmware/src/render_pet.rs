// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
//! Original monochrome panda, translated from the approved RC9.5 pixel mockup.
//! Integer ellipses avoid floating point and stored full-screen frame sequences.
use super::{Frame, Model, SystemModel, animation_tick, gear_unlocked, level};
use core::fmt::Write;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Pose {
    x: i16,
    y: i16,
    jump: i16,
    hide: bool,
    ears: bool,
    sleep: bool,
    blink: bool,
    caps: bool,
    surprised: bool,
    look: i16,
    paws: u8,
    gear: u8,
    z: u8,
    celebration: u8,
    gesture: u8,
    gesture_phase: u8,
    signal_value: u8,
}
pub(super) fn pose(m: &Model, s: &SystemModel, tick: u64) -> Pose {
    let t = animation_tick(tick, s) / 100;
    let still = s.animation == 2;
    let sleep = s.stats.idle_ms >= 60_000 || (!m.usb && m.battery.is_some_and(|v| v <= 15));
    let hide = m.mods & 0x11 != 0;
    let ears = m.mods & 0x22 != 0;
    let look = if s.stats.action == 2 && s.stats.action_ms < 400 && !still {
        [-1, 1, -1, 1, 0, 0][(s.stats.action_ms / 75).min(5) as usize]
    } else if s.stats.action_ms < 500 && matches!(s.stats.action, 3 | 4) {
        if s.stats.action == 3 { -1 } else { 1 }
    } else if s.stats.idle_ms >= 10_000 && !sleep {
        [0, 1, 1, 0, -1, -1][(t / 4 % 6) as usize]
    } else {
        0
    };
    let action_jump = if s.stats.action == 1 && s.stats.action_ms < 525 && !still {
        [0, 2, 4, 5, 4, 2, 0][s.stats.action_ms as usize / 75]
    } else {
        0
    };
    let celebrating = (1..=4).contains(&s.stats.award) && s.stats.award_ms < 2000;
    let celebration = if celebrating {
        if still {
            1
        } else {
            (s.stats.award_ms / 100) as u8 + 1
        }
    } else {
        0
    };
    let jump = action_jump.max(if celebrating && !still {
        [0, 2, 4, 5, 4, 2, 0][s.stats.award_ms as usize / 100 % 7]
    } else {
        0
    });
    let paws = s.stats.paws & 3;
    let mut gesture = 0;
    let mut gesture_phase = 0;
    if (7..=9).contains(&s.stats.event) && s.stats.event_ms < 1600 {
        gesture = if s.stats.event == 7 {
            20
        } else if s.stats.event == 8 {
            21
        } else {
            7
        };
        gesture_phase = if still {
            4
        } else {
            (s.stats.event_ms / 160) as u8
        };
    } else if (1..=6).contains(&s.stats.event) && s.stats.event_ms < 1600 {
        gesture = 9 + s.stats.event;
        gesture_phase = if still {
            4
        } else {
            (s.stats.event_ms / 160) as u8
        };
    } else if s.stats.lost_ms < 2000 {
        gesture = 7;
        gesture_phase = if still {
            0
        } else {
            (s.stats.lost_ms / 200) as u8
        };
    } else if s.stats.charging && s.stats.charge_ms < 2400 {
        gesture = 8;
        gesture_phase = if still {
            0
        } else {
            (s.stats.charge_ms / 200) as u8
        };
    } else if s.stats.record_ms < 2400 {
        gesture = 9;
        gesture_phase = if still {
            0
        } else {
            (s.stats.record_ms / 150) as u8
        };
    } else if m.link == 2 && s.stats.link_ms > 0 && s.stats.link_ms < 1800 {
        gesture = 6;
        gesture_phase = if still {
            0
        } else {
            (s.stats.link_ms / 180) as u8
        };
    } else if !still && !sleep && s.stats.idle_ms >= 5000 && s.stats.gesture_rate != 3 {
        let period = match s.stats.gesture_rate {
            1 => 60000,
            2 => 10000,
            _ => 20000,
        };
        let age = s.stats.idle_ms % period;
        if (5000..7000).contains(&age) {
            let count =
                3 + u32::from(level(s.stats.total) >= 5) + u32::from(level(s.stats.total) >= 10);
            gesture = 1
                + ((s.stats.total / 137 ^ (s.stats.idle_ms / period).wrapping_mul(17)) % count)
                    as u8;
            if level(s.stats.total) >= 10 {
                gesture = match (s.stats.total / 137 ^ (s.stats.idle_ms / period).wrapping_mul(17))
                    % 16
                {
                    12 => 16,
                    13 => 17,
                    14 => 18,
                    15 => 19,
                    _ => gesture,
                };
            }
            gesture_phase = ((age - 5000) / 200) as u8;
        }
    }
    Pose {
        x: 16 + look,
        y: 28 - jump
            + if hide {
                12
            } else if sleep {
                6
            } else {
                (t / if m.wpm >= 60 {
                    3
                } else if m.wpm > 10 {
                    5
                } else {
                    9
                } % 2) as i16
            },
        jump,
        hide,
        ears: ears || gesture == 10,
        sleep: sleep && gesture != 15,
        blink: (sleep && gesture != 15)
            || t % 31 == 28
            || gesture == 8 && gesture_phase % 4 == 0
            || gesture == 16
            || gesture == 15 && gesture_phase < 2,
        caps: m.leds & 2 != 0,
        surprised: s.stats.action == 2 && s.stats.action_ms < 400 || matches!(gesture, 7 | 21),
        look,
        paws,
        gear: if gear_unlocked(s.stats.gear, s.stats.total) {
            s.stats.gear
        } else {
            0
        },
        z: if sleep { (t / 5 % 2) as u8 } else { 0 },
        celebration: if gesture == 9 {
            gesture_phase + 1
        } else {
            celebration
        },
        gesture,
        gesture_phase,
        signal_value: if gesture == 11 {
            m.layer
        } else if gesture == 12 {
            m.brightness
        } else {
            0
        },
    }
}
const fn radius(w: i16, h: i16, dy: i16) -> u8 {
    let d = (h as i32 * 100 + 35).pow(2);
    let rhs = 4 * (w as i32).pow(2) * (d - (dy as i32 * 100).pow(2));
    let mut found = 0;
    let mut r = 1;
    while r <= w {
        if (2 * r as i32 - 1).pow(2) * d <= rhs {
            found = r;
        }
        r += 1;
    }
    found as u8
}
const fn radii<const N: usize>(w: i16, h: i16) -> [u8; N] {
    let mut table = [0; N];
    let mut row = 0;
    while row < N {
        table[row] = radius(w, h, row as i16 - h);
        row += 1;
    }
    table
}
const HEAD: [u8; 21] = radii(12, 10);
const HIDE: [u8; 17] = radii(12, 8);
const BODY: [u8; 15] = radii(9, 7);
const BODY_IN: [u8; 13] = radii(7, 6);
const BELLY: [u8; 9] = radii(5, 4);
const R4_4: [u8; 9] = radii(4, 4);
const R3_3: [u8; 7] = radii(3, 3);
const R4_3: [u8; 7] = radii(4, 3);
const R3_2: [u8; 5] = radii(3, 2);
const R2_2: [u8; 5] = radii(2, 2);
const R1_1: [u8; 3] = radii(1, 1);
fn oval(f: &mut Frame, x: i16, y: i16, w: i16, h: i16, on: bool) {
    // Precomputed radii occupy 111 flash bytes and avoid runtime square roots
    // or ellipse search in the animated drawing path.
    let table: &[u8] = match (w, h) {
        (12, 10) => &HEAD,
        (12, 8) => &HIDE,
        (9, 7) => &BODY,
        (7, 6) => &BODY_IN,
        (5, 4) => &BELLY,
        (4, 4) => &R4_4,
        (3, 3) => &R3_3,
        (4, 3) => &R4_3,
        (3, 2) => &R3_2,
        (2, 2) => &R2_2,
        (1, 1) => &R1_1,
        _ => &[],
    };
    if table.is_empty() {
        for dy in -h..=h {
            let r = radius(w, h, dy) as i16;
            f.rect(x - r, y + dy, 2 * r + 1, 1, on);
        }
    } else {
        for (row, &r) in table.iter().enumerate() {
            let r = r as i16;
            f.rect(x - r, y + row as i16 - h, 2 * r + 1, 1, on);
        }
    }
}
fn outline(f: &mut Frame, x: i16, y: i16, w: i16, h: i16) {
    f.rect(x, y, w, h, true);
    f.rect(x + 1, y + 1, w - 2, h - 2, false);
}
fn bitmap(f: &mut Frame, rows: &[u16], width: i16, x: i16, y: i16) {
    for (row, bits) in rows.iter().enumerate() {
        for col in 0..width {
            if bits & (1 << (width - 1 - col)) != 0 {
                f.px(x + col, y + row as i16, true);
            }
        }
    }
}
pub(super) fn draw(f: &mut Frame, p: Pose) {
    // Keep the shared header intact even when independent transient events
    // overlap (e.g. Shift, jump and a stretch in the same snapshot).
    let header: [u8; 32] = f.pixels[..32].try_into().unwrap();
    let Pose {
        x,
        mut y,
        jump,
        hide,
        ears,
        sleep,
        blink,
        caps,
        look,
        paws,
        gear,
        ..
    } = p;
    if p.gesture == 2 {
        y -= if p.gesture_phase < 5 { 2 } else { 1 };
    }
    if p.celebration != 0 {
        for a in 0..3 {
            let bx = 3 + a * 12;
            let by = 10 + (p.celebration as i16 - 1 + a * 3) % 6;
            f.rect(bx, by, 3, 1, true);
            f.rect(bx + 1, by - 1, 1, 3, true);
        }
    }
    oval(f, 16, 44 - jump, 9, 7, true);
    oval(f, 16, 44 - jump, 7, 6, false);
    oval(f, 16, 46 - jump, 5, 4, true);
    for sign in [-1, 1] {
        let ey = y - 8 - if ears { 3 } else { 0 };
        oval(f, x + sign * 9, ey, 4, 4, true);
        oval(f, x + sign * 9, ey, 3, 3, false);
    }
    oval(f, x, y, 12, if hide { 8 } else { 10 }, true);
    for sign in [-1, 1] {
        let ex = x + sign * 6;
        let ey = y + if hide { 2 } else { 0 };
        oval(f, ex, ey, 4, if hide { 3 } else { 4 }, false);
        if p.gesture == 5 {
            bitmap(
                f,
                &[0b01010, 0b11111, 0b11111, 0b01110, 0b00100],
                5,
                ex - 2,
                ey - 2,
            );
        } else if blink || p.gesture == 1 || p.surprised && sign == -1 {
            f.rect(ex - 1, ey, 3, 1, true);
        } else {
            f.rect(ex - 1 + look, ey - 1, 2, if caps { 3 } else { 2 }, true);
            f.px(ex + 1, ey + 1, true);
        }
    }
    match gear {
        1 => {
            let ey = y + if hide { 2 } else { 0 };
            for sx in [x - 6, x + 6] {
                f.rect(sx - 6, ey - 5, 12, 10, false);
                outline(f, sx - 5, ey - 4, 10, 8);
                f.rect(sx - 3, ey - 2, 2, 1, true);
                f.rect(sx - 1, ey, 2, 2, true);
            }
            f.rect(x - 2, ey - 2, 4, 1, true);
        }
        2 | 5 => {
            let ty = y - 14;
            f.rect(x - 7, ty, 15, 2, true);
            for sign in [-1, 1] {
                for k in 0..6 {
                    f.rect(x + sign * (7 + k) - 1, ty + 1 + k, 3, 2, true);
                }
                f.rect(x + sign * 13 - 1, ty + 7, 3, 8, true);
                let a = x + sign * 12 - 3;
                f.rect(a, y - 5, 7, 12, false);
                outline(f, a + 1, y - 4, 5, 10);
                f.rect(a + 3, y - 2, 1, 6, true);
            }
            if gear == 5 {
                f.line(x + 12, y + 4, x + 7, y + 8);
                f.rect(x + 4, y + 7, 5, 3, true);
                f.rect(x + 5, y + 8, 3, 1, false);
            }
        }
        6 => {
            let fx = x + 8;
            let fy = y - 13;
            f.line(fx, fy + 2, fx - 3, fy + 8);
            for (dx, dy) in [(-3, 0), (3, 0), (0, -3), (0, 3)] {
                oval(f, fx + dx, fy + dy, 2, 2, true);
            }
            oval(f, fx, fy, 2, 2, true);
            oval(f, fx, fy, 1, 1, false);
            f.line(fx - 2, fy + 5, fx + 2, fy + 4);
        }
        3 | 4 => {
            let top = (y - 19).max(9);
            f.rect(x - 7, top, 15, 10, false);
            let rows: &[u16] = if gear == 3 {
                &[
                    0b1000001000001,
                    0b1100011100011,
                    0b1110111110111,
                    0b1111111111111,
                    0b1111111111111,
                    0b1001001001001,
                    0b1111111111111,
                    0,
                    0b1111111111111,
                ]
            } else {
                &[
                    0b0111111111110,
                    0b0110000000010,
                    0b0110000000010,
                    0b0110000000010,
                    0b0110000000010,
                    0b0111111111110,
                    0b0100000000010,
                    0b1111111111111,
                    0b1111111111111,
                ]
            };
            bitmap(f, rows, 13, x - 6, top);
        }
        _ => {}
    }
    let nose = y + if hide { 4 } else { 2 };
    f.rect(x - 1, nose, 3, 1, false);
    f.px(x, nose + 1, false);
    if p.gesture == 1 {
        oval(f, x, nose + 4, 2, 2, false);
    } else if caps || p.surprised {
        oval(f, x, nose + 3, 1, 1, false);
    } else {
        f.rect(x - 2, nose + 2, 2, 1, false);
        f.rect(x + 1, nose + 2, 2, 1, false);
    }
    if p.gesture == 4 {
        f.rect(4, 36, 2, 17, true);
        for row in [38, 43, 48] {
            f.rect(3, row, 4, 1, false);
        }
        f.line(4, 40, 1, 37);
        f.line(5, 44, 9, 40);
        f.line(4, 48, 1, 45);
        f.rect(1, 36, 3, 2, true);
        f.rect(7, 39, 3, 2, true);
        f.rect(1, 44, 3, 2, true);
    }
    f.rect(2, 54, 28, 2, true);
    for i in 0..2 {
        let down = paws & (1 << i) != 0;
        let (px, py) = if down {
            (9 + i * 14, 51)
        } else if matches!(p.gesture, 6 | 9 | 13 | 14 | 20) && i == 1 {
            (27, 39 + [-2, 0, 2, 0][p.gesture_phase as usize % 4])
        } else if matches!(p.gesture, 15 | 18) {
            (4 + i * 24, 25 + (p.gesture_phase as i16 % 3))
        } else if p.gesture == 19 && i == 0 {
            (4, y - 8 + (p.gesture_phase as i16 % 2) * 2)
        } else if p.gesture == 3 && i == 1 {
            (26, y - 7 + (p.gesture_phase as i16 % 2) * 2)
        } else if p.gesture == 2 {
            (5 + i * 22, 34 + (p.gesture_phase as i16 % 2))
        } else if p.gesture == 4 && i == 0 {
            (6, 42)
        } else {
            (9 + i * 14, 46 - jump)
        };
        for b in 0..4 {
            f.rect(3 + i * 14 + 3 * b, if down { 53 } else { 52 }, 2, 2, true);
        }
        oval(f, px, py, 4, 3, false);
        oval(f, px, py, 3, 2, true);
        if down {
            f.rect(px - 6, 48, 1, 2, true);
            f.rect(px + 6, 48, 1, 2, true);
        }
    }
    match p.gesture {
        20 => {
            // Moving plug.
            let x = (p.gesture_phase % 4) as i16;
            f.rect(0, 14, x + 2, 1, true);
            f.rect(x + 2, 12, 4, 5, true);
            f.rect(x + 6, 13, 2, 1, true);
            f.rect(x + 6, 15, 2, 1, true);
        }
        21 => {
            for i in 0..=p.gesture_phase % 3 {
                let h = 2 + i as i16 * 2;
                f.rect(1 + i as i16 * 3, 17 - h, 2, h, true);
            }
        }
        10 => {
            for dx in [0, 4, 8] {
                f.line(12 + dx, 12, 12 + dx, 16);
                f.px(12 + dx, 18, true);
            }
        }
        11 => {
            let mut text = heapless::String::<8>::new();
            write!(text, "L{}", p.signal_value.min(7)).ok();
            f.text(&text, 1, 10, 1, true);
        }
        12 => {
            oval(f, 28, 15, 2, 2, true);
            for (dx, dy) in [(0, -4), (0, 4), (-4, 0), (4, 0)] {
                f.px(28 + dx, 15 + dy, true);
            }
            let mut text = heapless::String::<8>::new();
            write!(text, "{}", p.signal_value.min(100)).ok();
            f.text(&text, 1, 10, 1, true);
        }
        13 | 14 => {
            f.rect(1, 13, 2, 5, true);
            f.line(3, 13, 6, 10);
            f.line(6, 10, 6, 20);
            f.line(3, 17, 6, 20);
            f.rect(8, 14, 5, 1, true);
            if p.gesture == 13 {
                f.rect(10, 12, 1, 5, true);
            }
        }
        15 => {
            for x in [2, 29] {
                f.line(x, 10, x, 15);
                f.px(x, 18, true);
            }
        }
        16 => {
            bitmap(
                f,
                &[0b101, 0b010, 0b101],
                3,
                27,
                17 + (p.gesture_phase % 2) as i16,
            );
        }
        17 => {
            bitmap(
                f,
                &[0b01010, 0b11111, 0b11111, 0b01110, 0b00100],
                5,
                1,
                12 + (p.gesture_phase % 2) as i16,
            );
        }
        _ => {}
    }
    if p.gesture == 7 {
        f.text("?", 27, 12 + (p.gesture_phase % 2) as i16, 1, true);
    }
    if p.gesture == 8 && p.gesture_phase % 2 == 0 {
        bitmap(f, &[0b00110, 0b01100, 0b11111, 0b00110, 0b01100], 5, 26, 12);
    }
    if caps {
        f.line(x - 9, y - 4, x - 3, y - 2);
        f.line(x + 3, y - 2, x + 9, y - 4);
    }
    if sleep {
        f.text("Z", 27, 12 + p.z as i16, 1, true);
    }
    f.pixels[..32].copy_from_slice(&header);
}

/// Menu preview uses the same original drawing and never changes equipped gear.
pub(super) fn preview(f: &mut Frame, gear: u8, _tick: u64) {
    let p = Pose {
        x: 16,
        y: 28,
        jump: 0,
        gear: gear.min(6),
        ..Pose::default()
    };
    let mut image = Frame::new();
    draw(&mut image, p);
    // Keep menu title/rule above and choice/status below the shared drawing.
    for y in 8..56usize {
        for x in 0..32usize {
            f.px(
                x as i16,
                (y + 18) as i16,
                image.pixels[y / 8 * 32 + x] & (1 << (y % 8)) != 0,
            );
        }
    }
}

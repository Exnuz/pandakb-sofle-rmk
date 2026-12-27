// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
//! RC9.5 right-hand statistics and event cards, from the approved pixel layout.
use super::{Frame, Model, SystemModel, level};
use core::fmt::Write;

fn fit(f: &mut Frame, text: &str, y: i16, largest: i16) {
    let scale = largest.min(32 / Frame::text_width(text, 1).max(1)).max(1);
    f.center(text, y, scale);
}
// Fill the 30 inner columns without clipping the outside strokes.
// Two digits use 14 columns each, three digits use 8 each.
fn speed_digits(f: &mut Frame, wpm: u16) {
    let v = wpm.min(999);
    let digits = [v / 100, v / 10 % 10, v % 10];
    let (start, pitch, edges) = if v < 100 {
        (1, 16, [0, 5, 9, 14])
    } else {
        (0, 11, [0, 3, 5, 8])
    };
    for (i, digit) in digits[start..].iter().enumerate() {
        let (_, rows) = super::glyph((b'0' + *digit as u8) as char);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    f.rect(
                        1 + i as i16 * pitch + edges[col],
                        15 + row as i16 * 4,
                        edges[col + 1] - edges[col],
                        4,
                        true,
                    );
                }
            }
        }
    }
}
fn count(value: u32) -> heapless::String<16> {
    let mut text = heapless::String::new();
    if value <= 9_999_999 {
        write!(text, "{}", value).ok();
    } else {
        write!(text, "{}M", value / 1_000_000).ok();
    }
    text
}
fn duration(seconds: u32) -> heapless::String<16> {
    let mut text = heapless::String::new();
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    if hours >= 1000 {
        write!(text, "{}H", hours).ok();
    } else if hours > 0 {
        write!(text, "{}H {}M", hours, minutes).ok();
    } else {
        write!(text, "{}M", minutes).ok();
    }
    text
}
pub(super) fn bars(history: &[u8; 30]) -> [u8; 15] {
    core::array::from_fn(|i| history[i * 2].max(history[i * 2 + 1]))
}
pub(super) fn award_active(s: &SystemModel) -> bool {
    (1..=4).contains(&s.stats.award) && s.stats.award_ms < 3500
}
pub(super) fn award_bar(ms: u16) -> u16 {
    if ms >= 3500 {
        0
    } else {
        (30 * (3500 - ms as u32)).div_ceil(3500) as u16
    }
}
fn stamp(f: &mut Frame, rows: &[u16], width: i16, y: i16) {
    let x = (32 - width * 2) / 2;
    for (i, row) in rows.iter().enumerate() {
        for j in 0..width {
            if row & (1 << (width - 1 - j)) != 0 {
                f.rect(x + j * 2, y + i as i16 * 2, 2, 2, true);
            }
        }
    }
}
fn unlocked_gear(s: &SystemModel) -> u8 {
    match s.stats.award_value {
        1 | 20 => 1,
        2 | 30 => 2,
        3 | 50 => 3,
        4 | 100 => 4,
        5 | 125 => 5,
        6 | 150 => 6,
        _ => s.stats.gear,
    }
}
fn gear_stamp(f: &mut Frame, gear: u8, y: i16) {
    match gear {
        1 => stamp(
            f,
            &[
                0b01110001110,
                0b11011011011,
                0b10001110001,
                0b10001010001,
                0b10001010001,
                0b01010001010,
                0b00100000100,
            ],
            11,
            y + 3,
        ),
        3 => stamp(
            f,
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
            ],
            13,
            y,
        ),
        4 => stamp(
            f,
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
            ],
            13,
            y,
        ),
        _ => stamp(
            f,
            &[
                0b00011111000,
                0b00100000100,
                0b01000000010,
                0b10000000001,
                0b10100000101,
                0b11100000111,
                0b11100000111,
                0b11100000111,
                0b01100000110,
            ],
            11,
            y,
        ),
    }
}
fn award(f: &mut Frame, s: &SystemModel) {
    let age = if s.animation == 2 {
        6
    } else {
        s.stats.award_ms / 100
    };
    let y = 31
        + if age < 6 {
            [4, 2, 0, -1, 0, 0][age as usize]
        } else {
            0
        };
    f.badge(
        match s.stats.award {
            1 => "LVL UP",
            2 => "UNLOCK",
            _ => "AWARD",
        },
        12,
        true,
    );
    match s.stats.award {
        1 => stamp(
            f,
            &[
                0b00000100000,
                0b00001110000,
                0b00011111000,
                0b11111111111,
                0b01111111110,
                0b00111111100,
                0b00111111100,
                0b01111011110,
                0b01110001110,
                0b01000000010,
            ],
            11,
            y,
        ),
        2 => gear_stamp(f, unlocked_gear(s), y),
        3 => stamp(
            f,
            &[
                0b00111111100,
                0b11111111111,
                0b10111111101,
                0b10111111101,
                0b01111111110,
                0b00011111000,
                0b00001110000,
                0b00000100000,
                0b00001110000,
                0b00111111100,
            ],
            11,
            y,
        ),
        _ => stamp(
            f,
            &[
                0b00111111100,
                0b00100000100,
                0b00111111100,
                0b00111111000,
                0b00111110000,
                0b00100000000,
                0b00100000000,
                0b00100000000,
                0b01110000000,
                0b11111000000,
            ],
            11,
            y,
        ),
    }
    for i in 0..4 {
        let x = if i % 2 != 0 { 28 } else { 1 };
        let y = 28 + ((age + 7 * i) % 29) as i16;
        f.rect(x, y, 3, 1, true);
        f.rect(x + 1, y - 1, 1, 3, true);
    }
    match s.stats.award {
        1 => {
            fit(
                f,
                &count(if s.stats.award_value == 0 {
                    level(s.stats.total)
                } else {
                    s.stats.award_value
                }),
                62,
                4,
            );
            f.center("LEVEL", 91, 1);
        }
        2 => {
            let gear = unlocked_gear(s);
            f.center("NEW", 60, 1);
            f.center(
                match gear {
                    1 => "GLASSES",
                    2 => "HEADSET",
                    3 => "CROWN",
                    4 => "TOP HAT",
                    5 => "MIC",
                    6 => "FLOWER",
                    _ => "GEAR",
                },
                72,
                1,
            );
            let mut text = heapless::String::<12>::new();
            write!(
                text,
                "LVL {}",
                match gear {
                    1 => 20,
                    2 => 30,
                    3 => 50,
                    4 => 100,
                    _ => 0,
                }
            )
            .ok();
            f.badge(&text, 88, false);
        }
        3 => {
            fit(f, &count(s.stats.award_value), 62, 2);
            f.center("WPM", 82, 1);
            f.center("1 MIN", 94, 1);
        }
        _ => {
            let (value, label, detail) = match s.stats.award_value {
                1 => ("1K", "CHARS", "TOTAL"),
                2 => ("1M", "CHARS", "TOTAL"),
                3 => ("60", "WPM", "1 MIN"),
                4 => ("100", "WPM", "1 MIN"),
                5 => ("1", "HOUR", "ACTIVE"),
                6 => ("100", "LEVEL", "REACHED"),
                7 => ("BAMBOO", "PET", "LVL 5"),
                8 => ("EMOTES", "PET", "LVL 10"),
                _ => ("NEW", "AWARD", "RECORD"),
            };
            fit(f, value, 62, 2);
            f.center(label, 84, 1);
            f.center(detail, 96, 1);
        }
    }
    f.rect(1, 109, award_bar(s.stats.award_ms) as i16, 1, true);
}
pub(super) fn draw(f: &mut Frame, m: &Model, s: &SystemModel) {
    if award_active(s) {
        award(f, s);
        return;
    }
    match s.stats.page.min(7) {
        7 => {
            f.badge("FINGERS", 12, true);
            f.center("L / R", 25, 1);
            let max = s.stats.fingers.iter().copied().max().unwrap_or(1).max(1);
            for (i, label) in ["P", "R", "M", "I", "T"].iter().enumerate() {
                let y = 36 + i as i16 * 14;
                f.center(label, y, 1);
                let len = |n: u32| ((n as u64 * 12).div_ceil(max as u64)) as i16;
                let l = len(s.stats.fingers[i]);
                let r = len(s.stats.fingers[5 + i]);
                f.rect(12 - l, y, l, 5, true);
                f.rect(20, y, r, 5, true);
            }
            f.center("SESSION", 106, 1);
        }
        1 | 2 => {
            let all = s.stats.page == 2;
            f.badge(if all { "TOTAL" } else { "SESSION" }, 12, true);
            f.center("CHARS", 24, 1);
            fit(
                f,
                &count(if all { s.stats.total } else { s.stats.session }),
                31,
                1,
            );
            f.center("KEYS", 39, 1);
            fit(
                f,
                &count(if all {
                    s.stats.physical
                } else {
                    s.stats.session_physical
                }),
                46,
                1,
            );
            f.rect(2, 53, 28, 1, true);
            f.center("ACTIVE", 60, 1);
            fit(
                f,
                &duration(if all {
                    s.stats.lifetime_secs
                } else {
                    s.stats.active_secs
                }),
                70,
                1,
            );
            f.rect(2, 82, 28, 1, true);
            f.center(
                if all { "BEST 1M" } else { "AVG WPM" },
                if all { 89 } else { 86 },
                1,
            );
            let number = if all {
                s.stats.best as u32
            } else if s.stats.active_secs == 0 {
                0
            } else {
                (s.stats.session as u64 * 12 / s.stats.active_secs as u64).min(u32::MAX as u64)
                    as u32
            };
            fit(
                f,
                &count(number),
                if all { 100 } else { 94 },
                if all { 2 } else { 1 },
            );
            if !all {
                f.center("BEST 1M", 103, 1);
                fit(f, &count(s.stats.session_best as u32), 110, 1);
            }
        }
        4 => {
            f.badge("HANDS", 12, true);
            f.center("LEFT", 26, 1);
            fit(f, &count(s.stats.left_keys), 35, 2);
            f.center("RIGHT", 53, 1);
            fit(f, &count(s.stats.right_keys), 62, 2);
            let sum = s.stats.left_keys as u64 + s.stats.right_keys as u64;
            let left = if sum == 0 {
                0
            } else {
                (s.stats.left_keys as u64 * 100 / sum) as u32
            };
            f.rect(1, 82, 30, 7, true);
            f.rect(2, 83, 28, 5, false);
            if sum != 0 {
                f.rect(2, 83, (left * 28 / 100) as i16, 5, true);
            }
            f.center("L / R", 94, 1);
            let mut text = heapless::String::<16>::new();
            if sum == 0 {
                text.push_str("-- / --").ok();
            } else {
                write!(text, "{} / {}", left, 100 - left).ok();
            }
            fit(f, &text, 105, 1);
        }
        5 => {
            f.badge("COMBO", 12, true);
            f.center("CHARS", 26, 1);
            fit(f, &count(s.stats.combo), 38, 3);
            f.rect(2, 66, 28, 1, true);
            f.center("BEST", 77, 1);
            fit(f, &count(s.stats.combo_best), 88, 2);
            f.center("SESSION", 108, 1);
        }
        6 => {
            f.badge("AWARDS", 12, true);
            for (i, label) in [
                "1K CHR", "1M CHR", "60 WPM", "100WPM", "1 HOUR", "LV 100", "BAMBOO", "EMOTES",
            ]
            .iter()
            .enumerate()
            {
                let y = 26 + i as i16 * 10;
                let on = s.stats.achievements & (1 << i) != 0;
                f.rect(0, y + 1, 4, 4, true);
                if !on {
                    f.rect(1, y + 2, 2, 2, false);
                }
                f.text(label, 6, y, 1, true);
            }
            let mut text = heapless::String::<16>::new();
            write!(text, "{} / 8", (s.stats.achievements & 255).count_ones()).ok();
            f.center(&text, 109, 1);
        }
        3 => {
            f.badge("LEVEL", 12, true);
            fit(f, &count(level(s.stats.total)), 28, 4);
            f.rect(0, 56, 32, 8, true);
            f.rect(1, 57, 30, 6, false);
            let progress = s.stats.total % 10000;
            let fill = (progress * 28 / 10000) as i16;
            if fill != 0 {
                f.rect(2, 58, fill, 4, true);
            }
            let mut text = heapless::String::<16>::new();
            write!(text, "{}/10K", progress).ok();
            fit(f, &text, 69, 1);
            f.center("TO NEXT", 84, 1);
            if progress == 0 {
                f.center("10K", 95, 2);
            } else {
                fit(f, &count(10000 - progress), 95, 2);
            }
        }
        _ => {
            f.center("WPM", 9, 1);
            speed_digits(f, m.wpm);
            let mut text = heapless::String::<16>::new();
            f.text(
                match s.stats.graph_period {
                    1 => "30S",
                    2 => "120S",
                    _ => "60S",
                },
                1,
                36,
                1,
                true,
            );
            f.text("NOW", 31 - Frame::text_width("NOW", 1), 36, 1, true);
            if s.stats.graph_period != 2 {
                f.rect(13, 38, 5, 1, true);
                f.rect(17, 37, 1, 3, true);
            }
            let values = bars(m.history);
            let maximum = values.iter().copied().max().unwrap_or(0);
            let scale = if s.stats.autoscale {
                (maximum as u16).max(30).div_ceil(30) * 30
            } else {
                180
            };
            if s.stats.marker && s.stats.best != 0 {
                let y = 98 - (s.stats.best.min(scale) * 54 / scale) as i16;
                for x in (2..31).step_by(4) {
                    f.rect(x, y, 1, 1, true);
                }
            }
            for (i, value) in values.iter().enumerate() {
                let height = ((*value as u16).min(scale) * 54 + scale / 2) / scale;
                if height > 0 {
                    f.rect(1 + i as i16 * 2, 98 - height as i16, 1, height as i16, true);
                }
                if *value as u16 > scale {
                    f.rect(1 + i as i16 * 2, 42, 2, 1, true);
                }
            }
            f.rect(1, 99, 30, 1, true);
            text.clear();
            write!(
                text,
                "AVG{}{}{}",
                if s.stats.avg > 999 { "" } else { " " },
                s.stats.avg.min(999),
                if s.stats.avg > 999 { "+" } else { "" }
            )
            .ok();
            fit(f, &text, 103, 1);
            text.clear();
            if s.stats.compare {
                write!(text, "{:+}", m.wpm as i32 - s.stats.avg as i32).ok();
            } else {
                write!(
                    text,
                    "MAX{}{}{}",
                    if maximum == 255 { "" } else { " " },
                    maximum,
                    if maximum == 255 { "+" } else { "" }
                )
                .ok();
            }
            fit(f, &text, 111, 1);
        }
    }
}

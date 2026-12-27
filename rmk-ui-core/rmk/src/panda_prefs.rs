//! RC9.13 settings. Migrates the legacy progress journal on first full save.
use crate::{panda_input as input, panda_stats as stats, panda_system as sys};
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
const DEFAULT: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 255, 0, 1, 2, 3, 4, 5, 6, 7];
static EXTRA: [AtomicU8; 16] = [const { AtomicU8::new(0) }; 16];
static READY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub fn extra() -> [u8; 16] {
    if READY.load(Relaxed) {
        EXTRA.each_ref().map(|v| v.load(Relaxed))
    } else {
        DEFAULT
    }
}
pub fn typing() -> (u8, bool) {
    let v = crate::panda_link::display_options();
    ([2,1,3,5][((v >> 9) & 3) as usize], v & 2048 != 0)
}
fn valid(data: &[u8; 16]) -> bool {
    let mut seen = 0u8;
    for &page in &data[8..] {
        if page > 7 || seen & (1 << page) != 0 {
            return false;
        }
        seen |= 1 << page;
    }
    data[7] & 1 == 1
        && data[..7]
            .iter()
            .zip([2, 3, 2, 1, 1, 1, 3])
            .all(|(&x, max)| x <= max)
}
fn install(data: [u8; 16]) {
    crate::panda_stats::set_duration(data[1]);
    for (dest, v) in EXTRA.iter().zip(data) {
        dest.store(v, Relaxed);
    }
    READY.store(true, Relaxed);
}
pub(crate) fn page_mask(data: [u8; 16]) -> u8 {
    if valid(&data) { data[7] } else { DEFAULT[7] }
}
pub fn restore_extra(data: [u8; 16]) {
    install(if valid(&data) { data } else { DEFAULT });
}
pub fn next_page(page: u8, next: bool) -> u8 {
    let data = extra();
    let order = &data[8..];
    let mut i = order.iter().position(|&x| x == page).unwrap_or(0);
    for _ in 0..8 {
        i = (i + if next { 1 } else { 7 }) % 8;
        if data[7] & (1 << order[i]) != 0 {
            return order[i];
        }
    }
    0
}
pub fn right_flags() -> u16 {
    let x = extra();
    x[0] as u16
        | ((x[1] as u16) << 2)
        | ((x[2] as u16) << 4)
        | ((x[3] as u16) << 6)
        | ((x[4] as u16) << 7)
        | ((x[5] as u16) << 8)
}
pub fn receive_right(bits: u16) {
    let mut x = extra();
    x[..6].copy_from_slice(&[
        (bits & 3) as u8,
        ((bits >> 2) & 3) as u8,
        ((bits >> 4) & 3) as u8,
        ((bits >> 6) & 1) as u8,
        ((bits >> 7) & 1) as u8,
        ((bits >> 8) & 1) as u8,
    ]);
    if valid(&x) {
        install(x);
        crate::panda_lighting::wake();
    }
}
pub fn export() -> [u8; 28] {
    let mut v = [0; 28];
    v[..12].copy_from_slice(&[
        sys::POWER.load(Relaxed),
        sys::TIMEOUT.load(Relaxed),
        sys::MENU_TIMEOUT.load(Relaxed),
        sys::CONTRAST.load(Relaxed),
        sys::DISPLAY.load(Relaxed) as u8,
        sys::ANIMATION.load(Relaxed),
        sys::GEAR.load(Relaxed),
        sys::GESTURE_RATE.load(Relaxed),
        sys::DEBOUNCE.load(Relaxed),
        input::GEAR.load(Relaxed),
        input::SCROLL.load(Relaxed),
        input::ACCEL.load(Relaxed) as u8,
    ]);
    v[12..].copy_from_slice(&extra());
    v
}
pub fn valid_settings(v: &[u8]) -> bool {
    if !stats::options_ready()
        || v.len() != 28
        || v[3] == 0
        || v[..12]
            .iter()
            .zip([2, 3, 3, 255, 1, 2, 6, 3, 3, 2, 2, 1])
            .any(|(&n, max)| n > max)
    {
        return false;
    }
    let data = v[12..].try_into().unwrap();
    valid(&data)
}
pub fn apply(v: &[u8]) -> bool {
    if !valid_settings(v) {
        return false;
    }
    let data = v[12..].try_into().unwrap();
    if v == export() {
        return true;
    }
    sys::POWER.store(v[0], Relaxed);
    sys::TIMEOUT.store(v[1], Relaxed);
    sys::MENU_TIMEOUT.store(v[2], Relaxed);
    sys::CONTRAST.store(v[3], Relaxed);
    sys::DISPLAY.store(v[4] != 0, Relaxed);
    sys::ANIMATION.store(v[5], Relaxed);
    sys::GEAR.store(v[6], Relaxed);
    sys::GESTURE_RATE.store(v[7], Relaxed);
    sys::DEBOUNCE.store(v[8], Relaxed);
    input::GEAR.store(v[9], Relaxed);
    input::SCROLL.store(v[10], Relaxed);
    input::ACCEL.store(v[11] != 0, Relaxed);
    let previous_mask = extra()[7];
    install(data);
    if previous_mask != data[7] {
        stats::preview_page();
    }
    sys::mark_dirty();
    crate::panda_ui::touch();
    true
}

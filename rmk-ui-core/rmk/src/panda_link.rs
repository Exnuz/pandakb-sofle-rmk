//! Split policy, bounded diagnostics and VDDH estimates for the Sofle profile.
use crate::{panda_system as sys, panda_ui as ui};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed};

const DEFAULT: [u8; 11] = [0, 0, 0, 100, 100, 100, 100, 0, 0, 1, 1];
const LIMIT: [u8; 11] = [2, 3, 1, 100, 100, 200, 200, 3, 3, 3, 45];
static CONFIG: [AtomicU8; 11] = [const { AtomicU8::new(0) }; 11];
static READY: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicBool = AtomicBool::new(true);
static PEER: AtomicU8 = AtomicU8::new(0);
static SEEN: AtomicBool = AtomicBool::new(false);
static LAST: embassy_sync::blocking_mutex::Mutex<crate::RawMutex, core::cell::Cell<u64>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new(0));
// LEFT requests the extended report via the unused config flag 7.
// Older LEFT boards always receive the original v1 report.
pub static APPLIED_RGB: AtomicU8 = AtomicU8::new(0);
static REMOTE_RGB: AtomicU8 = AtomicU8::new(255);
pub fn right_rgb() -> Option<u8> {
    let v = REMOTE_RGB.load(Relaxed);
    (v <= 100 && fresh()).then_some(v)
}
static VISIBLE: AtomicBool = AtomicBool::new(true);
static VOLTS: [AtomicU16; 2] = [const { AtomicU16::new(0) }; 2];
static FILTER: AtomicU16 = AtomicU16::new(0);
static SAMPLE_AT: AtomicU32 = AtomicU32::new(0);
static SUPPLY_USB: AtomicBool = AtomicBool::new(false);
pub(crate) static ADC_WAKE: embassy_sync::signal::Signal<crate::RawMutex, ()> =
    embassy_sync::signal::Signal::new();
const ADC_VALID_MS: u32 = 35_000; // 30 s sampling plus scheduling headroom.
pub(crate) fn supply_usb() -> bool {
    let usb = ui::usb_powered();
    if SUPPLY_USB.swap(usb, Relaxed) != usb {
        FILTER.store(0, Relaxed);
        ADC_WAKE.signal(());
    }
    usb
}
fn recent_sample() -> u16 {
    supply_usb();
    if now().wrapping_sub(SAMPLE_AT.load(Relaxed)) >= ADC_VALID_MS {
        FILTER.store(0, Relaxed);
    }
    FILTER.load(Relaxed)
}

static QUALITY: AtomicU8 = AtomicU8::new(255);
static FAULT: AtomicU8 = AtomicU8::new(0);
static RTT: AtomicU16 = AtomicU16::new(0);
static COUNT: [AtomicU32; 9] = [const { AtomicU32::new(0) }; 9];
static DUPLICATES: AtomicU32 = AtomicU32::new(0);
static REJECTED: AtomicU32 = AtomicU32::new(0);
static QUALIFYING: AtomicU32 = AtomicU32::new(0);
static FALLBACKS: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
fn increment(counter: &AtomicU32) {
    let _ = counter.try_update(Relaxed, Relaxed, |n| n.checked_add(1));
}
fn compact(counter: &AtomicU32) -> u16 {
    counter.load(Relaxed).min(u16::MAX as u32) as u16
}
/// Only structurally valid replies reach this point. Pending discovery
/// and gap repair are neither committed samples nor communication errors.
pub fn wire_reply(accepted: bool, duplicate: bool, pending: bool) {
    if pending {
        increment(&QUALIFYING);
    } else if !accepted {
        increment(&REJECTED);
    } else if duplicate {
        increment(&DUPLICATES);
    }
}
static RADIO: AtomicU16 = AtomicU16::new(0);
static SCAN: AtomicU16 = AtomicU16::new(0);
static SCAN_MAX: AtomicU16 = AtomicU16::new(0);
static PEER_SCAN: AtomicU16 = AtomicU16::new(0);
static PEER_STACK: AtomicU16 = AtomicU16::new(0);
static STACK: AtomicU16 = AtomicU16::new(0);
fn now() -> u32 {
    embassy_time::Instant::now().as_millis() as u32
}
pub fn set_role(left: bool) {
    LEFT.store(left, Relaxed);
}
fn get(i: usize) -> u8 {
    if READY.load(Relaxed) {
        CONFIG[i].load(Relaxed)
    } else {
        DEFAULT[i]
    }
}
pub fn settings() -> [u8; 11] {
    core::array::from_fn(get)
}
fn valid(data: &[u8; 11]) -> bool {
    data[10] & 1 == 1
        && policy_bits(data[10]) < 3
        && data.iter().zip(LIMIT).all(|(&x, max)| x <= max)
}
fn install(data: [u8; 11]) {
    for (a, v) in CONFIG.iter().zip(data) {
        a.store(v, Relaxed)
    }
    READY.store(true, Relaxed);
}
pub fn restore(data: [u8; 11]) {
    install(if valid(&data) { data } else { DEFAULT });
}
pub fn apply(data: [u8; 11], expected: u16) -> bool {
    if !valid(&data) || !READY.load(Relaxed) || expected != sys::SYS_REV.load(Relaxed) {
        return false;
    }
    if settings() != data {
        install(data);
        if data[0] == 1 {
            wire_event(5);
        }
        sys::LEFT_BATTERY.store(battery_level(true), Relaxed);
        sys::mark_dirty();
        ui::touch();
    }
    true
}
pub fn mode() -> u8 {
    if LEFT.load(Relaxed) && !READY.load(Relaxed) {
        1
    } else {
        get(0)
    }
}
pub fn dashboard() -> u8 {
    match get(1) {
        3 => u8::from(!ui::usb_powered()),
        n => n,
    }
}
pub fn cycle_dashboard() {
    let mut next = settings();
    next[1] = (next[1] + 1) % 4;
    apply(next, sys::SYS_REV.load(Relaxed));
}
fn policy_bits(x: u8) -> u8 {
    (x >> 1) & 3
}
pub fn policy() -> u8 {
    policy_bits(get(10))
}
pub fn transition_ms() -> u16 {
    [100, 0, 50, 150, 200, 300][usize::from(get(10) >> 3)]
}
// Separate from link policy so older clients may still edit B7 safely.
static DISPLAY_OPTIONS: AtomicU16 = AtomicU16::new(0);
pub fn display_options() -> u16 {
    DISPLAY_OPTIONS.load(Relaxed)
}
pub fn restore_display(v: u16) {
    if v < 4096 && v & 3 != 3 {
        DISPLAY_OPTIONS.store(v, Relaxed);
    }
}
static OLED_CHANGE: AtomicBool = AtomicBool::new(false);
pub fn take_oled_change() -> bool {
    OLED_CHANGE.swap(false, Relaxed)
}
pub(crate) static REPORT_WAKE: embassy_sync::signal::Signal<crate::RawMutex, ()> =
    embassy_sync::signal::Signal::new();
static OLED: AtomicBool = AtomicBool::new(true);
pub fn set_oled_visible(v: bool) {
    if OLED.swap(v, Relaxed) != v {
        OLED_CHANGE.store(true, Relaxed);
        REPORT_WAKE.signal(());
    }
}
pub fn peer_fresh() -> bool {
    fresh()
}
pub fn right_oled() -> bool {
    !fresh() || PEER.load(Relaxed) & 12 != 8
}
static WIRE: AtomicU8 = AtomicU8::new(0);
static LOG: [AtomicU8; 8] = [const { AtomicU8::new(0) }; 8];
static LOG_AT: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
fn seconds() -> u32 {
    (embassy_time::Instant::now().as_millis() / 1000) as u32
}
static LOG_POS: AtomicU8 = AtomicU8::new(0);
fn log(code: u8) {
    let pos = LOG_POS.fetch_add(1, Relaxed);
    let i = usize::from(pos % 8);
    LOG_AT[i].store(seconds(), Relaxed);
    LOG[i].store(code, Relaxed);
}
pub fn wire_event(status: u8) {
    let prev = WIRE.swap(status, Relaxed);
    if status != prev {
        crate::panda_lighting::OLED_WAKE.signal(());
    }
    if status == 2 {
        ACTIVE.store(true, Relaxed);
    } else if matches!(status, 0 | 3 | 5 | 6)
        && ACTIVE.swap(false, Relaxed)
        && crate::DIAGNOSTIC_SPLIT.load(Relaxed)
    {
        increment(&FALLBACKS);
    }
    if matches!(status, 0 | 3 | 5 | 6) {
        RTT.store(0, Relaxed);
        QUALITY.store(255, Relaxed);
        FAULT.store(0, Relaxed);
    }
    if status != prev && matches!(status, 3 | 6) {
        log(16 + status);
    }
}
pub fn stack_units() -> u16 {
    STACK.load(Relaxed)
}
pub fn shared() -> bool {
    get(2) != 0
}
pub fn brightness(left: bool, requested: u8) -> u8 {
    ((u16::from(requested.min(100)) * u16::from(get(if left { 3 } else { 4 })) + 50) / 100) as u8
}
pub fn power(usb: bool, base: u8) -> u8 {
    if policy() == 2 {
        return 1;
    }
    if policy() == 1 && usb {
        return 2;
    }
    match get(if usb { 7 } else { 8 }) {
        0 => base,
        v => v - 1,
    }
}
/// Mirror RIGHT's display timer supply. Independent timers use RIGHT's
/// VBUS report (battery profile while missing), shared timers use LEFT.
pub(crate) fn right_live_eco() -> bool {
    let usb = usb(shared());
    let mode = power(usb, sys::POWER.load(Relaxed));
    mode == 1 || (mode == 0 && !usb)
}
pub fn notification_ms() -> u32 {
    [0, 900, 1800, 3000][get(9) as usize]
}
pub fn idle() -> bool {
    let t = embassy_time::Instant::now().as_millis();
    ui::PAGE.load(Relaxed) == 0 && (t as u32).wrapping_sub(sys::activity_at(t)) > 5000
}
fn fresh() -> bool {
    SEEN.load(Relaxed)
        && embassy_time::Instant::now().as_millis().wrapping_sub(LAST.lock(|v| v.get())) < 4000
}
/// A new HELLO may precede the first telemetry frame after reconnect.
pub fn forget_peer() {
    reset_ui_metrics();
    PING_ACTIVE.store(false, Relaxed);
    BLE_MS.store(0, Relaxed);
    SEEN.store(false, Relaxed);
    PEER.store(0, Relaxed);
    REMOTE_RGB.store(255, Relaxed);
    VOLTS[1].store(0, Relaxed);
    PEER_SCAN.store(0, Relaxed);
    PEER_STACK.store(0, Relaxed);
}
fn observe(flags: u8) {
    PEER.store(flags, Relaxed);
    LAST.lock(|v| v.set(embassy_time::Instant::now().as_millis()));
    SEEN.store(true, Relaxed);
}
pub fn usb(left: bool) -> bool {
    if left == LEFT.load(Relaxed) {
        supply_usb()
    } else {
        fresh() && PEER.load(Relaxed) & 1 != 0
    }
}
pub fn left_usb() -> bool {
    usb(true)
}
pub fn set_visible(v: bool) {
    VISIBLE.store(v, Relaxed);
}
pub fn right_visible() -> bool {
    !fresh() || PEER.load(Relaxed) & 2 != 0
}
pub fn mv(left: bool) -> u16 {
    if left != LEFT.load(Relaxed) && !fresh() {
        return 0;
    }
    if left == LEFT.load(Relaxed) {
        let f = recent_sample();
        if f == 0 {
            return 0;
        }
        return (i32::from(f) + i32::from(get(if left { 5 } else { 6 })) - 100).clamp(0, 6000)
            as u16;
    }
    VOLTS[usize::from(!left)].load(Relaxed)
}
pub fn percent(left: bool) -> Option<u8> {
    let v = mv(left);
    (v > 0).then(|| ((v.saturating_sub(3564) + 3) / 6).min(100) as u8)
}
/// Both WebHID and OLED show the same estimate. Keep the ADC path independent
/// so USB voltage cannot be translated to a user-facing battery percentage.
pub fn battery_level(left: bool) -> u8 {
    if left != LEFT.load(Relaxed) {
        let version = sys::RIGHT_VERSION.load(Relaxed);
        if left || version == 0 {
            return 255;
        }
        if version < 0x0914 {
            return match sys::RIGHT_BATTERY.load(Relaxed) {
                v @ 0..=100 => v,
                _ => 255,
            };
        }
    }
    if usb(left) {
        255
    } else {
        percent(left).unwrap_or(255)
    }
}
pub(crate) fn local_percent() -> Option<u8> {
    let left = LEFT.load(Relaxed);
    (!supply_usb()).then(|| percent(left)).flatten()
}
pub(crate) fn sample_vddh(raw: u16, sampled_usb: bool) {
    battery_adc(raw);
    if sampled_usb != supply_usb() {
        FILTER.store(0, Relaxed);
        ADC_WAKE.signal(());
    }
}
pub fn battery_adc(raw: u16) -> u8 {
    let left = LEFT.load(Relaxed);
    let input = ((u32::from(raw) * 18000 + 2048) / 4096).min(6000) as u16;
    let old = recent_sample();
    SAMPLE_AT.store(now(), Relaxed);
    let filtered = if old == 0 || old.abs_diff(input) > 400 {
        input
    } else {
        (3 * old + input + 2) / 4
    };
    FILTER.store(filtered, Relaxed);
    percent(left).unwrap_or(0)
}
// Cumulative transport diagnostics, never store characters or positions.
static DEPTH: AtomicU8 = AtomicU8::new(0);
static MISSED: AtomicU32 = AtomicU32::new(0);
pub(crate) fn missed(n: u16) {
    let _ = MISSED.try_update(Relaxed, Relaxed, |v| Some(v.saturating_add(n.into())));
}
static REPAIRS: AtomicU32 = AtomicU32::new(0);
static SWITCHES: AtomicU32 = AtomicU32::new(0);
static ROUTE: AtomicU8 = AtomicU8::new(0);
static MAX_WIRE: AtomicU16 = AtomicU16::new(0);
static PING: AtomicU32 = AtomicU32::new(0);
static PING_ACTIVE: AtomicBool = AtomicBool::new(false);
static PROBE: AtomicBool = AtomicBool::new(false);
static BLE_MS: AtomicU16 = AtomicU16::new(0);
static MAX_BLE: AtomicU16 = AtomicU16::new(0);
// Independent of the keyboard edge FIFO. RX/TX count rejected mailbox
// inserts only. Queue backpressure and intentional session clears are not drops.
static CONTROL_RX: AtomicU16 = AtomicU16::new(0);
static CONTROL_TX: AtomicU16 = AtomicU16::new(0);
static RIGHT_DROPS: AtomicU32 = AtomicU32::new(0);
static RIGHT_DROPS_AT: embassy_sync::blocking_mutex::Mutex<crate::RawMutex, core::cell::Cell<Option<u64>>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new(None));
pub fn control_drop(tx: bool) {
    let count = if tx { &CONTROL_TX } else { &CONTROL_RX };
    let _ = count.try_update(Relaxed, Relaxed, |n| Some(n.saturating_add(1)));
}
pub fn control_counts() -> u32 {
    u32::from(CONTROL_RX.load(Relaxed)) | (u32::from(CONTROL_TX.load(Relaxed)) << 16)
}
pub fn right_counts(value: Option<u32>) {
    RIGHT_DROPS_AT.lock(|at| {
        at.set(value.map(|n| {
            RIGHT_DROPS.store(n, Relaxed);
            embassy_time::Instant::now().as_millis()
        }));
    });
}
static OVERFLOW: AtomicU16 = AtomicU16::new(0);
static UI_FPS: AtomicU8 = AtomicU8::new(255);
static UI_AGE: AtomicU16 = AtomicU16::new(65535);
static UI_AT: embassy_sync::blocking_mutex::Mutex<crate::RawMutex,core::cell::Cell<u64>> =
    embassy_sync::blocking_mutex::Mutex::new(core::cell::Cell::new(0));
pub fn metrics_fresh(at:u64,t:u64)->bool { t.wrapping_sub(at)<5000 }
static UI_SYNC: AtomicU16 = AtomicU16::new(65535);
static UI_TOKEN: AtomicU32 = AtomicU32::new(0);
pub fn queue_overflow() {
    let _ = OVERFLOW.try_update(Relaxed, Relaxed, |v| Some(v.saturating_add(1)));
}
pub fn reset_ui_metrics() {
    right_counts(None);
    UI_SYNC.store(65535, Relaxed);
    UI_FPS.store(255, Relaxed);
    PROBE.store(false, Relaxed);
    BLE_MS.store(0, Relaxed);
}
pub fn next_ui_token() -> u32 {
    loop {
        let t = UI_TOKEN.fetch_add(1, Relaxed).wrapping_add(1);
        if t != 0 {
            return t;
        }
    }
}
pub fn metrics_requested() -> bool {
    PROBE.load(Relaxed)
}
pub fn needs_metrics() -> bool {
    PROBE.swap(false, Relaxed)
}
pub fn ui_metrics(fps: u8, age: u16, first: Option<u16>, elapsed: u16, radio: bool) {
    if let Some(ms) = first {
        UI_SYNC.store(ms, Relaxed);
    }
    UI_FPS.store(fps, Relaxed);
    UI_AGE.store(age, Relaxed);
    UI_AT.lock(|v|v.set(embassy_time::Instant::now().as_millis()));
    if radio {
        BLE_MS.store(elapsed, Relaxed);
        MAX_BLE.fetch_max(elapsed, Relaxed);
    }
}
pub fn queue_depth(n: usize) {
    DEPTH.fetch_max(n.min(255) as u8, Relaxed);
}
pub fn repaired(n: u16) {
    let _ = REPAIRS.try_update(Relaxed, Relaxed, |v| Some(v.saturating_add(n.into())));
}
pub(crate) fn report_route(route: u8) {
    if route != 0 {
        let old = ROUTE.swap(route, Relaxed);
        if old != 0 && old != route {
            increment(&SWITCHES);
        }
    }
}
pub(crate) fn probe() -> Option<u32> {
    if !PROBE.swap(false, Relaxed) {
        return None;
    }
    let stamp = now();
    BLE_MS.store(0, Relaxed);
    PING.store(stamp, Relaxed);
    PING_ACTIVE.store(true, Relaxed);
    Some(stamp)
}
pub(crate) fn ble_echo(stamp: u32) {
    if stamp == PING.load(Relaxed) && PING_ACTIVE.swap(false, Relaxed) {
        let elapsed = now().wrapping_sub(stamp);
        if elapsed <= 2000 {
            let ms = elapsed.max(1) as u16;
            BLE_MS.store(ms, Relaxed);
            MAX_BLE.fetch_max(ms, Relaxed);
        }
    }
}
pub fn sample(ok: bool, elapsed_us: u32, fault: u8) {
    if !ok && fault == 1 && matches!(WIRE.load(Relaxed), 0 | 3 | 5) {
        return;
    }
    let code = if ok { 0 } else { fault.clamp(1, 8) };
    increment(&COUNT[usize::from(code)]);
    if FAULT.swap(code, Relaxed) != code && code != 0 {
        log(code);
    }
    let target = if ok { 100u16 } else { 0 };
    let prev = QUALITY.load(Relaxed);
    QUALITY.store(
        if prev > 100 {
            target as u8
        } else {
            ((7 * u16::from(prev) + target + if ok { 7 } else { 0 }) / 8) as u8
        },
        Relaxed,
    );
    if ok {
        MAX_WIRE.fetch_max(elapsed_us.min(65535) as u16, Relaxed);
        RTT.store(elapsed_us.min(65535) as u16, Relaxed);
    }
}
pub fn quality() -> u8 {
    QUALITY.load(Relaxed)
}
pub fn fault() -> u8 {
    FAULT.load(Relaxed)
}
fn error_count() -> u32 {
    COUNT[1..]
        .iter()
        .fold(0u32, |n, a| n.saturating_add(a.load(Relaxed)))
}
pub fn errors() -> u16 {
    error_count().min(u16::MAX as u32) as u16
}
pub fn rtt_us() -> u16 {
    RTT.load(Relaxed)
}
pub fn radio_press() {
    let _ = RADIO.try_update(Relaxed, Relaxed, |n| n.checked_add(1));
}
pub fn radio_presses() -> u16 {
    RADIO.load(Relaxed)
}
pub fn scan(us: u64, _edge: bool) {
    let v = us.min(65535) as u16;
    SCAN.store(v, Relaxed);
    if v > SCAN_MAX.load(Relaxed) {
        SCAN_MAX.fetch_max(v, Relaxed);
    }
}
pub fn config_frame() -> [u8; 12] {
    let mut d = [0; 12];
    d[..11].copy_from_slice(&settings());
    d[11] = 0xc0 | u8::from(supply_usb()) | (u8::from(!idle()) << 1) | (u8::from(shared()) << 2);
    d
}
pub fn receive_config(d: [u8; 12]) {
    let data = d[..11].try_into().unwrap();
    if !valid(&data) {
        return;
    }
    let changed = settings() != data;
    install(data);
    observe(d[11]);
    if changed {
        ui::touch();
    }
}
pub fn report_frame() -> [u8; 8] {
    let mut d = [0; 8];
    d[0] = if fresh() && PEER.load(Relaxed) & 0x80 != 0 {
        0x80 | APPLIED_RGB.load(Relaxed).min(100)
    } else {
        1
    };
    d[1] = u8::from(supply_usb())
        | (u8::from(VISIBLE.load(Relaxed)) << 1)
        | 8
        | (u8::from(OLED.load(Relaxed)) << 2)
        | ((MISSED.load(Relaxed) as u8) << 4);
    d[2..4].copy_from_slice(&mv(false).to_le_bytes());
    d[4..6].copy_from_slice(&SCAN_MAX.load(Relaxed).to_le_bytes());
    d[6..8].copy_from_slice(&STACK.load(Relaxed).to_le_bytes());
    d
}
pub fn receive_report(d: [u8; 8]) {
    let v = u16::from_le_bytes([d[2], d[3]]);
    if v > 6000 {
        return;
    }
    let rgb = match d[0] {
        1 => 255,
        128..=228 => d[0] & 127,
        _ => return,
    };
    REMOTE_RGB.store(rgb, Relaxed);
    if d[1] & 8 != 0 {
        // RIGHT advertises missing Live sequence count modulo 16 in the high nibble.
        if fresh() {
            missed(u16::from(
                (d[1] >> 4).wrapping_sub(PEER.load(Relaxed) >> 4) & 15,
            ));
        }
    }
    observe(d[1]);
    VOLTS[1].store(v, Relaxed);
    let level = if d[1] & 1 == 0 {
        percent(false).unwrap_or(255)
    } else {
        255
    };
    sys::RIGHT_BATTERY.store(level, Relaxed);
    PEER_SCAN.store(u16::from_le_bytes([d[4], d[5]]), Relaxed);
    PEER_STACK.store(u16::from_le_bytes([d[6], d[7]]), Relaxed);
}
pub fn stack_used(bytes: u32) {
    STACK.fetch_max(bytes.div_ceil(4).min(65535) as u16, Relaxed);
}
pub fn packet(req: &[u8; 32], out: &mut [u8; 32]) -> bool {
    if req[0] != 2 || !(0xb6..=0xbb).contains(&req[1]) {
        return false;
    }
    *out = *req;
    out[2..].fill(0);
    match req[1] {
        0xb6 => {
            out[2..13].copy_from_slice(&settings());
            out[13..15].copy_from_slice(&sys::SYS_REV.load(Relaxed).to_le_bytes());
            out[15] = READY.load(Relaxed) as u8;
            out[16] = 49;
            out[17..19].copy_from_slice(&display_options().to_le_bytes());
        }
        0xb7 => {
            let opts = u16::from_le_bytes([req[17], req[18]]);
            if req[16] == 49 && req[19] == 1 {
                *out = *req;
                if !READY.load(Relaxed)
                    || sys::SYS_REV.load(Relaxed) != u16::from_le_bytes([req[13], req[14]])
                {
                    out[0] = 255;
                } else {
                    crate::panda_stats::reset_peak();
                }
                return true;
            }
            if (req[16] == 0 || (req[16] == 49 && opts < 4096 && opts & 3 != 3 && req[19] == 0))
                && apply(
                    req[2..13].try_into().unwrap(),
                    u16::from_le_bytes([req[13], req[14]]),
                )
            {
                if req[16] == 49 && display_options() != opts {
                    restore_display(opts);
                    sys::mark_dirty();
                    ui::touch();
                }
                *out = *req
            } else {
                *out = *req;
                out[0] = 255;
            }
        }
        0xb8 => {
            out[2] = 1;
            out[3] = u8::from(usb(true))
                | (u8::from(usb(false)) << 1)
                | (u8::from(fresh()) << 2)
                | (u8::from(right_visible()) << 3);
            out[4] = quality();
            out[5] = fault();
            for (chunk, value) in out[6..].chunks_exact_mut(2).zip([
                rtt_us(),
                radio_presses(),
                mv(true),
                mv(false),
                compact(&COUNT[0]),
                errors(),
                compact(&COUNT[2]),
                compact(&COUNT[1]),
                SCAN.load(Relaxed),
                SCAN_MAX.load(Relaxed),
                PEER_SCAN.load(Relaxed),
                STACK.load(Relaxed),
                PEER_STACK.load(Relaxed),
            ]) {
                chunk.copy_from_slice(&value.to_le_bytes());
            }
        }
        0xba => {
            out[2] = req[2];
            if req[2] == 0 {
                let idx = LOG_POS.load(Relaxed);
                out[27..31].copy_from_slice(&crate::panda_stats::freeze_activity().to_le_bytes());
                for i in 0..8 {
                    let slot = usize::from(idx.wrapping_sub(i + 1) % 8);
                    let start = 3 + usize::from(i) * 3;
                    out[start] = LOG[slot].load(Relaxed);
                    let age = seconds()
                        .wrapping_sub(LOG_AT[slot].load(Relaxed))
                        .min(65535) as u16;
                    out[start + 1..start + 3].copy_from_slice(&age.to_le_bytes());
                }
            } else if req[2] == 252 {
                out[3] = 57;
                let wire = crate::split::hybrid::wired_active();
                let ble = crate::DIAGNOSTIC_SPLIT.load(Relaxed);
                out[4] = u8::from(ble) | (u8::from(wire) << 1);
                out[5] = crate::split::hybrid::last_route();
                out[6..10].copy_from_slice(&control_counts().to_le_bytes());
                let t = embassy_time::Instant::now().as_millis();
                if wire && !ble && RIGHT_DROPS_AT.lock(|v| v.get().is_some_and(|at| t.wrapping_sub(at) < 4000)) {
                    out[10] = 1;
                    out[11..15].copy_from_slice(&RIGHT_DROPS.load(Relaxed).to_le_bytes());
                }
            } else if req[2] == 253 {
                out[3] = 49;
                out[4] = DEPTH.load(Relaxed);
                out[5..9].copy_from_slice(&REPAIRS.load(Relaxed).to_le_bytes());
                out[9..13].copy_from_slice(&SWITCHES.load(Relaxed).to_le_bytes());
                out[13..15].copy_from_slice(&MAX_WIRE.load(Relaxed).to_le_bytes());
                out[15..17].copy_from_slice(&MAX_BLE.load(Relaxed).to_le_bytes());
                out[23] = 53;
                out[31] = 57;
                out[24..29].fill(255);
                out[29..31].copy_from_slice(&OVERFLOW.load(Relaxed).to_le_bytes());
                let radio = crate::DIAGNOSTIC_SPLIT.load(Relaxed);
                if sys::RIGHT_VERSION.load(Relaxed) >= 0x0935
                    && (radio || crate::split::hybrid::wired_active())
                {
                    let at = UI_AT.lock(|v| v.get());
                    let t = embassy_time::Instant::now().as_millis();
                    if metrics_fresh(at, t) && UI_FPS.load(Relaxed) != 255
                    {
                        out[24] = UI_FPS.load(Relaxed);
                        // Age from receipt in LEFT's clock domain. Saturation
                        // preserves the unavailable marker sent by RIGHT.
                        let age = UI_AGE.load(Relaxed).saturating_add(t.wrapping_sub(at) as u16);
                        out[25..27].copy_from_slice(&age.to_le_bytes());
                        if radio {
                            out[17..19].copy_from_slice(&BLE_MS.load(Relaxed).to_le_bytes());
                        }
                    }
                    out[27..29].copy_from_slice(&UI_SYNC.load(Relaxed).to_le_bytes());
                    PROBE.store(true, Relaxed);
                } else if radio && sys::RIGHT_VERSION.load(Relaxed) >= 0x0931 {
                    if now().wrapping_sub(PING.load(Relaxed)) < 5000 {
                        out[17..19].copy_from_slice(&BLE_MS.load(Relaxed).to_le_bytes());
                    }
                    PROBE.store(true, Relaxed);
                }
                out[19..23].copy_from_slice(&MISSED.load(Relaxed).to_le_bytes());
            } else if req[2] == 254 {
                let accepted = COUNT[0].load(Relaxed);
                let rejected = REJECTED.load(Relaxed);
                let pending = QUALIFYING.load(Relaxed);
                for (chunk, count) in out[3..].chunks_exact_mut(4).zip([
                    accepted.saturating_add(rejected).saturating_add(pending),
                    accepted,
                    DUPLICATES.load(Relaxed),
                    rejected,
                    FALLBACKS.load(Relaxed),
                    error_count(),
                    pending,
                ]) {
                    chunk.copy_from_slice(&count.to_le_bytes());
                }
            } else if !crate::panda_stats::activity_page(req[2], out) {
                out[0] = 255;
            }
        }
        0xbb => {
            *out = *req;
            let day = u32::from_le_bytes(req[2..6].try_into().unwrap());
            let secs = u32::from_le_bytes(req[6..10].try_into().unwrap());
            if !crate::panda_stats::sync_day(day, secs) {
                out[0] = 255;
            }
        }
        _ => {
            out[21] = WIRE.load(Relaxed);
            out[26] = 1; // BA/254 offers wide counters.
            out[2] = 1;
            for (chunk, n) in out[3..].chunks_exact_mut(2).zip(COUNT.iter()) {
                chunk.copy_from_slice(&compact(n).to_le_bytes());
            }
        }
    }
    true
}

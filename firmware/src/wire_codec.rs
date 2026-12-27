// SPDX-License-Identifier: MIT
//! RC9.26 physical link. Both fixed frame sizes carry CRC-16. The tags
//! distinguish compact key polls from larger, bidirectional control slots.
//! A session cookie correlates devices, it is not authentication.
const QUERY_TAG: u8 = 0xc4;
const REPLY_TAG: u8 = 0x3e;
pub const QUERY: usize = 8;
pub const REPLY: usize = 21;
pub const CONTROL: usize = 32;
pub const LONG_QUERY: usize = QUERY + CONTROL;
pub const LONG_REPLY: usize = REPLY + CONTROL;
pub type Snapshot = (u16, u32, u16, [u8; 8]);
pub const EMPTY: [u8; CONTROL] = [255; CONTROL];
pub const TURN_US: u64 = 900;
#[cfg(feature = "fast-wire")]
pub const BAUD: u64 = 115_200;
#[cfg(not(feature = "fast-wire"))]
pub const BAUD: u64 = 57_600;
pub const RX_MARGIN_US: u64 = 5_200;
pub const TX_WINDOW_US: u64 = 3_800;
pub const SHORT_PULSE: u64 = 600;
pub const LONG_PULSE: u64 = 2400;
pub fn is_long(us: u64) -> bool {
    us >= 1500
}
pub const fn duration(n: usize) -> u64 {
    (n as u64 * 10_000_000).div_ceil(BAUD)
}
pub fn can_answer(query_len: usize, elapsed: u64) -> bool {
    elapsed <= duration(query_len) + TX_WINDOW_US
}
pub fn confirms(last: Option<(u16, u16)>, id: u16, cookie: u16, age_us: u64) -> bool {
    age_us <= 78_000 && cookie != 0 && last == Some((id.wrapping_sub(1), cookie))
}
pub fn extended(cookie: u16, ble: bool) -> bool {
    cookie != 0 && !ble
}

fn crc(bytes: &[u8]) -> u16 {
    // CRC-16/CCITT-FALSE
    bytes.iter().fold(0xffffu16, |mut value, &b| {
        value ^= (b as u16) << 8;
        for _ in 0..8 {
            value = (value << 1) ^ if value & 0x8000 != 0 { 0x1021 } else { 0 };
        }
        value
    })
}

fn seal(frame: &mut [u8]) {
    let (body, check) = frame.split_at_mut(frame.len() - 2);
    check.copy_from_slice(&crc(body).to_le_bytes());
}
fn valid(frame: &[u8]) -> bool {
    let (body, check) = frame.split_at(frame.len() - 2);
    check == crc(body).to_le_bytes()
}

fn pack_query<const N: usize>(id: u16, cookie: u16, ack: bool) -> [u8; N] {
    let mut f = [0; N];
    f[0] = QUERY_TAG;
    f[1] = u8::from(ack) | if N == LONG_QUERY { 2 } else { 0 };
    f[2..4].copy_from_slice(&id.to_le_bytes());
    f[4..6].copy_from_slice(&cookie.to_le_bytes());
    f
}
pub fn query(id: u16, cookie: u16, ack: bool) -> [u8; QUERY] {
    let mut frame = pack_query(id, cookie, ack);
    seal(&mut frame);
    frame
}
pub fn long_query(id: u16, cookie: u16, ack: bool, payload: [u8; CONTROL]) -> [u8; LONG_QUERY] {
    let mut frame = pack_query(id, cookie, ack);
    frame[6..6 + CONTROL].copy_from_slice(&payload);
    seal(&mut frame);
    frame
}
// Timing is requested only after a versioned Hello on the same pair.
// Discovery stays byte-for-byte compatible. Reply tags prevent a late
// legacy image (0xff padding) from being interpreted as a long hold.
pub fn request_timing<const N: usize>(f: [u8; N], timed: bool) -> [u8; N] {
    request_gap(f, timed, false)
}
pub fn request_gap<const N: usize>(mut f: [u8; N], timed: bool, gap: bool) -> [u8; N] {
    if timed {
        f[1] |= if gap { 12 } else { 4 };
        seal(&mut f);
    }
    f
}
pub fn mark_timing<const N: usize>(f: [u8; N], timed: bool) -> [u8; N] {
    mark_gap(f, timed, false)
}
pub fn mark_gap<const N: usize>(mut f: [u8; N], timed: bool, gap: bool) -> [u8; N] {
    if timed {
        f[0] |= if gap { 0xc0 } else { 0x80 };
        seal(&mut f);
    }
    f
}
pub fn read_query<const N: usize>(frame: &[u8; N], cookie: u16) -> Option<(u16, bool)> {
    if !matches!(N, QUERY | LONG_QUERY)
        || cookie == 0
        || frame[0] != QUERY_TAG
        || frame[1] & 12 == 8
        || (frame[1] & !12) >> 1 != u8::from(N == LONG_QUERY)
        || !valid(frame)
    {
        return None;
    }
    let received = u16::from_le_bytes([frame[4], frame[5]]);
    // Only a short unacknowledged lookup can have a wildcard cookie.
    if received != cookie && !(received == 0 && frame[1] == 0) {
        return None;
    }
    Some((u16::from_le_bytes([frame[2], frame[3]]), frame[1] & 1 != 0))
}
fn pack_reply<const N: usize>(id: u16, (seq, keys, cookie, history): Snapshot) -> [u8; N] {
    let mut f = [0; N];
    f[0] = REPLY_TAG | u8::from(N == LONG_REPLY);
    f[1..3].copy_from_slice(&id.to_le_bytes());
    f[3..5].copy_from_slice(&seq.to_le_bytes());
    f[5..9].copy_from_slice(&keys.to_le_bytes());
    f[9..11].copy_from_slice(&cookie.to_le_bytes());
    f[11..19].copy_from_slice(&history);
    f
}
pub fn reply(id: u16, snap: Snapshot) -> [u8; REPLY] {
    let mut f = pack_reply(id, snap);
    seal(&mut f);
    f
}
pub fn long_reply(id: u16, snap: Snapshot, payload: [u8; CONTROL]) -> [u8; LONG_REPLY] {
    let mut f = pack_reply(id, snap);
    f[19..19 + CONTROL].copy_from_slice(&payload);
    seal(&mut f);
    f
}
pub fn read_reply<const N: usize>(f: &[u8; N], id: u16, cookie: u16) -> Option<Snapshot> {
    read_image(f, id, cookie, false)
}
pub fn read_image<const N: usize>(f: &[u8; N], id: u16, cookie: u16, timed: bool) -> Option<Snapshot> {
    read_gap(f, id, cookie, timed, false)
}
pub fn read_gap<const N: usize>(f: &[u8; N], id: u16, cookie: u16, timed: bool, gap: bool) -> Option<Snapshot> {
    if !matches!(N, REPLY | LONG_REPLY)
        || (timed && cookie == 0)
        || gap && !timed
        || f[0] != REPLY_TAG | u8::from(N == LONG_REPLY) | if gap { 0xc0 } else if timed { 0x80 } else { 0 }
        || f[1..3] != id.to_le_bytes()
        || !valid(f)
    {
        return None;
    }
    let received = u16::from_le_bytes([f[9], f[10]]);
    if received == 0 || received != cookie && !(cookie == 0 && N == REPLY) {
        return None;
    }
    let seq = u16::from_le_bytes([f[3], f[4]]);
    let keys = u32::from_le_bytes(f[5..9].try_into().ok()?);
    let history: [u8; 8] = f[11..19].try_into().ok()?;
    // The encoder cannot be held clockwise and counterclockwise together.
    if keys >> 30 == 3 || (!timed && history.iter().any(|&v| v > 31 && v != 255)) {
        return None;
    }
    Some((seq, keys, received, history))
}

/// A short retry burst restores transient loss. Four bad exchanges within
/// eight force a quiet interval and a fresh handshake rather than flapping.
#[derive(Default)]
pub struct Cadence {
    retries: u8,
    acknowledged: u16,
    failures: u8,
    recent: bool,
    absent: u8,
}
impl Cadence {
    pub fn ack(&self, cookie: u16) -> bool {
        cookie != 0 && self.acknowledged == cookie
    }
    pub fn degraded(&self) -> bool {
        self.recent && self.failures.count_ones() >= 4
    }
    pub fn finish(&mut self, received: bool, accepted: u16, idle: bool) -> u64 {
        if self.degraded() {
            *self = Self::default();
        }
        self.acknowledged = if received { accepted } else { 0 };
        if received {
            self.recent = true;
            self.absent = 0;
            self.retries = 2;
        }
        if self.recent {
            self.failures = (self.failures << 1) | u8::from(!received);
            if self.degraded() {
                self.acknowledged = 0;
                self.retries = 0;
                return 750;
            }
        }
        if received {
            if idle && accepted != 0 { 23 } else { 1 }
        } else if self.retries > 0 {
            self.retries -= 1;
            1
        } else {
            self.absent = self.absent.saturating_add(1);
            self.recent = false;
            self.failures = 0;
            if idle && self.absent > 3 { 2000 } else { 500 }
        }
    }
}

/// A short input poll always follows a control slot, even under saturation.
/// An occasional empty slot collects reports and palette ACKs from RIGHT.
pub fn control_slot(
    cookie: u16,
    ble: bool,
    pending: bool,
    previous_long: bool,
    elapsed_ms: u64,
    policy: u8,
) -> bool {
    extended(cookie, ble)
        && !previous_long
        && (pending
            || elapsed_ms
                >= match policy {
                    1 => 40,
                    2 => 150,
                    _ => 80,
                })
}
pub fn delay_ms(base: u64, idle: bool, policy: u8) -> u64 {
    match (base, policy) {
        (23, 1) => 4,
        (23, 2) => 32,
        (1, 2) if !idle => 3,
        (500, 2) if idle => 1000,
        (2000, 2) => 4000,
        _ => base,
    }
}
#[derive(Default)]
pub struct WireState {
    last: Option<u64>,
}
impl WireState {
    pub fn known(&self) -> bool {
        self.last.is_some()
    }
    pub fn status(&mut self, now: u64, fault: u8, accepted: bool) -> u8 {
        if fault == 3 {
            return 6;
        }
        if accepted {
            self.last = Some(now);
            return 2;
        }
        if fault == 0 {
            return 1;
        }
        if fault != 1 {
            return 4;
        }
        match self.last {
            Some(t) if now.saturating_sub(t) < 100 => 2,
            Some(_) => 3,
            None => 0,
        }
    }
}

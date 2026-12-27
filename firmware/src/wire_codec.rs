// SPDX-License-Identifier: MIT
//! Fixed-length RC9.14 polling protocol. The GPIO wake pulse marks a fresh frame.
//! The cookie correlates with the BLE link and the counter rejects stale
//! exchanges. Neither is authentication or encryption on the physical cable.
const QUERY_TAG: u8 = 0xa4;
const REPLY_TAG: u8 = 0x5b;
pub const QUERY: usize = 8;
pub const REPLY: usize = 16;
pub type Snapshot = (u16, u32, u16, [u8; 3]);

/// A bare ack flag after reboot or a stalled exchange cannot light RIGHT.
pub fn confirms(last: Option<(u16, u16)>, id: u16, cookie: u16, age_us: u64) -> bool {
    age_us <= 32_000 && cookie != 0 && last == Some((id.wrapping_sub(1), cookie))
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

pub fn query(id: u16, cookie: u16, ack: bool) -> [u8; QUERY] {
    let mut frame = [0; QUERY];
    frame[0] = QUERY_TAG;
    frame[1] = ack as u8;
    frame[2..4].copy_from_slice(&id.to_le_bytes());
    frame[4..6].copy_from_slice(&cookie.to_le_bytes());
    seal(&mut frame);
    frame
}

pub fn read_query(frame: &[u8; QUERY], cookie: u16) -> Option<(u16, bool)> {
    if frame[0] != QUERY_TAG
        || frame[1] > 1
        || cookie == 0
        || frame[4..6] != cookie.to_le_bytes()
        || !valid(frame)
    {
        return None;
    }
    Some((u16::from_le_bytes([frame[2], frame[3]]), frame[1] == 1))
}

pub fn reply(id: u16, (seq, keys, cookie, history): Snapshot) -> [u8; REPLY] {
    let mut frame = [0; REPLY];
    frame[0] = REPLY_TAG;
    frame[1..3].copy_from_slice(&id.to_le_bytes());
    frame[3..5].copy_from_slice(&seq.to_le_bytes());
    frame[5..9].copy_from_slice(&keys.to_le_bytes());
    frame[9..11].copy_from_slice(&cookie.to_le_bytes());
    frame[11..14].copy_from_slice(&history);
    seal(&mut frame);
    frame
}

pub fn read_reply(frame: &[u8; REPLY], id: u16, cookie: u16) -> Option<Snapshot> {
    if frame[0] != REPLY_TAG
        || cookie == 0
        || frame[1..3] != id.to_le_bytes()
        || frame[9..11] != cookie.to_le_bytes()
        || !valid(frame)
    {
        return None;
    }
    let seq = u16::from_le_bytes(frame[3..5].try_into().ok()?);
    let keys = u32::from_le_bytes(frame[5..9].try_into().ok()?);
    let history: [u8; 3] = frame[11..14].try_into().ok()?;
    if keys >> 30 != 0 || history.iter().any(|&v| v >= 30 && v != 255) {
        return None;
    }
    Some((seq, keys, cookie, history))
}

/// Fast probes for a short loss burst. Once absent, let both sides idle.
#[derive(Default)]
pub struct Cadence {
    retries: u8,
    acknowledged: u16,
}
impl Cadence {
    pub fn ack(&self, cookie: u16) -> bool {
        cookie != 0 && self.acknowledged == cookie
    }
    pub fn finish(&mut self, received: bool, accepted: u16) -> u64 {
        self.acknowledged = if received { accepted } else { 0 };
        if received {
            self.retries = 2;
            1
        } else if self.retries > 0 {
            self.retries -= 1;
            1
        } else {
            500
        }
    }
}

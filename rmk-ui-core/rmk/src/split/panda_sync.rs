//! Bounded, transport-independent state for the Panda split extension.
//! Legacy peers keep their original packets; extensions are sent after Hello.
pub const BASE_CAPABILITIES: u8 = 0x0f;
pub const STATS_CAPABILITY: u8 = 0x10;
pub const LIGHTING_CAPABILITY: u8 = 0x20;
pub const WAKE_CAPABILITY: u8 = 0x80;
pub const DELTA_CAPABILITY: u8 = 0x40;
pub const CAPABILITIES: u8 =
    BASE_CAPABILITIES | STATS_CAPABILITY | LIGHTING_CAPABILITY | DELTA_CAPABILITY | WAKE_CAPABILITY;
/// Reliable epoch barrier for the ordered standalone TRRS control mailbox.
/// An opening packet may be lost, and either end can independently leave
/// the control loop. Never reset a partial palette for an identical retry.
#[derive(Default)]
pub struct WireEpoch {
    token: u32,
    ready: bool,
}
impl WireEpoch {
    pub fn start(token: u32) -> Self {
        Self {
            token: token.max(1),
            ready: false,
        }
    }
    pub fn token(&self) -> u32 {
        self.token
    }
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn confirm(&mut self, echo: u32) -> bool {
        self.ready = self.token != 0 && self.token == echo;
        self.ready
    }
    pub fn open(&mut self, token: u32) -> bool {
        if token == 0 || token == self.token {
            return false;
        }
        self.token = token;
        true
    }
}
pub fn allow_wake_tap(id: u8, held: u8, mods: u8, layer: u8, menu: u8) -> bool {
    id < 30 && held == 0 && mods == 0 && layer == 0 && menu == 0
}
pub fn poll_period_ms(now: u32, activity: u32, busy: bool) -> u64 {
    if busy || now.wrapping_sub(activity) < 5000 {
        20
    } else {
        100
    }
}
pub const PALETTE_BYTES: usize = 108;
pub const PART_BYTES: usize = 27;
pub const PARTS: u8 = 4;

pub fn checksum(bytes: &[u8; PALETTE_BYTES]) -> u32 {
    crate::panda_record::crc(bytes)
}

pub fn retry_delay_ms(power: u8, sleeping: bool, attempt: u8) -> u32 {
    let index = attempt.min(4) as usize;
    if sleeping {
        [1000, 2000, 5000, 10000, 30000][index]
    } else if power == 1 {
        [250, 500, 1000, 2000, 5000][index]
    } else {
        [100, 250, 500, 1000, 2000][index]
    }
}

/// A pending palette is immutable until a new generation replaces it. Lost
/// chunks/ACKs retry the whole small palette, with a capped backoff.
pub struct PaletteTx {
    generation: u16,
    data: Option<[u8; PALETTE_BYTES]>,
    part: u8,
    delta: bool,
    immediate: bool,
    changed: u8,
    acked: bool,
    sent_at: u32,
    retries: u8,
    retry_floor: u32,
}
impl PaletteTx {
    pub const fn new() -> Self {
        Self {
            generation: 0,
            data: None,
            part: PARTS,
            delta: false,
            immediate: false,
            changed: 15,
            acked: true,
            sent_at: 0,
            retries: 0,
            retry_floor: 300,
        }
    }
    pub fn set_retry_floor(&mut self, value: u32) {
        self.retry_floor = value.clamp(300, 2000);
    }
    pub fn retries(&self) -> u8 {
        self.retries
    }
    pub fn enable_delta(&mut self, enabled: bool) {
        self.delta = enabled;
    }
    pub fn clear(&mut self) {
        self.data = None;
        self.acked = true;
        self.part = PARTS;
    }
    pub fn matches(&self, data: &[u8; PALETTE_BYTES]) -> bool {
        self.data.as_ref() == Some(data)
    }
    /// Keep a generation stable through its ACK; the caller retains latest desired bytes.
    #[cfg(test)]
    pub fn offer(&mut self, data: [u8; PALETTE_BYTES]) {
        self.offer_frame(data, false);
    }
    pub fn offer_frame(&mut self, data: [u8; PALETTE_BYTES], immediate: bool) {
        if self.confirmed() && !self.matches(&data) {
            self.update(data);
            self.immediate = immediate;
        }
    }
    pub fn ready_to_display(&self) -> bool {
        self.acked && self.data.is_some()
    }
    pub fn confirmed(&self) -> bool {
        self.acked
    }
    pub fn update(&mut self, data: [u8; PALETTE_BYTES]) {
        if self.data == Some(data) {
            return;
        }
        self.immediate = false;
        self.generation = self.generation.wrapping_add(1);
        // A delta can only be based on a fully acknowledged generation.
        self.changed = 15;
        if self.delta && self.acked {
            if let Some(old) = &self.data {
                self.changed = 0;
                for (i, (a, b)) in old
                    .chunks_exact(PART_BYTES)
                    .zip(data.chunks_exact(PART_BYTES))
                    .enumerate()
                {
                    if a != b {
                        self.changed |= 1 << i;
                    }
                }
            }
        }
        self.data = Some(data);
        self.part = self.changed.trailing_zeros() as u8;
        self.acked = false;
        self.retries = 0;
    }
    pub fn next(&mut self, now: u32) -> Option<(u16, u8, [u8; PART_BYTES])> {
        let data = self.data.as_ref()?;
        if self.acked {
            return None;
        }
        if self.part == PARTS {
            let wait = (300u32 << self.retries.min(3))
                .min(2000)
                .max(self.retry_floor);
            if now.wrapping_sub(self.sent_at) < wait {
                return None;
            }
            if self.changed != 15 {
                // A restart, lost part or lost ACK can invalidate the baseline.
                self.changed = 15;
                self.generation = self.generation.wrapping_add(1);
            }
            self.part = 0;
            self.retries = self.retries.saturating_add(1);
        }
        let part = self.part;
        self.part += 1;
        while self.part < PARTS && self.changed & (1 << self.part) == 0 {
            self.part += 1;
        }
        if self.part == PARTS {
            self.sent_at = now;
        }
        let mut chunk = [0; PART_BYTES];
        let offset = part as usize * PART_BYTES;
        chunk.copy_from_slice(&data[offset..offset + PART_BYTES]);
        let wire = if self.changed == 15 {
            part
        } else {
            0x80 | self.changed << 2 | part
        };
        // Bit 6 is reserved in both full and differential part identifiers.
        Some((
            self.generation,
            wire | (u8::from(self.immediate) << 6),
            chunk,
        ))
    }
    pub fn acknowledge(&mut self, generation: u16, hash: u32) -> bool {
        if generation != self.generation || self.data.is_none() {
            return false;
        }
        if self
            .data
            .as_ref()
            .is_some_and(|data| checksum(data) == hash)
        {
            self.acked = true;
            true
        } else {
            self.generation = self.generation.wrapping_add(1);
            self.changed = 15;
            self.part = 0;
            self.acked = false;
            self.retries = 0;
            false
        }
    }
}

/// Assemble any order of four parts and commit only complete generations.
/// Duplicate complete parts acknowledge again without reapplying the palette.
pub struct PaletteRx {
    generation: Option<u16>,
    mask: u8,
    delta: bool,
    immediate: bool,
    expected: u8,
    data: [u8; PALETTE_BYTES],
    committed: bool,
}
pub struct ReceivedPalette {
    pub immediate: bool,
    pub apply: Option<[u8; PALETTE_BYTES]>,
    pub ack: Option<(u16, u32)>,
}
impl PaletteRx {
    pub const fn new() -> Self {
        Self {
            generation: None,
            mask: 0,
            delta: false,
            immediate: false,
            expected: 15,
            data: [0; PALETTE_BYTES],
            committed: false,
        }
    }
    pub fn enable_delta(&mut self, enabled: bool) {
        self.delta = enabled;
    }
    pub fn receive(
        &mut self,
        generation: u16,
        part: u8,
        data: [u8; PART_BYTES],
    ) -> ReceivedPalette {
        let empty = ReceivedPalette {
            immediate: false,
            apply: None,
            ack: None,
        };
        let immediate = part & 0x40 != 0;
        let part = part & !0x40;
        let (part, expected) = if part < PARTS {
            (part, 15)
        } else if self.delta && part & 0xc0 == 0x80 {
            let expected = (part >> 2) & 15;
            let index = part & 3;
            if expected == 15 || expected & (1 << index) == 0 {
                return empty;
            }
            (index, expected)
        } else {
            return empty;
        };
        if let Some(current) = self.generation {
            if generation != current {
                if generation.wrapping_sub(current) as i16 <= 0 {
                    return empty;
                }
                if expected != 15 && (!self.committed || generation != current.wrapping_add(1)) {
                    return empty;
                }
                self.expected = expected;
                self.mask = 0;
                self.committed = false;
                self.generation = Some(generation);
            }
        } else {
            if expected != 15 {
                return empty;
            }
            self.generation = Some(generation);
        }
        if self.mask == 0 {
            self.immediate = immediate;
        }
        if self.expected != expected || immediate != self.immediate {
            return empty;
        }
        if !self.committed {
            let offset = part as usize * PART_BYTES;
            self.data[offset..offset + PART_BYTES].copy_from_slice(&data);
            self.mask |= 1 << part;
        }
        if self.mask != self.expected {
            return empty;
        }
        let apply = if self.committed {
            None
        } else {
            self.committed = true;
            Some(self.data)
        };
        ReceivedPalette {
            immediate,
            apply,
            ack: Some((generation, checksum(&self.data))),
        }
    }
}

/// Capture rotary holds independently of physical matrix bits. All u8 encoder
/// IDs are supported; no release is invented for a press never received.
#[derive(Clone, Copy)]
pub struct EncoderHolds {
    cw: [u32; 8],
    ccw: [u32; 8],
}
impl EncoderHolds {
    pub const fn new() -> Self {
        Self {
            cw: [0; 8],
            ccw: [0; 8],
        }
    }
    pub fn update(&mut self, id: u8, clockwise: bool, pressed: bool) {
        let word = id as usize / 32;
        let bit = 1u32 << (id % 32);
        let data = if clockwise {
            &mut self.cw
        } else {
            &mut self.ccw
        };
        if pressed {
            data[word] |= bit
        } else {
            data[word] &= !bit
        }
    }
    pub fn take_release(&mut self) -> Option<(u8, bool)> {
        for (clockwise, words) in [(true, &mut self.cw), (false, &mut self.ccw)] {
            for (index, word) in words.iter_mut().enumerate() {
                if *word != 0 {
                    let bit = word.trailing_zeros();
                    *word &= !(1 << bit);
                    return Some(((index * 32 + bit as usize) as u8, clockwise));
                }
            }
        }
        None
    }
}

/// Keep newer local input activity when a delayed central heartbeat arrives.
pub fn merge_activity(
    local_now: u32,
    current: u32,
    central_now: u32,
    central_activity: u32,
) -> u32 {
    let remote_age = central_now.wrapping_sub(central_activity);
    if remote_age < local_now.wrapping_sub(current) {
        local_now.wrapping_sub(remote_age)
    } else {
        current
    }
}

/// Current physical holds plus one recent completed offline tap. Never queues text/history.
pub struct ReconnectKeys {
    held: u64,
    online: bool,
    candidate: Option<(u8, u32)>,
    tap: Option<(u8, u32)>,
    ambiguous: bool,
    last: u32,
}
impl ReconnectKeys {
    pub const fn new() -> Self {
        Self {
            held: 0,
            online: false,
            candidate: None,
            tap: None,
            ambiguous: false,
            last: 0,
        }
    }
    pub fn key(&mut self, row: u8, col: u8, pressed: bool, now: u32) {
        if row >= 10 || col >= 6 {
            return;
        }
        let id = row * 6 + col;
        let bit = 1u64 << id;
        let was = self.held & bit != 0;
        let previous = self.held;
        if pressed {
            self.held |= bit;
        } else {
            self.held &= !bit;
        }
        if self.online || was == pressed {
            return;
        }
        if previous == 0 && now.wrapping_sub(self.last) > 2000 {
            self.ambiguous = false;
            self.tap = None;
            self.candidate = None;
        }
        self.last = now;
        if pressed {
            if previous != 0 || self.tap.is_some() || self.candidate.is_some() {
                self.ambiguous = true;
            }
            self.candidate = Some((id, now));
        } else if let Some((key, at)) = self.candidate {
            if key == id {
                if now.wrapping_sub(at) <= 500 && !self.ambiguous && self.held == 0 {
                    self.tap = Some((id, now));
                }
                self.candidate = None;
            }
        }
    }
    /// Any encoder movement makes an offline lone-key replay ambiguous.
    pub fn encoder(&mut self, now: u32) {
        if !self.online {
            self.last = now;
            self.ambiguous = true;
            self.candidate = None;
            self.tap = None;
        }
    }
    pub fn offline(&mut self) {
        if self.online {
            self.candidate = None;
            self.tap = None;
            self.ambiguous = false;
        }
        self.online = false;
    }
    pub fn connect(&mut self, now: u32) -> (u64, Option<u8>) {
        self.online = true;
        self.candidate = None;
        let tap = self
            .tap
            .take()
            .filter(|(_, at)| now.wrapping_sub(*at) <= 2000 && self.held == 0 && !self.ambiguous)
            .map(|(id, _)| id);
        (self.held, tap)
    }
}
/// Metadata can slow down only after a quiet burst; key forwarding is independent.
pub fn metadata_period_ms(now: u32, activity: u32, menu: bool) -> u32 {
    if menu || now.wrapping_sub(activity) < 5000 {
        1000
    } else {
        5000
    }
}

/// Hello must arrive promptly, before any newer online press, and negotiate the gate.
pub fn wake_tap_allowed(at: u32, now: u32, revision: u32, current: u32, capable: bool) -> bool {
    capable && now.wrapping_sub(at) <= 500 && revision == current
}

/// A local LED sleep suppresses animation traffic, not the acknowledged baseline.
pub fn palette_visible(
    now: u32,
    activity: u32,
    brightness: u8,
    power: u8,
    timeout: u8,
    usb: bool,
    menu: bool,
) -> bool {
    if brightness == 0 {
        return false;
    }
    if menu {
        return true;
    }
    let limit = match timeout {
        1 => 20000,
        2 => 300000,
        3 => u32::MAX,
        _ => {
            if power == 1 {
                20000
            } else if power == 0 && !usb {
                60000
            } else {
                u32::MAX
            }
        }
    };
    limit == u32::MAX || now.wrapping_sub(activity) < limit
}
pub fn palette_retry_floor(power: u8, visible: bool) -> u32 {
    if !visible {
        2000
    } else if power == 1 {
        600
    } else {
        300
    }
}
/// Only values visible on the selected RIGHT page invalidate its periodic snapshot.
pub fn stats_visible_key(
    page: u8,
    award: u8,
    value: u32,
    fields: [u32; 14],
    fingers: [u32; 10],
) -> [u32; 13] {
    let mut key = [0; 13];
    key[0] = page as u32;
    key[1] = award as u32;
    key[2] = value;
    match page {
        0 => key[3] = fields[6],
        1 => key[3..8].copy_from_slice(&[fields[0], fields[1], fields[2], fields[7], fields[8]]),
        2 => key[3..7].copy_from_slice(&[fields[3], fields[4], fields[5], fields[6]]),
        3 => key[3] = fields[3],
        4 => key[3..5].copy_from_slice(&fields[9..11]),
        5 => key[3..5].copy_from_slice(&fields[11..13]),
        6 => key[3] = fields[13],
        7 => key[3..13].copy_from_slice(&fingers),
        _ => {}
    }
    key
}

// Each control session owns one outstanding initial snapshot. The challenge
// changes on every retry. A late echo cannot confirm another session.
#[derive(Default)]
pub struct UiSync {
    first: Option<u64>,
    sent: u64,
    token: u32,
    ready: bool,
}
impl UiSync {
    pub fn due(&self, now: u64) -> bool {
        !self.ready && self.first.is_some() && now.wrapping_sub(self.sent) >= 200
    }
    pub fn sent(&mut self, now: u64, token: u32) {
        self.first.get_or_insert(now);
        self.sent = now;
        self.token = token;
    }
    pub fn accept(&mut self, now: u64, token: u32) -> Option<(Option<u16>, u16)> {
        let start = self.first?;
        let elapsed = now.wrapping_sub(self.sent);
        if token == 0 || token != self.token || elapsed > 2000 {
            return None;
        }
        self.token = 0;
        let latency = (!self.ready).then(|| now.wrapping_sub(start).min(65534) as u16);
        self.ready = true;
        Some((latency, elapsed.max(1) as u16))
    }
    pub fn request(&self, now: u64) -> bool {
        self.first.is_none() || self.due(now)
    }
}

pub fn live_delay(normal: u64, remaining: u32) -> u64 {
    if remaining == 0 {
        normal
    } else {
        normal.min(remaining.into())
    }
}
pub fn stats_period(page: u8, live: bool, active: bool) -> u64 {
    if !active {
        500
    } else if page == 0 && live {
        250
    } else {
        100
    }
}

/// Failed UI writes are coalesced by class. A successful WPM write
/// cannot cancel repair of a different (e.g. power) setting.
#[derive(Default)]
pub struct UiRetry {
    due: u64,
    pending: u8,
    retrying: u8,
    second: u8,
}
impl UiRetry {
    pub fn deadline(&self) -> Option<u64> {
        (self.pending != 0).then_some(self.due)
    }
    pub fn take_due(&mut self, now: u64) -> u8 {
        if self.pending == 0 || (now.wrapping_sub(self.due) as i64) < 0 {
            return 0;
        }
        let bits = core::mem::take(&mut self.pending);
        self.retrying |= bits;
        bits
    }
    pub fn sent(&mut self, bit: u8, ok: bool, now: u64) {
        if ok || (self.retrying & self.second & bit) != 0 {
            self.pending &= !bit;
            self.second &= !bit;
        } else {
            self.second |= self.retrying & bit;
            let delay = if self.second & bit == 0 { 10 } else { 20 };
            if self.pending == 0 || (self.due.wrapping_sub(now) as i64) > delay {
                self.due = now.wrapping_add(delay as u64);
            }
            self.pending |= bit;
        }
        self.retrying &= !bit;
    }
}

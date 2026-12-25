//! Bounded, transport-independent state for the Panda split extension.
//! Legacy peers keep their original packets; extensions are sent after Hello.
pub const BASE_CAPABILITIES: u8 = 0x0f;
pub const STATS_CAPABILITY: u8 = 0x10;
pub const LIGHTING_CAPABILITY: u8 = 0x20;
pub const CAPABILITIES: u8 = BASE_CAPABILITIES | STATS_CAPABILITY | LIGHTING_CAPABILITY;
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
    acked: bool,
    sent_at: u32,
    retries: u8,
}
impl PaletteTx {
    pub const fn new() -> Self {
        Self {
            generation: 0,
            data: None,
            part: PARTS,
            acked: true,
            sent_at: 0,
            retries: 0,
        }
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
    pub fn offer(&mut self, data: [u8; PALETTE_BYTES]) {
        if self.confirmed() {
            self.update(data);
        }
    }
    pub fn confirmed(&self) -> bool {
        self.acked
    }
    pub fn update(&mut self, data: [u8; PALETTE_BYTES]) {
        if self.data == Some(data) {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.data = Some(data);
        self.part = 0;
        self.acked = false;
        self.retries = 0;
    }
    pub fn next(&mut self, now: u32) -> Option<(u16, u8, [u8; PART_BYTES])> {
        let data = self.data.as_ref()?;
        if self.acked {
            return None;
        }
        if self.part == PARTS {
            let wait = (300u32 << self.retries.min(3)).min(2000);
            if now.wrapping_sub(self.sent_at) < wait {
                return None;
            }
            self.part = 0;
            self.retries = self.retries.saturating_add(1);
        }
        let part = self.part;
        self.part += 1;
        if self.part == PARTS {
            self.sent_at = now;
        }
        let mut chunk = [0; PART_BYTES];
        let offset = part as usize * PART_BYTES;
        chunk.copy_from_slice(&data[offset..offset + PART_BYTES]);
        Some((self.generation, part, chunk))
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
    data: [u8; PALETTE_BYTES],
    committed: bool,
}
pub struct ReceivedPalette {
    pub apply: Option<[u8; PALETTE_BYTES]>,
    pub ack: Option<(u16, u32)>,
}
impl PaletteRx {
    pub const fn new() -> Self {
        Self {
            generation: None,
            mask: 0,
            data: [0; PALETTE_BYTES],
            committed: false,
        }
    }
    pub fn receive(
        &mut self,
        generation: u16,
        part: u8,
        data: [u8; PART_BYTES],
    ) -> ReceivedPalette {
        let empty = ReceivedPalette {
            apply: None,
            ack: None,
        };
        if part >= PARTS {
            return empty;
        }
        if let Some(current) = self.generation {
            if generation != current {
                if generation.wrapping_sub(current) as i16 <= 0 {
                    return empty;
                }
                self.mask = 0;
                self.committed = false;
                self.generation = Some(generation);
            }
        } else {
            self.generation = Some(generation);
        }
        if !self.committed {
            let offset = part as usize * PART_BYTES;
            self.data[offset..offset + PART_BYTES].copy_from_slice(&data);
            self.mask |= 1 << part;
        }
        if self.mask != 15 {
            return empty;
        }
        let apply = if self.committed {
            None
        } else {
            self.committed = true;
            Some(self.data)
        };
        ReceivedPalette {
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

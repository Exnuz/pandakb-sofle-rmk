//! Power-loss-tolerant records stored in two independent 4096-byte pages.
pub const PAYLOAD: usize = 4038;
pub const PAGE: usize = 4096;
pub fn crc(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in bytes {
        c ^= *b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb88320u32 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}
pub fn newer(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000_0000
}

// Only call after a verified commit. BC can encode modes 10..16 as 8
// without changing RAM. A subsequent B0 must still save the live modes.
pub fn committed_rgb_revision(written: u32, live: u32, legacy: bool) -> Option<u32> {
    (!legacy && written == live).then_some(written)
}

// PC04 header and the 4038-byte core stay backward readable. The old writer
// left these 38 bytes erased; new records use a separately CRC-protected tail.
pub const LIGHTING_TAIL_START: usize = 16 + PAYLOAD;
pub const LIGHTING_TAIL_DATA: usize = 34;
/// PC04 packs display/input preferences into the same tail as the RGB
/// profiles. A host RGB save must not commit unrelated live preferences.
pub fn retain_system_settings(rgb: &mut [u8; 34], saved: &[u8; 34]) {
    // v2 marker combines the profile, LED timeout and switch debounce.
    const V2: u8 = 0xad;
    rgb[30] = V2 + (rgb[30] - V2) % 20 + (saved[30] - V2) / 20 * 20;
    // The highest bit in the fifth profile brightness is mouse acceleration.
    rgb[26] = (rgb[26] & 127) | (saved[26] & 128);
    rgb[31..].copy_from_slice(&saved[31..]);
}
pub const LIGHTING_TAIL_BYTES: usize = PAGE - 4 - LIGHTING_TAIL_START;
const _: () = core::assert!(LIGHTING_TAIL_BYTES == LIGHTING_TAIL_DATA + 4);
pub const LEGACY_LIGHTING: Format = Format::new(*b"PC04", PAYLOAD);
pub const LIGHTING: Format = Format {
    magic: *b"PC04",
    payload: PAYLOAD,
    lighting_tail: true,
};

pub fn lighting_tail(buf: &[u8; PAGE]) -> Option<&[u8; LIGHTING_TAIL_DATA]> {
    let tail = &buf[LIGHTING_TAIL_START..PAGE - 4];
    let data: &[u8; LIGHTING_TAIL_DATA] = tail[..LIGHTING_TAIL_DATA].try_into().unwrap();
    ((0xa8..=0xfc).contains(&data[30])
        && crc(data) == u32::from_le_bytes(tail[LIGHTING_TAIL_DATA..].try_into().unwrap()))
    .then_some(data)
}
pub fn seal_lighting_tail(buf: &mut [u8; PAGE], data: &[u8; LIGHTING_TAIL_DATA]) {
    let tail = &mut buf[LIGHTING_TAIL_START..PAGE - 4];
    tail[..LIGHTING_TAIL_DATA].copy_from_slice(data);
    tail[LIGHTING_TAIL_DATA..].copy_from_slice(&crc(data).to_le_bytes());
}

#[derive(Clone, Copy)]
pub struct Format {
    magic: [u8; 4],
    payload: usize,
    lighting_tail: bool,
}

impl Format {
    pub const fn new(magic: [u8; 4], payload: usize) -> Self {
        core::assert!(payload <= PAGE - 20);
        Self {
            magic,
            payload,
            lighting_tail: false,
        }
    }

    fn body_end(self) -> usize {
        if self.lighting_tail {
            PAGE - 4
        } else {
            (16 + self.payload).next_multiple_of(4)
        }
    }

    fn checksum(self, buf: &[u8; PAGE]) -> u32 {
        let mut c = !0u32;
        for b in buf[4..12].iter().chain(&buf[16..16 + self.payload]) {
            c ^= *b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xedb88320u32 & 0u32.wrapping_sub(c & 1));
            }
        }
        !c
    }

    fn seal(self, buf: &mut [u8; PAGE], sequence: u32) {
        buf[..4].copy_from_slice(&self.magic);
        buf[4..8].copy_from_slice(&sequence.to_le_bytes());
        buf[8..12].copy_from_slice(&(self.payload as u32).to_le_bytes());
        let sum = self.checksum(buf);
        buf[12..16].copy_from_slice(&sum.to_le_bytes());
        buf[PAGE - 4..].fill(0);
    }

    pub fn valid(self, buf: &[u8; PAGE]) -> Option<u32> {
        if buf[..4] != self.magic
            || buf[8..12] != (self.payload as u32).to_le_bytes()
            || buf[PAGE - 4..] != [0; 4]
            || u32::from_le_bytes(buf[12..16].try_into().unwrap()) != self.checksum(buf)
            || self.lighting_tail
                && !buf[LIGHTING_TAIL_START..PAGE - 4].iter().all(|v| *v == 255)
                && lighting_tail(buf).is_none()
        {
            return None;
        }
        Some(u32::from_le_bytes(buf[4..8].try_into().unwrap()))
    }

    pub fn latest<'a>(self, a: &'a [u8; PAGE], b: &'a [u8; PAGE]) -> Option<&'a [u8; PAGE]> {
        match (self.valid(a), self.valid(b)) {
            (Some(x), Some(y)) if newer(y, x) => Some(b),
            (Some(_), _) => Some(a),
            (None, Some(_)) => Some(b),
            _ => None,
        }
    }

    #[cfg(feature = "storage")]
    pub async fn commit<F: embedded_storage_async::nor_flash::NorFlash>(
        self,
        f: &mut F,
        base: u32,
        old: &mut [u8; PAGE],
        buf: &mut [u8; PAGE],
        snapshot: impl FnOnce(&mut [u8; PAGE]),
    ) -> bool {
        self.commit_checked(f, base, old, buf, |page| {
            snapshot(page);
            true
        })
        .await
    }
    #[cfg(feature = "storage")]
    pub async fn commit_checked<F: embedded_storage_async::nor_flash::NorFlash>(
        self,
        f: &mut F,
        base: u32,
        old: &mut [u8; PAGE],
        buf: &mut [u8; PAGE],
        snapshot: impl FnOnce(&mut [u8; PAGE]) -> bool,
    ) -> bool {
        if f.read(base, old).await.is_err() || f.read(base + PAGE as u32, buf).await.is_err() {
            return false;
        }
        let (a, b) = (self.valid(old), self.valid(buf));
        let (target, sequence) = match (a, b) {
            (Some(x), Some(y)) if newer(y, x) => (base, y.wrapping_add(1)),
            (Some(x), _) => (base + PAGE as u32, x.wrapping_add(1)),
            (None, Some(y)) => (base, y.wrapping_add(1)),
            _ => (base, 1),
        };
        if target == base && b.is_some() {
            *old = *buf;
        }
        buf.fill(255);
        if !snapshot(buf) {
            return false;
        }
        self.seal(buf, sequence);
        if (a.is_some() || b.is_some()) && old[16..self.body_end()] == buf[16..self.body_end()] {
            return true;
        }
        let body_end = self.body_end();
        if f.erase(target, target + PAGE as u32).await.is_err()
            || f.write(target, &buf[..body_end]).await.is_err()
            || f.write(target + (PAGE - 4) as u32, &buf[PAGE - 4..])
                .await
                .is_err()
            || f.read(target, old).await.is_err()
        {
            return false;
        }
        self.valid(old) == Some(sequence) && old == buf
    }
}

// PC04 LED flags have four defined bits. Use the high nibbles of the
// first 64 entries for an atomic settings extension inside the core CRC.
// No offsets, page sizes, commit markers or erase regions change.
pub const FLAGS_START: usize = 16 + 2 * 1728;
pub const EXTRA_BYTES: usize = 28;
pub fn pack_extra(page: &mut [u8; PAGE], extra: &[u8; EXTRA_BYTES]) {
    for (pair, byte) in page[FLAGS_START..FLAGS_START + 64]
        .chunks_exact_mut(2)
        .zip(b"CFG1".iter().chain(extra))
    {
        pair[0] = (pair[0] & 15) | (byte << 4);
        pair[1] = (pair[1] & 15) | (byte & 240);
    }
}
// Continue after CFG1, still inside the checked core. Old readers mask the high nibble.
pub fn pack_display(page: &mut [u8; PAGE], value: u16) {
    for (i, flag) in page[FLAGS_START + 64..FLAGS_START + 68]
        .iter_mut()
        .enumerate()
    {
        *flag = (*flag & 15) | (((value | 0x9000) >> (4 * i)) as u8) << 4;
    }
}
pub fn unpack_display(page: &[u8; PAGE]) -> u16 {
    let mut bits = 0u16;
    for (i, flag) in page[FLAGS_START + 64..FLAGS_START + 68].iter().enumerate() {
        bits |= u16::from(flag >> 4) << (4 * i);
    }
    if bits >> 12 == 9 { bits & 4095 } else { 0 }
}
// Private LEFT menu preference. The low nibbles remain LED flags.
pub fn pack_language(page: &mut [u8; PAGE], russian: bool) {
    for (i, code) in [0xa0, 0x60, 0xc0, if russian { 0x10 } else { 0 }].iter().enumerate() {
        let flag = &mut page[FLAGS_START + 68 + i];
        *flag = (*flag & 15) | *code;
    }
}
pub fn russian(page: &[u8; PAGE]) -> bool {
    [0xa0, 0x60, 0xc0, 0x10].iter().enumerate()
        .all(|(i, v)| page[FLAGS_START + 68 + i] & 240 == *v)
}
pub fn strip_extra(page: &mut [u8; PAGE]) {
    for flag in &mut page[FLAGS_START..FLAGS_START + 72] {
        *flag &= 15;
    }
}
pub fn unpack_extra(page: &[u8; PAGE]) -> Option<[u8; EXTRA_BYTES]> {
    let get = |i: usize| (page[FLAGS_START + 2 * i] >> 4) | (page[FLAGS_START + 2 * i + 1] & 240);
    if core::array::from_fn::<_, 4, _>(get) != *b"CFG1" {
        return None;
    }
    Some(core::array::from_fn(|i| get(i + 4)))
}

use super::*;
use embedded_storage::nor_flash::{ErrorType, NorFlashError, NorFlashErrorKind};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
#[derive(Debug)]
struct Failed;
impl NorFlashError for Failed {
    fn kind(&self) -> NorFlashErrorKind {
        NorFlashErrorKind::Other
    }
}
struct Memory {
    bytes: Vec<u8>,
    writes: u8,
    erases: u8,
    fail: Option<u8>,
    fail_read_after: Option<u8>,
}
impl ErrorType for Memory {
    type Error = Failed;
}
impl ReadNorFlash for Memory {
    const READ_SIZE: usize = 1;
    async fn read(&mut self, offset: u32, out: &mut [u8]) -> Result<(), Failed> {
        if self.fail_read_after == Some(self.writes) {
            self.fail_read_after = None;
            return Err(Failed);
        }
        out.copy_from_slice(&self.bytes[offset as usize..offset as usize + out.len()]);
        Ok(())
    }
    fn capacity(&self) -> usize {
        8192
    }
}
impl NorFlash for Memory {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn erase(&mut self, start: u32, end: u32) -> Result<(), Failed> {
        assert_eq!(start % 4096, 0);
        assert_eq!(end - start, 4096);
        self.bytes[start as usize..end as usize].fill(255);
        self.erases += 1;
        Ok(())
    }
    async fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), Failed> {
        assert_eq!(offset % 4, 0);
        assert_eq!(data.len() % 4, 0);
        self.writes += 1;
        if self.fail == Some(self.writes) {
            return Err(Failed);
        }
        for (i, b) in data.iter().enumerate() {
            let old = &mut self.bytes[offset as usize + i];
            assert_eq!(*old & b, *b);
            *old = *b;
        }
        Ok(())
    }
}
fn tail_records() {
    // Exercise the real encoder, flash writer, CRC reader and decoder together.
    let mut baseline = [0; 34];
    panda_lighting::snapshot_profiles(&mut baseline);
    for marker in 0u8..=255 {
        let mut data = baseline;
        data[30] = marker;
        let mut raw = [255; 4096];
        panda_record::seal_lighting_tail(&mut raw, &data);
        assert_eq!(
            panda_record::lighting_tail(&raw).is_some(),
            (0xa8..=0xfc).contains(&marker)
        );
    }
    for packed in 0..80u8 {
        use core::sync::atomic::Ordering::Relaxed;
        assert!(panda_lighting::profile(packed % 5));
        panda_system::RGB_TIMEOUT.store(packed / 5 % 4, Relaxed);
        panda_system::DEBOUNCE.store(packed / 20, Relaxed);
        let mut data = [0; 34];
        panda_lighting::snapshot_profiles(&mut data);
        assert_eq!(data[30], 0xad + packed);
        let mut flash = Memory {
            bytes: vec![255; 8192],
            writes: 0,
            erases: 0,
            fail: None,
            fail_read_after: None,
        };
        let format = panda_record::LIGHTING;
        assert!(block_on(format.commit(
            &mut flash,
            0,
            &mut [255; 4096],
            &mut [255; 4096],
            |page| panda_record::seal_lighting_tail(page, &data)
        )));
        let page = format
            .latest(
                flash.bytes[..4096].try_into().unwrap(),
                flash.bytes[4096..].try_into().unwrap(),
            )
            .unwrap();
        assert!(panda_lighting::restore_profiles(&baseline));
        assert!(panda_lighting::restore_profiles(
            panda_record::lighting_tail(page).unwrap()
        ));
        let mut restored = [0; 34];
        panda_lighting::snapshot_profiles(&mut restored);
        assert_eq!(restored, data);
    }
    assert!(panda_lighting::restore_profiles(&baseline));
    for old in 0..80 {
        for live in 0..80 {
            let mut original = [0x80; 34];
            let mut palette = [0x33; 34];
            original[30] = 0xad + old;
            palette[30] = 0xad + live;
            panda_record::retain_system_settings(&mut palette, &original);
            assert_eq!(palette[30], 0xad + live % 20 + old / 20 * 20);
            assert_eq!(palette[26], 0xb3);
            assert_eq!(&palette[31..], &original[31..]);
            assert_eq!(palette[20], 0x33);
        }
    }
    let format = panda_record::LIGHTING;
    let legacy = panda_record::LEGACY_LIGHTING;
    let mut flash = Memory {
        bytes: vec![255; 8192],
        writes: 0,
        erases: 0,
        fail: None,
        fail_read_after: None,
    };
    let mut a = [255; 4096];
    let mut b = [255; 4096];
    let mut state = [0; 34];
    for slot in state[..30].chunks_exact_mut(6) {
        slot.copy_from_slice(&[0x33, 0x3f, 20, 0, 255, 128]);
    }
    state[30] = 0xac;
    state[31] = 16;
    state[32] = 95;
    let snapshot = |page: &mut [u8; 4096]| {
        page[16..16 + panda_record::PAYLOAD].fill(17);
        panda_record::seal_lighting_tail(page, &state);
    };
    assert!(!block_on(format.commit_checked(
        &mut flash,
        0,
        &mut a,
        &mut b,
        |_| false
    )));
    assert_eq!((flash.erases, flash.writes), (0, 0));
    assert!(block_on(
        format.commit(&mut flash, 0, &mut a, &mut b, snapshot)
    ));
    assert_eq!(
        legacy.valid(flash.bytes[..4096].try_into().unwrap()),
        Some(1),
        "Legacy firmware reads the unchanged PC04 core/header"
    );
    assert_eq!(
        panda_record::lighting_tail(flash.bytes[..4096].try_into().unwrap()),
        Some(&state)
    );
    let erases = flash.erases;
    assert!(block_on(
        format.commit(&mut flash, 0, &mut a, &mut b, snapshot)
    ));
    assert_eq!(flash.erases, erases);
    state[32] ^= 1;
    let snapshot = |page: &mut [u8; 4096]| {
        page[16..16 + panda_record::PAYLOAD].fill(17);
        panda_record::seal_lighting_tail(page, &state);
    };
    assert!(block_on(
        format.commit(&mut flash, 0, &mut a, &mut b, snapshot)
    ));
    assert_eq!(
        format.valid(flash.bytes[4096..].try_into().unwrap()),
        Some(2),
        "Tail-only system changes require a new record"
    );
    let confirmed = flash.bytes.clone();
    for offset in 0..panda_record::LIGHTING_TAIL_BYTES {
        flash.bytes.clone_from(&confirmed);
        flash.bytes[4096 + panda_record::LIGHTING_TAIL_START + offset] ^= 1;
        let old = flash.bytes[..4096].try_into().unwrap();
        let bad = flash.bytes[4096..].try_into().unwrap();
        assert!(
            format.valid(bad).is_none(),
            "Tail corruption is part of record validity"
        );
        assert_eq!(
            format.latest(old, bad),
            Some(old),
            "Corrupt newer tail must not hide the older valid profile"
        );
    }
    for cut in [1, 2] {
        flash.bytes.clone_from(&confirmed);
        flash.writes = 0;
        flash.fail = Some(cut);
        let mut changed = state;
        changed[32] ^= 2;
        assert!(!block_on(format.commit(
            &mut flash,
            0,
            &mut a,
            &mut b,
            |page| {
                page[16..16 + panda_record::PAYLOAD].fill(17);
                panda_record::seal_lighting_tail(page, &changed);
            }
        )));
        assert_eq!(
            format.valid(flash.bytes[4096..].try_into().unwrap()),
            Some(2)
        );
    }
    println!(
        "PASS PC04 extension: same4038-byte core/header, tail CRC/selection, metadata-only Save, both power-loss phases, old-reader compatibility, same8192-byte region"
    );
}
pub fn verify() {
    let lighting = panda_record::LIGHTING;
    let overrides = panda_record::Format::new(*b"PKO1", panda_override::PAYLOAD_BYTES);
    for (format, payload) in [
        (lighting, panda_record::PAYLOAD),
        (overrides, panda_override::PAYLOAD_BYTES),
    ] {
        for cut in [1, 2] {
            let mut flash = Memory {
                bytes: vec![255; 8192],
                writes: 0,
                erases: 0,
                fail: None,
                fail_read_after: None,
            };
            let mut a = [255; 4096];
            let mut b = [255; 4096];
            assert!(block_on(format.commit(
                &mut flash,
                0,
                &mut a,
                &mut b,
                |p| p[16..16 + payload].fill(17)
            )));
            assert_eq!(
                format.valid(flash.bytes[..4096].try_into().unwrap()),
                Some(1)
            );
            if payload == panda_record::PAYLOAD {
                assert_eq!(
                    &flash.bytes[..16],
                    b"PC04\x01\x00\x00\x00\xc6\x0f\x00\x00\xfc\x09\xff\x42"
                );
                assert!(
                    overrides
                        .valid(flash.bytes[..4096].try_into().unwrap())
                        .is_none()
                );
            } else {
                assert!(
                    lighting
                        .valid(flash.bytes[..4096].try_into().unwrap())
                        .is_none()
                );
            }
            flash.writes = 0;
            flash.fail = Some(cut);
            assert!(!block_on(format.commit(
                &mut flash,
                0,
                &mut a,
                &mut b,
                |p| p[16..16 + payload].fill(27)
            )));
            assert_eq!(
                format.valid(flash.bytes[..4096].try_into().unwrap()),
                Some(1),
                "Last confirmed page survives lost power before commit"
            );
            assert_eq!(format.valid(flash.bytes[4096..].try_into().unwrap()), None);
            flash.fail = None;
            assert!(block_on(format.commit(
                &mut flash,
                0,
                &mut a,
                &mut b,
                |p| p[16..16 + payload].fill(27)
            )));
            assert_eq!(
                format.valid(flash.bytes[4096..].try_into().unwrap()),
                Some(2)
            );
            let erases = flash.erases;
            assert!(block_on(format.commit(
                &mut flash,
                0,
                &mut a,
                &mut b,
                |p| p[16..16 + payload].fill(27)
            )));
            assert_eq!(flash.erases, erases, "Duplicate Save must not wear flash");
            flash.bytes[4096 + 40] ^= 1;
            assert_eq!(
                format.valid(flash.bytes[4096..].try_into().unwrap()),
                None,
                "CRC rejects corruption"
            );
        }
    }
    for format in [overrides, lighting] {
        let mut f = Memory {
            bytes: vec![255; 8192],
            writes: 0,
            erases: 0,
            fail: None,
            fail_read_after: Some(2),
        };
        let (mut a, mut b) = ([255; 4096], [255; 4096]);
        assert!(!block_on(format.commit(
            &mut f,
            0,
            &mut a,
            &mut b,
            |page| page[16] = 42
        )));
        block_on(f.read(0, &mut a)).unwrap();
        block_on(f.read(4096, &mut b)).unwrap();
        assert_eq!(format.latest(&a, &b).unwrap()[16], 42);
        assert_eq!(f.writes, 2);
        assert!(block_on(
            format.commit(&mut f, 0, &mut a, &mut b, |page| page[16] = 0)
        ));
        assert_eq!(format.latest(&a, &b).unwrap()[16], 0);
    }
    tail_records();
    atomic_settings();
    rgb_after_downgrade();
    assert!(panda_record::newer(0, u32::MAX));
    println!(
        "PASS persistence: real async dual-page commit, power loss before body/commit, read-back confirmation, duplicate Save without erase, CRC corruption and sequence wrap"
    );
}

#[test]
fn compatible_lighting_records() {
    let _fixture = crate::UI_FIXTURE.lock().unwrap();
    verify();
}

fn rgb_after_downgrade() {
    use panda_record::{LIGHTING, committed_rgb_revision, lighting_tail, seal_lighting_tail};
    let mut original = [0; 34];
    panda_lighting::snapshot_profiles(&mut original);
    let rev = u32::MAX;
    assert_eq!(committed_rgb_revision(rev, 0, false), None);
    for mode in 10..=16 {
        let mut flash = Memory {
            bytes: vec![255; 8192],
            writes: 0,
            erases: 0,
            fail: None,
            fail_read_after: None,
        };
        let (mut a, mut b) = ([255; 4096], [255; 4096]);
        panda_lighting::restore_legacy(mode, 50, 24, 255, 170);
        let mut live = [0; 34];
        panda_lighting::snapshot_profiles(&mut live);
        let mut legacy = live;
        panda_lighting::legacy_profiles(&mut legacy);
        // BC writes the modern checkpoint, then its downgrade representation.
        for state in [&live, &legacy] {
            assert!(block_on(LIGHTING.commit(&mut flash, 0, &mut a, &mut b, |page| {
                seal_lighting_tail(page, state);
            })));
        }
        let cached = committed_rgb_revision(rev, rev, true);
        assert_eq!(cached, None);
        // Explicit RGB-only save at the same live revision.
        if cached != Some(rev) {
            assert!(block_on(LIGHTING.commit(&mut flash, 0, &mut a, &mut b, |page| {
                seal_lighting_tail(page, &live);
            })));
        }
        assert_eq!(committed_rgb_revision(rev, rev, false), Some(rev));
        block_on(flash.read(0, &mut a)).unwrap();
        block_on(flash.read(4096, &mut b)).unwrap();
        let latest = LIGHTING.latest(&a, &b).unwrap();
        assert!(panda_lighting::restore_profiles(lighting_tail(latest).unwrap()));
        assert_eq!(panda_lighting::export_slots()[0], mode);
    }
    assert!(panda_lighting::restore_profiles(&original));
}

fn atomic_settings() {
    use panda_record::{FLAGS_START, LIGHTING, pack_extra, unpack_extra};
    let mut flash = Memory {
        bytes: vec![255; 8192],
        writes: 0,
        erases: 0,
        fail: None,
        fail_read_after: None,
    };
    let (mut a, mut b) = ([255; 4096], [255; 4096]);
    let write = |f: &mut Memory, a: &mut [u8; 4096], b: &mut [u8; 4096], n: u8| {
        block_on(LIGHTING.commit(f, 0, a, b, |page| {
            page[16] = n;
            for (index, v) in page[FLAGS_START..FLAGS_START + 576].iter_mut().enumerate() {
                *v = index as u8 & 15;
            }
            if n != 0 {
                pack_extra(page, &[n; 28]);
                panda_record::pack_display(page, 0x800 | u16::from(n));
                panda_record::pack_language(page, n == 0xab);
            }
        }))
    };
    assert!(write(&mut flash, &mut a, &mut b, 0));
    assert_eq!(unpack_extra(&b), None);
    assert_eq!(panda_record::unpack_display(&b),0);
    assert!(write(&mut flash, &mut a, &mut b, 0xab));
    for failure in [1, 2, 0] {
        flash.fail = Some(flash.writes + failure);
        assert_eq!(write(&mut flash, &mut a, &mut b, 0xcd), failure == 0);
        let page = LIGHTING
            .latest(
                flash.bytes[..4096].try_into().unwrap(),
                flash.bytes[4096..].try_into().unwrap(),
            )
            .unwrap();
        assert_eq!(page[16], if failure == 0 { 0xcd } else { 0xab });
        assert_eq!(unpack_extra(page), Some([page[16]; 28]));
        assert_eq!(panda_record::russian(page), failure != 0);
        assert_eq!(panda_record::unpack_display(page), 0x800 | u16::from(page[16]));
        for (index, v) in page[FLAGS_START..FLAGS_START + 576].iter().enumerate() {
            assert_eq!(v & 15, index as u8 & 15);
        }
    }
    flash.fail = None;
    assert!(block_on(LIGHTING.commit(
        &mut flash,
        0,
        &mut a,
        &mut b,
        |page| {
            for (index, v) in page[FLAGS_START..FLAGS_START + 576].iter_mut().enumerate() {
                *v = index as u8 & 15;
            }
            pack_extra(page, &[0x5a; 28]);
            panda_record::pack_display(page,0xab0);
            crate::panda_record::strip_extra(page);
        }
    )));
    assert_eq!(unpack_extra(&b), None);
    assert_eq!(panda_record::unpack_display(&b),0);
    for (index, v) in b[FLAGS_START..FLAGS_START + 576].iter().enumerate() {
        assert_eq!(*v, index as u8 & 15);
    }
}

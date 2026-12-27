//! Append journal in an explicitly reserved application-tail partition.
//! Commit marker is last; recycling a page never erases the latest valid copy.
use crate::panda_stats_model::Progress;
pub const BASE: u32 = 0xDC000;
pub const PAGE: usize = 4096;
pub const PAGES: usize = 4;
pub const RECORD: usize = 128;
pub const PER_PAGE: usize = PAGE / RECORD;
pub const SLOTS: usize = PER_PAGE * PAGES;
const BODY: usize = 124;
const _: () = core::assert!(BASE as usize + PAGES * PAGE == 0xE0000);
#[repr(align(4))]
struct Buffer([u8; RECORD]);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Located {
    pub slot: usize,
    pub sequence: u32,
    pub progress: Progress,
}
fn checksum(data: &[u8; RECORD]) -> u32 {
    let end = match data[29] {
        1 => 36,
        2 => 44,
        3 => 60,
        4 => 72,
        _ => BODY,
    };
    let mut covered = [0; BODY - 8];
    covered[..8].copy_from_slice(&data[4..12]);
    covered[8..end - 8].copy_from_slice(&data[16..end]);
    crate::panda_record::crc(&covered[..end - 8])
}
pub fn encode(progress: Progress, sequence: u32) -> [u8; RECORD] {
    let mut data = [255; RECORD];
    data[..4].copy_from_slice(b"PKS1");
    data[4..8].copy_from_slice(&sequence.to_le_bytes());
    data[8..12].copy_from_slice(&108u32.to_le_bytes());
    data[16..20].copy_from_slice(&progress.total.to_le_bytes());
    data[20..24].copy_from_slice(&progress.lifetime_secs.to_le_bytes());
    data[24..26].copy_from_slice(&progress.best.to_le_bytes());
    data[26..28].copy_from_slice(&progress.achievements.to_le_bytes());
    data[28] = progress.page.min(7);
    data[29..32].copy_from_slice(&[5, progress.gesture_rate.min(3), 0]);
    data[36..40].copy_from_slice(&progress.left_keys.to_le_bytes());
    data[40..44].copy_from_slice(&progress.right_keys.to_le_bytes());
    data[32..36].copy_from_slice(&progress.physical.to_le_bytes());
    data[44..60].copy_from_slice(&progress.options);
    data[60..71].copy_from_slice(&progress.link);
    for (d, buf) in progress.days.iter().zip(data[72..124].chunks_exact_mut(13)) {
        d.encode(buf);
    }
    let crc = checksum(&data);
    data[12..16].copy_from_slice(&crc.to_le_bytes());
    data[RECORD - 4..].fill(0);
    data
}
pub fn decode(data: &[u8; RECORD]) -> Option<(u32, Progress)> {
    let legacy = data[29] == 1;
    if data[..4] != *b"PKS1"
        || data[8..12]
            != (match data[29] {
                1 => 20u32,
                2 => 28,
                3 => 44,
                4 => 56,
                5 => 108,
                _ => return None,
            })
            .to_le_bytes()
        || data[RECORD - 4..] != [0; 4]
        || data[28]
            > match data[29] {
                1 => 3,
                2 => 6,
                _ => 7,
            }
        || data[30] > if legacy { 0 } else { 3 }
        || data[31] != 0
        || u32::from_le_bytes(data[12..16].try_into().unwrap()) != checksum(data)
    {
        return None;
    }
    Some((
        u32::from_le_bytes(data[4..8].try_into().unwrap()),
        Progress {
            days: if data[29] == 5 {
                core::array::from_fn(|i| {
                    crate::panda_stats_model::Day::decode(&data[72 + i * 13..])
                })
            } else {
                Default::default()
            },
            link: if data[29] >= 4 {
                data[60..71].try_into().unwrap()
            } else {
                [0; 11]
            },
            options: if data[29] >= 3 {
                data[44..60].try_into().unwrap()
            } else {
                [0; 16]
            },
            physical: u32::from_le_bytes(data[32..36].try_into().unwrap()),
            total: u32::from_le_bytes(data[16..20].try_into().unwrap()),
            lifetime_secs: u32::from_le_bytes(data[20..24].try_into().unwrap()),
            best: u16::from_le_bytes(data[24..26].try_into().unwrap()),
            achievements: u16::from_le_bytes(data[26..28].try_into().unwrap()),
            page: data[28],
            gesture_rate: data[30],
            left_keys: if legacy {
                0
            } else {
                u32::from_le_bytes(data[36..40].try_into().unwrap())
            },
            right_keys: if legacy {
                0
            } else {
                u32::from_le_bytes(data[40..44].try_into().unwrap())
            },
        },
    ))
}
#[cfg(feature = "storage")]
pub async fn scan<F: embedded_storage_async::nor_flash::ReadNorFlash>(
    flash: &mut F,
) -> Result<Option<Located>, F::Error> {
    let mut buffer = Buffer([255; RECORD]);
    let mut latest: Option<Located> = None;
    for slot in 0..SLOTS {
        flash
            .read(BASE + (slot * RECORD) as u32, &mut buffer.0)
            .await?;
        if let Some((sequence, progress)) = decode(&buffer.0) {
            if latest.is_none_or(|old| crate::panda_record::newer(sequence, old.sequence)) {
                latest = Some(Located {
                    slot,
                    sequence,
                    progress,
                });
            }
        }
    }
    Ok(latest)
}
#[cfg(feature = "storage")]
pub async fn append<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    progress: Progress,
) -> Result<bool, F::Error> {
    // Rescan even after a failed write: an error can be reported after a commit
    // reached flash, so retrying a cached sequence would create ambiguous ties.
    let mut cursor = None;
    append_cached(flash, progress, &mut cursor).await
}

/// A single storage worker owns the cursor. Remove it before any write, so
/// interrupted or uncertain commits always force a fresh scan on retry.
#[cfg(feature = "storage")]
pub(crate) async fn append_cached<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    progress: Progress,
    cursor: &mut Option<Located>,
) -> Result<bool, F::Error> {
    append_tracked(flash, progress, cursor, &mut false).await
}

#[cfg(feature = "storage")]
pub(crate) async fn append_tracked<F: embedded_storage_async::nor_flash::NorFlash>(
    flash: &mut F,
    progress: Progress,
    cursor: &mut Option<Located>,
    wrote: &mut bool,
) -> Result<bool, F::Error> {
    *wrote = false;
    let latest = match cursor.take() {
        Some(last) => Some(last),
        None => scan(flash).await?,
    };
    if latest.is_some_and(|last| last.progress == progress) {
        *cursor = latest;
        return Ok(true);
    }
    let mut slot = latest.map_or(0, |last| (last.slot + 1) % SLOTS);
    let mut buffer = Buffer([255; RECORD]);
    for _ in 0..SLOTS {
        if slot % PER_PAGE == 0 {
            // The next page is distinct from the newest committed page.
            core::assert!(latest.is_none_or(|last| last.slot / PER_PAGE != slot / PER_PAGE));
            let page = BASE + (slot / PER_PAGE * PAGE) as u32;
            flash.erase(page, page + PAGE as u32).await?;
            break;
        }
        flash
            .read(BASE + (slot * RECORD) as u32, &mut buffer.0)
            .await?;
        if buffer.0.iter().all(|byte| *byte == 255) {
            break;
        }
        slot = (slot + 1) % SLOTS;
    }
    let sequence = latest.map_or(1, |last| last.sequence.wrapping_add(1));
    buffer.0 = encode(progress, sequence);
    let address = BASE + (slot * RECORD) as u32;
    flash.write(address, &buffer.0[..BODY]).await?;
    flash
        .write(address + (RECORD - 4) as u32, &buffer.0[RECORD - 4..])
        .await?;
    let mut verify = Buffer([255; RECORD]);
    flash.read(address, &mut verify.0).await?;
    if decode(&verify.0) != Some((sequence, progress)) {
        return Ok(false);
    }
    *wrote = true;
    *cursor = Some(Located {
        slot,
        sequence,
        progress,
    });
    Ok(true)
}

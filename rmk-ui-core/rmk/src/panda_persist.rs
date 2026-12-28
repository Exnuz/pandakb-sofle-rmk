//! Separate flash records for lighting and Vial overrides on LEFT.
use crate::{
    panda_colors as colors, panda_lighting as light,
    panda_override::{COUNT, PAYLOAD_BYTES, RULE_BYTES, Rule},
    panda_record as record, panda_ui as ui,
};
use core::cell::Cell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use embassy_sync::{mutex::Mutex, signal::Signal};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
const BASE: u32 = 0xE8000;
const OVERRIDE_BASE: u32 = 0xEA000;
const OVERRIDE_FORMAT: record::Format = record::Format::new(*b"PKO1", PAYLOAD_BYTES);
type Flash = nrf_mpsl::Flash<'static>;
type FlashError = <Flash as embedded_storage::nor_flash::ErrorType>::Error;
// MPSL Flash is intentionally !Send. Access only from the single thread-mode executor.
static FLASH: embassy_sync::blocking_mutex::ThreadModeMutex<
    Mutex<embassy_sync::blocking_mutex::raw::NoopRawMutex, Option<Flash>>,
> = embassy_sync::blocking_mutex::ThreadModeMutex::new(Mutex::new(None));
// Single storage worker. A successful identical snapshot needs no flash reads.
static LAST_RGB: embassy_sync::blocking_mutex::Mutex<crate::RawMutex, Cell<Option<u32>>> =
    embassy_sync::blocking_mutex::Mutex::new(Cell::new(None));
static READY: AtomicBool = AtomicBool::new(false);
static GATE: Mutex<crate::RawMutex, ()> = Mutex::new(());
static NEXT: AtomicU32 = AtomicU32::new(1);
pub(crate) static SAVE: Signal<crate::RawMutex, SaveRequest> = Signal::new();
static DONE: Signal<crate::RawMutex, (u32, bool)> = Signal::new();
static OVERRIDES: embassy_sync::blocking_mutex::Mutex<crate::RawMutex, Cell<[Rule; COUNT]>> =
    embassy_sync::blocking_mutex::Mutex::new(Cell::new([Rule::decode([0; RULE_BYTES]); COUNT]));

static SAVED_SETTINGS: embassy_sync::blocking_mutex::Mutex<crate::RawMutex, Cell<[u8; 34]>> =
    embassy_sync::blocking_mutex::Mutex::new(Cell::new([0; 34]));
static SAVED_EXTRA: embassy_sync::blocking_mutex::Mutex<crate::RawMutex, Cell<Option<[u8; 28]>>> =
    embassy_sync::blocking_mutex::Mutex::new(Cell::new(None));
pub(crate) fn saved_extra() -> Option<[u8; 28]> {
    SAVED_EXTRA.lock(|v| v.get())
}
static SAVED_RUSSIAN: AtomicBool = AtomicBool::new(false);
static SAVED_DISPLAY: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(0);
enum SaveKind {
    All(u16, u32, bool),
    Checked(u32),
    Lighting,
    Stats,
    Override { index: usize, rule: Rule },
}

pub(crate) struct SaveRequest {
    id: u32,
    kind: SaveKind,
}

#[repr(align(4))]
struct Page([u8; 4096]);
#[derive(Clone, Copy)]
pub struct SharedFlash;
impl embedded_storage::nor_flash::ErrorType for SharedFlash {
    type Error = FlashError;
}
impl ReadNorFlash for SharedFlash {
    const READ_SIZE: usize = 1;
    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        let mut g = FLASH.borrow().lock().await;
        ReadNorFlash::read(g.as_mut().unwrap(), offset, bytes).await
    }
    fn capacity(&self) -> usize {
        1024 * 1024
    }
}
impl NorFlash for SharedFlash {
    const WRITE_SIZE: usize = 4;
    const ERASE_SIZE: usize = 4096;
    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        let mut g = FLASH.borrow().lock().await;
        NorFlash::write(g.as_mut().unwrap(), offset, bytes).await
    }
    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        let mut g = FLASH.borrow().lock().await;
        NorFlash::erase(g.as_mut().unwrap(), from, to).await
    }
}
fn snapshot(buf: &mut [u8; 4096], rgb_only: bool, legacy: bool) {
    let mut n = 16;
    for data in [&colors::BASE[..], &colors::BLINK[..], &colors::FLAGS[..]] {
        for v in data {
            buf[n] = v.load(Relaxed);
            n += 1;
        }
    }
    // Final byte reserved: ignore the removed legacy encoder-hold setting on restore.
    for v in [
        ui::RGB.load(Relaxed),
        ui::BRIGHT.load(Relaxed),
        light::HUE.load(Relaxed),
        light::SAT.load(Relaxed),
        light::SPEED.load(Relaxed),
        0,
    ] {
        buf[n] = v;
        n += 1;
    }
    let mut state = [0; light::PROFILE_STATE_BYTES];
    light::snapshot_profiles(&mut state);
    if rgb_only {
        SAVED_SETTINGS.lock(|saved| record::retain_system_settings(&mut state, &saved.get()));
    }
    if legacy {
        light::legacy_profiles(&mut state);
        if buf[n - 6] >= 10 {
            buf[n - 6] = 8;
        }
    }
    record::seal_lighting_tail(buf, &state);
    record::pack_language(buf, if rgb_only {
        SAVED_RUSSIAN.load(Relaxed)
    } else {
        crate::panda_system::RUSSIAN.load(Relaxed)
    });
    record::pack_display(buf, if rgb_only { SAVED_DISPLAY.load(Relaxed) } else { crate::panda_link::display_options() });
    if rgb_only {
        if let Some(extra) = saved_extra() {
            record::pack_extra(buf, &extra);
        }
    } else {
        let mut extra = [0; 28];
        extra[0] = crate::panda_system::GESTURE_RATE.load(Relaxed);
        extra[1..17].copy_from_slice(&crate::panda_prefs::extra());
        extra[17..].copy_from_slice(&crate::panda_link::settings());
        record::pack_extra(buf, &extra);
    }
}
fn restore(buf: &[u8; 4096]) {
    let mut n = 16;
    SAVED_EXTRA.lock(|v| v.set(record::unpack_extra(buf)));
    let russian = record::russian(buf);
    SAVED_RUSSIAN.store(russian, Relaxed);
    crate::panda_system::RUSSIAN.store(russian, Relaxed);
    let display = record::unpack_display(buf);
    SAVED_DISPLAY.store(display, Relaxed);
    crate::panda_link::restore_display(display);
    let mut changed = false;
    for data in [&colors::BASE[..], &colors::BLINK[..], &colors::FLAGS[..]] {
        for v in data {
            let byte = if n >= record::FLAGS_START {
                buf[n] & 15
            } else {
                buf[n]
            };
            changed |= v.swap(byte, Relaxed) != byte;
            n += 1;
        }
    }
    if changed {
        colors::REVISION.fetch_add(1, Relaxed);
    }
    if !record::lighting_tail(buf).is_some_and(light::restore_profiles) {
        light::restore_legacy(buf[n], buf[n + 1], buf[n + 2], buf[n + 3], buf[n + 4]);
    }
}
async fn read_pair(f: &mut SharedFlash, base: u32, a: &mut Page, b: &mut Page, flag: u8) -> bool {
    for _ in 0..2 {
        if f.read(base, &mut a.0).await.is_ok()
            && f.read(base + record::PAGE as u32, &mut b.0).await.is_ok()
        {
            return true;
        }
    }
    crate::panda_system::FLASH_FAULT.fetch_or(flag, Relaxed);
    false
}
fn install_overrides(page: &[u8; record::PAGE]) {
    OVERRIDES.lock(|table| {
        table.set(core::array::from_fn(|index| {
            let start = 16 + index * RULE_BYTES;
            let rule = Rule::decode(page[start..start + RULE_BYTES].try_into().unwrap());
            if rule.supported() {
                rule
            } else {
                Rule::default()
            }
        }))
    });
}
pub async fn share(flash: Flash) -> SharedFlash {
    *FLASH.borrow().lock().await = Some(flash);
    let mut a = Page([255; 4096]);
    let mut b = Page([255; 4096]);
    let mut f = SharedFlash;
    if read_pair(&mut f, BASE, &mut a, &mut b, 1).await
        && let Some(page) = record::LIGHTING.latest(&a.0, &b.0)
    {
        restore(page);
    }
    if read_pair(&mut f, OVERRIDE_BASE, &mut a, &mut b, 2).await
        && let Some(page) = OVERRIDE_FORMAT.latest(&a.0, &b.0)
    {
        install_overrides(page);
    }
    // Normalize legacy records to the current marker before partial updates.
    let mut baseline = [0; light::PROFILE_STATE_BYTES];
    light::snapshot_profiles(&mut baseline);
    SAVED_SETTINGS.lock(|saved| saved.set(baseline));
    crate::panda_stats::restore(&mut f).await;
    READY.store(true, Relaxed);
    f
}
pub async fn prepare_legacy(sys: u16, rgb: u32) -> bool {
    request(SaveKind::All(sys, rgb, true)).await
}
pub async fn save_all(sys: u16, rgb: u32) -> bool {
    request(SaveKind::All(sys, rgb, false)).await
}
pub async fn save_checked(revision: u32) -> bool {
    request(SaveKind::Checked(revision)).await
}
pub async fn save_rgb() -> bool {
    request(SaveKind::Lighting).await
}
pub async fn save_stats() -> bool {
    request(SaveKind::Stats).await
}
pub(crate) async fn autosave_stats() -> bool {
    crate::panda_stats::checkpoint(
        &mut SharedFlash,
        embassy_time::Instant::now().as_millis() as u32,
    )
    .await
}

pub fn with_overrides<T>(f: impl FnOnce(&[Rule; COUNT]) -> T) -> T {
    OVERRIDES.lock(|table| f(&table.get()))
}

pub async fn save_override(index: usize, rule: Rule) -> bool {
    if index >= COUNT || !rule.supported() {
        return false;
    }
    request(SaveKind::Override { index, rule }).await
}

async fn request(kind: SaveKind) -> bool {
    if !READY.load(Relaxed) {
        return false;
    }
    let _guard = GATE.lock().await;
    let id = NEXT.fetch_add(1, Relaxed);
    DONE.reset();
    SAVE.signal(SaveRequest { id, kind });
    loop {
        let (finished, result) = DONE.wait().await;
        if finished == id {
            return result;
        }
    }
}

pub(crate) async fn commit(request: SaveRequest) {
    let result = match request.kind {
        SaveKind::All(s, r, legacy) => {
            let current = || {
                crate::panda_system::SYS_REV.load(Relaxed) == s
                    && colors::REVISION.load(Relaxed) == r
            };
            // Checkpoint counters first. The final PC04 marker commits all
            // settings at once, independently of the progress journal.
            let ok = current()
                && autosave_stats().await
                && current()
                && write_lighting(false, Some(r), Some(s), false).await
                && current()
                && (!legacy || prepare_legacy_page(s, r).await)
                && current();
            if ok {
                crate::panda_system::mark_saved();
            }
            ok
        }
        SaveKind::Checked(r) => write_lighting(true, Some(r), None, false).await,
        SaveKind::Lighting => write_lighting(true, None, None, false).await,
        SaveKind::Stats => autosave_stats().await,
        SaveKind::Override { index, rule } => {
            let mut rules = with_overrides(|table| *table);
            rules[index] = rule;
            write_overrides(rules).await
        }
    };
    DONE.signal((request.id, result));
}

// Keep the verified CFG1 page authoritative until the v5 journal is durable.
async fn prepare_legacy_page(s: u16, r: u32) -> bool {
    let Some(extra) = saved_extra() else {
        return false;
    };
    crate::panda_stats::checkpoint_extra(
        &mut SharedFlash,
        embassy_time::Instant::now().as_millis() as u32,
        extra,
    )
    .await
        && write_lighting(false, Some(r), Some(s), true).await
}
async fn write_lighting(
    rgb_only: bool,
    expected: Option<u32>,
    system: Option<u16>,
    legacy: bool,
) -> bool {
    if crate::panda_system::FLASH_FAULT.load(Relaxed) & 1 != 0 {
        return false;
    }
    let rev = colors::REVISION.load(Relaxed);
    let current = || {
        system.is_none_or(|s| crate::panda_system::SYS_REV.load(Relaxed) == s)
            && expected.is_none_or(|r| crate::panda_colors::REVISION.load(Relaxed) == r)
    };
    if !current() {
        return false;
    }
    if rgb_only && LAST_RGB.lock(|v| v.get() == Some(rev)) {
        crate::panda_system::rgb_saved(rev);
        return true;
    }
    LAST_RGB.lock(|v| v.set(None));
    let mut old = Page([255; 4096]);
    let mut buf = Page([255; 4096]);
    let saved = record::LIGHTING
        .commit_checked(&mut SharedFlash, BASE, &mut old.0, &mut buf.0, |page| {
            if !current() {
                return false;
            }
            snapshot(page, rgb_only, legacy);
            if legacy {
                record::strip_extra(page);
            }
            current()
        })
        .await;
    if !saved {
        // A failed readback may follow a physically committed marker. Do not
        // overwrite that page's settings from a stale RGB-only baseline.
        let mut flash = SharedFlash;
        if read_pair(&mut flash, BASE, &mut old, &mut buf, 1).await
            && let Some(page) = record::LIGHTING.latest(&old.0, &buf.0)
        {
            SAVED_RUSSIAN.store(record::russian(page), Relaxed);
            SAVED_DISPLAY.store(record::unpack_display(page), Relaxed);
        SAVED_EXTRA.lock(|v| v.set(record::unpack_extra(page)));
            if let Some(tail) = record::lighting_tail(page) {
                if tail[30] >= 0xad {
                    SAVED_SETTINGS.lock(|v| v.set(*tail));
                }
            }
        }
        return false;
    }
    if !rgb_only {
        SAVED_RUSSIAN.store(record::russian(&buf.0), Relaxed);
        SAVED_DISPLAY.store(record::unpack_display(&buf.0), Relaxed);
        SAVED_EXTRA.lock(|v| v.set(record::unpack_extra(&buf.0)));
        crate::panda_stats::settings_committed();
        if let Some(tail) = record::lighting_tail(&buf.0) {
            SAVED_SETTINGS.lock(|baseline| baseline.set(*tail));
        }
    }
    let cached = record::committed_rgb_revision(rev, colors::REVISION.load(Relaxed), legacy);
    LAST_RGB.lock(|v| v.set(cached));
    if rgb_only {
        crate::panda_system::rgb_saved(rev);
    }
    current()
}

pub(crate) async fn clear_overrides() -> bool {
    !READY.load(Relaxed) || write_overrides([Rule::default(); COUNT]).await
}

async fn write_overrides(rules: [Rule; COUNT]) -> bool {
    if crate::panda_system::FLASH_FAULT.load(Relaxed) & 2 != 0 {
        return false;
    }
    if with_overrides(|current| *current == rules) {
        return true;
    }
    let mut old = Page([255; record::PAGE]);
    let mut buf = Page([255; record::PAGE]);
    let saved = OVERRIDE_FORMAT
        .commit(
            &mut SharedFlash,
            OVERRIDE_BASE,
            &mut old.0,
            &mut buf.0,
            |page| {
                for (data, rule) in page[16..16 + PAYLOAD_BYTES]
                    .chunks_exact_mut(RULE_BYTES)
                    .zip(rules)
                {
                    data.copy_from_slice(&rule.encode());
                }
            },
        )
        .await;
    if saved {
        OVERRIDES.lock(|table| table.set(rules));
    } else if read_pair(&mut SharedFlash, OVERRIDE_BASE, &mut old, &mut buf, 2).await {
        // The commit marker may have landed even if verification failed.
        // Refresh the cache before the next per-rule edit or duplicate check.
        if let Some(page) = OVERRIDE_FORMAT.latest(&old.0, &buf.0) {
            install_overrides(page);
        } else {
            OVERRIDES.lock(|table| table.set([Rule::default(); COUNT]));
        }
    }
    saved
}

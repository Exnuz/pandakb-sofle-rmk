//! Local display animation; BLE still carries only actual WPM changes.
/// Local presentation policy; no shared power rail is switched by this plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerSettings {
    pub mode: u8,
    pub timeout: u8,
    pub contrast: u8,
    pub display: bool,
    pub animation: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerPlan {
    pub awake: bool,
    pub dimmed: bool,
    pub contrast: u8,
    pub brightness: u8,
    pub animation: u8,
    pub eco: bool,
    pub shift: (i8, i8),
}
/// A LEFT-only tap can expire while independent RIGHT timers are idle.
/// Redraw at Live cadence only while there are extra, unheld pixels.
pub fn pulse_visible(keys: u64, held: Option<u8>) -> bool {
    held.is_some_and(|count| keys.count_ones() > u32::from(count))
}
pub fn power_plan(
    settings: PowerSettings,
    now: u32,
    last_activity: u32,
    usb: bool,
    page: u8,
    brightness: u8,
) -> PowerPlan {
    let idle = now.wrapping_sub(last_activity);
    let eco = settings.mode == 1 || (settings.mode == 0 && !usb);
    let (dim, sleep) = match settings.timeout {
        1 => (20_000, 60_000),
        2 => (300_000, 900_000),
        3 => (u32::MAX, u32::MAX),
        _ => {
            if settings.mode == 1 {
                (20_000, 60_000)
            } else if eco {
                (60_000, 180_000)
            } else {
                (300_000, 900_000)
            }
        }
    };
    let menu = page != 0;
    let awake = menu || (settings.display && (settings.timeout == 3 || idle < sleep));
    let dimmed = awake && !menu && settings.timeout != 3 && idle >= dim;
    let contrast = if dimmed {
        settings.contrast / 4
    } else {
        settings.contrast
    };
    let ceiling = if settings.mode == 1 {
        20
    } else if eco {
        50
    } else {
        100
    };
    let rgb_sleep = if settings.mode == 1 {
        20_000
    } else if eco {
        60_000
    } else {
        u32::MAX
    };
    let brightness = if !menu && rgb_sleep != u32::MAX && idle >= rgb_sleep {
        0
    } else {
        brightness.min(ceiling)
    };
    // RC9.5 keeps the approved layout fixed. Dimming/sleep protect idle panels.
    let shift = (0, 0);
    PowerPlan {
        awake,
        dimmed,
        contrast,
        brightness,
        animation: settings.animation.min(2),
        eco,
        shift,
    }
}
/// A missing panel must not monopolize the executor. Only throttle the bus:
/// menu state, statistics and wake events still advance at their normal rate.
#[derive(Default)]
pub struct PanelRetry {
    failed_at: u32,
    delay_ms: u32,
}
impl PanelRetry {
    pub fn ready(&self, now: u32) -> bool {
        now.wrapping_sub(self.failed_at) >= self.delay_ms
    }
    pub fn finish(&mut self, now: u32, ok: bool) {
        self.failed_at = now;
        self.delay_ms = if ok {
            0
        } else {
            (self.delay_ms * 2).clamp(100, 2000)
        };
    }
}

/// SSD1306 ownership stays with ui_task. Unknown after an interrupted transfer
/// means both power state and display RAM are untrusted.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Unknown,
    Off,
    On(u8),
}
pub trait PanelBus {
    async fn transfer(&mut self, prefix: u8, bytes: &[u8]) -> bool;
}
// SSD1306 D9: phase 1 stays at one clock. Shorten phase 2 at low
// levels only. At the factory setting (95) and above keep the old drive.
pub fn oled_drive(level: u8) -> [u8; 4] {
    let phase = 1 + u16::from(level.min(95)) * 14 / 95;
    [0x81, if level <= 1 { 0 } else { level }, 0xD9, (phase as u8) << 4 | 1]
}
impl Panel {
    pub async fn sleep(&mut self, bus: &mut impl PanelBus) -> bool {
        if *self == Self::Off {
            return true;
        }
        *self = Self::Unknown;
        if !bus.transfer(0, &[0xAE]).await {
            return false;
        }
        *self = Self::Off;
        true
    }
    pub async fn present(
        &mut self,
        bus: &mut impl PanelBus,
        contrast: u8,
        frame: &[u8; 512],
        previous: &[u8; 512],
    ) -> bool {
        let drive = oled_drive(contrast);
        let old = core::mem::take(self);
        let force = !matches!(old, Self::On(_));
        if force {
            if !bus
                .transfer(
                    0,
                    &[
                        0xAE, 0xD5, 0x80, 0xA8, 31, 0xD3, 0, 0x40, 0x8D, 0x14, 0x20, 0, 0xA1, 0xC8,
                        0xDA, 2, drive[0], drive[1], drive[2], drive[3], 0xDB, 0x40, 0xA4, 0xA6,
                    ],
                )
                .await
            {
                return false;
            }
        } else if old != Self::On(contrast) && !bus.transfer(0, &drive).await {
            return false;
        }
        if force || frame != previous {
            for page in 0..4 {
                let base = page * 128;
                let plan =
                    dirty_spans(&previous[base..base + 128], &frame[base..base + 128], force);
                for span in plan.spans() {
                    if !bus.transfer(0, &span.page_command(page as u8)).await {
                        return false;
                    }
                    for bytes in frame[base + span.start as usize..base + span.end as usize]
                        .chunks(DATA_CHUNK_BYTES)
                    {
                        if !bus.transfer(0x40, bytes).await {
                            return false;
                        }
                    }
                }
            }
        }
        // Never expose a stale or partially initialized first image.
        if force && !bus.transfer(0, &[0xAF]).await {
            return false;
        }
        *self = Self::On(contrast);
        true
    }
}

/// Sample changing wire metrics at most four times a second without delaying
/// route transitions, key counters, or other OLED content.
#[derive(Default)]
pub struct WireMeter {
    reading: Option<(u32, u8, u16)>,
}
impl WireMeter {
    pub fn read(
        &mut self,
        now: u32,
        active: bool,
        quality: u8,
        rtt_us: u16,
        saver: bool,
    ) -> (u8, u16) {
        if !active {
            self.reading = None;
            return (255, 0);
        }
        let interval = if saver { 500 } else { 250 };
        if let Some((at, q, rtt)) = self.reading
            && now.wrapping_sub(at) < interval
        {
            return (q, rtt);
        }
        let rtt = ((u32::from(rtt_us) + 50) / 100) as u16;
        self.reading = Some((now, quality, rtt));
        (quality, rtt)
    }
}
/// Resolve availability and fresh key routing once for the header and notice.
/// Never display a requested cable before its input path is qualified.
pub fn route(ble: bool, wire: bool, mode: u8, last: u8) -> u8 {
    if wire && mode != 1 && (!ble || last != 1) {
        2
    } else {
        u8::from(ble)
    }
}

/// Link changes are independent of keyboard host or RGB animation speed.
#[derive(Default)]
pub struct RouteNotice {
    previous: Option<u8>,
    start: Option<u32>,
}
impl RouteNotice {
    pub fn update(
        &mut self,
        now: u32,
        ble: bool,
        wire: bool,
        duration: u32,
        still: bool,
    ) -> (u8, u8) {
        let path = route(ble, wire, 0, 0);
        if self.previous.replace(path).is_some_and(|old| old != path) {
            self.start = Some(now);
        }
        let Some(at) = self.start else { return (0, 0) };
        let elapsed = now.wrapping_sub(at);
        if elapsed >= duration {
            self.start = None;
            return (0, 0);
        }
        let progress = if still {
            16
        } else {
            16 - (u64::from(elapsed) * 16 / u64::from(duration)) as u8
        };
        (
            match path {
                2 => 7,
                1 => 8,
                _ => 9,
            },
            progress,
        )
    }
}

/// Apply a shared sleep policy without raising the local brightness ceiling.
pub fn capped_brightness(value: u8, local_mode: u8, usb: bool) -> u8 {
    let ceiling = match local_mode {
        1 => 20,
        0 if !usb => 50,
        _ => 100,
    };
    value.min(ceiling)
}
pub fn animation_tick(tick: u32, animation: u8, _eco: bool) -> u64 {
    // USB presence may differ between halves. Never derive effect time from it.
    match animation {
        2 => 0,
        1 => tick as u64 / 3,
        _ => tick as u64,
    }
}
/// Static effects have no temporal key. Dynamic modes are bounded to their
/// actual presentation cadence; STILL freezes them without freezing link state.
pub fn rgb_phase(mode: u8, tick: u64, speed: u8) -> u32 {
    let unit = 80 - speed as u64 * 75 / 255;
    match mode {
        2 | 7 => (tick / unit % 256) as u32,
        6 => (tick / (unit * 4) % 510) as u32,
        8 => (tick / 800 % 2) as u32,
        11..=16 => tick as u32 / (10 + unit as u32 / 2),
        _ => 0,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbKey {
    settings: [u8; 7],
    revision: u32,
    phase: u32,
}
impl RgbKey {
    pub fn new(
        mode: u8,
        brightness: u8,
        layer: u8,
        leds: u8,
        hue: u8,
        saturation: u8,
        speed: u8,
        revision: u32,
        tick: u64,
        remote: bool,
    ) -> Self {
        if brightness == 0 || mode == 4 {
            return Self {
                settings: [0; 7],
                revision: 0,
                phase: 0,
            };
        }
        Self {
            settings: [
                mode,
                brightness,
                if matches!(mode, 1 | 8) { layer } else { 0 },
                if mode == 8 { leds } else { 0 },
                if matches!(mode, 5 | 6 | 9..=16) {
                    hue
                } else {
                    0
                },
                if matches!(mode, 2 | 5 | 6 | 7 | 9..=16) {
                    saturation
                } else {
                    0
                },
                if matches!(mode, 2 | 6 | 7 | 11..=16) {
                    speed
                } else {
                    0
                },
            ],
            revision: if mode == 8 { revision } else { 0 },
            phase: if remote && mode == 8 {
                0
            } else {
                rgb_phase(mode, tick, speed)
            },
        }
    }
}
#[derive(Default)]
pub struct LightNotice {
    last: Option<[u8; 5]>,
    notice: Option<(u32, u8, u8)>,
}
impl LightNotice {
    // mode, brightness, hue, saturation, speed. Compare settings, never animated pixels.
    pub fn update(&mut self, now: u32, values: [u8; 5], visible: bool) -> Option<(u8, u8)> {
        let previous = self.last.replace(values);
        if !visible {
            self.notice = None;
        } else if let Some(old) = previous {
            if let Some(i) = (0..5).find(|&i| old[i] != values[i]) {
                self.notice = Some((now, i as u8, values[i]));
            }
        }
        let (start, kind, value) = self.notice?;
        if now.wrapping_sub(start) >= 2000 {
            self.notice = None;
            return None;
        }
        Some((kind, value))
    }
}
pub struct SmoothWpm {
    start: u16,
    target: u16,
    changed: u64,
}
// UI time only. Never delay the actual key, layer, RGB or statistics.
pub fn boot_rows(age: u64) -> Option<u8> {
    (age < 832).then(|| (age / 4).min(192) as u8)
}

#[derive(Default)]
pub struct LayerFill {
    last: Option<u8>,
    changed: u64,
}
impl LayerFill {
    pub fn update(&mut self, visible: Option<u8>, now: u64) -> u8 {
        if self.last != visible {
            self.changed = if self.last.is_some() && visible.is_some() { now } else { u64::MAX };
            self.last = visible;
        }
        if self.changed == u64::MAX || visible.is_none() {
            return 7;
        }
        4 + (now.saturating_sub(self.changed) / 20).min(3) as u8
    }
}

impl SmoothWpm {
    pub const fn new() -> Self {
        Self {
            start: 0,
            target: 0,
            changed: 0,
        }
    }
    pub fn snap(&mut self, value: u16, now: u64) {
        self.start = value;
        self.target = value;
        self.changed = now;
    }
    pub fn value(&self, now: u64) -> u16 {
        let elapsed = now.saturating_sub(self.changed).min(200) as i64;
        let value = self.start as i64 + (self.target as i64 - self.start as i64) * elapsed / 200;
        value as u16
    }
    pub fn update(&mut self, target: u16, now: u64) -> u16 {
        if target != self.target {
            self.start = self.value(now);
            self.target = target;
            self.changed = now;
        }
        self.value(now)
    }
}
/// RIGHT has no local substitute for LEFT history. A partial or expired
/// transfer cannot resurrect a graph from a preceding connection.
pub fn right_page(
    page: u8,
    telemetry_ready: bool,
    live_requested: bool,
    live_ready: bool,
    graph_ready: bool,
) -> (u8, bool) {
    if !telemetry_ready {
        return (0, true);
    }
    if page != 0 {
        return (page, false);
    }
    if live_requested {
        (8, !live_ready)
    } else {
        (0, !graph_ready)
    }
}

/// One combined stream, irrespective of where the switch was scanned.
pub fn speed_source(available: bool, wpm: &core::sync::atomic::AtomicU16) -> u16 {
    if available {
        wpm.load(core::sync::atomic::Ordering::Relaxed)
    } else {
        0
    }
}

pub struct History {
    epoch: u32,
    pub samples: [u8; 30],
    last: Option<u64>,
    peak: u8,
    average_values: [u16; 60],
    average_valid: [u8; 8],
    average_next: u8,
    period: u8,
    average_last: Option<u64>,
    average_sum: u32,
    average_count: u8,
}
impl History {
    pub const fn new() -> Self {
        Self {
            epoch: 0,
            samples: [0; 30],
            last: None,
            peak: 0,
            average_values: [0; 60],
            average_valid: [0; 8],
            average_next: 0,
            period: 0,
            average_last: None,
            average_sum: 0,
            average_count: 0,
        }
    }
    pub fn update_left(&mut self, epoch: u32, now: u64, wpm: u16, period: u8) -> ([u8; 30], u16) {
        if self.epoch != epoch {
            *self = Self::new();
            self.epoch = epoch;
        }
        self.update_period(now, wpm, period);
        (self.live(wpm), self.average())
    }
    pub fn update(&mut self, now: u64, wpm: u16) {
        self.update_period(now, wpm, 0);
    }
    pub fn update_period(&mut self, now: u64, wpm: u16, period: u8) {
        if self.period != period {
            self.last = None;
            self.samples.fill(0);
            self.period = period;
        }
        let bucket = match period {
            1 => 1000,
            2 => 4000,
            _ => 2000,
        };
        self.update_average(now, wpm);
        let value = wpm.min(255) as u8;
        let Some(last) = self.last else {
            self.last = Some(now);
            self.peak = value;
            return;
        };
        let steps = now.saturating_sub(last) / bucket;
        if steps == 0 {
            self.peak = self.peak.max(value);
            return;
        }
        self.last = Some(last + steps * bucket);
        if steps >= 30 {
            self.samples.fill(0);
        } else {
            self.samples.copy_within(steps as usize..30, 0);
            self.samples[30 - steps as usize..].fill(0);
        }
        // Commit the observed peak to its own completed bucket. Unknown skipped
        // buckets stay empty; neither an idle boundary nor a long pause erases a burst.
        if steps <= 30 {
            self.samples[30 - steps as usize] = self.peak;
        }
        self.peak = value;
    }
    pub fn live(&self, wpm: u16) -> [u8; 30] {
        let mut out = [0; 30];
        out[..29].copy_from_slice(&self.samples[1..]);
        out[29] = self.peak.max(wpm.min(255) as u8);
        out
    }
    fn average_push(&mut self, value: Option<u16>) {
        let index = self.average_next as usize;
        let bit = 1 << (index % 8);
        let flags = &mut self.average_valid[index / 8];
        if *flags & bit != 0 {
            self.average_sum -= self.average_values[index] as u32;
            self.average_count -= 1;
        }
        *flags &= !bit;
        if let Some(value) = value {
            *flags |= bit;
            self.average_values[index] = value;
            self.average_sum += value as u32;
            self.average_count += 1;
        }
        self.average_next = (self.average_next + 1) % 60;
    }
    fn update_average(&mut self, now: u64, wpm: u16) {
        let Some(last) = self.average_last else {
            self.average_last = Some(now);
            self.average_push(Some(wpm));
            return;
        };
        let steps = now.saturating_sub(last) / 1000;
        if steps == 0 {
            return;
        }
        self.average_last = Some(last + steps * 1000);
        if steps >= 60 {
            self.average_valid.fill(0);
            self.average_sum = 0;
            self.average_count = 0;
        }
        for _ in 1..steps.min(60) {
            self.average_push(None);
        }
        self.average_push(Some(wpm));
    }
    /// Mean of observed one-second WPM samples over the last minute. Startup
    /// slots and unknown skipped seconds are excluded; graph peaks are not used.
    pub fn average(&self) -> u16 {
        if self.average_count == 0 {
            0
        } else {
            (self.average_sum / self.average_count as u32) as u16
        }
    }
}
pub struct LinkFade {
    ever_connected: bool,
    lost: Option<u32>,
}
impl LinkFade {
    pub const fn new() -> Self {
        Self {
            ever_connected: false,
            lost: None,
        }
    }
    pub fn factor(&mut self, now: u32, connected: bool) -> u8 {
        if connected {
            self.ever_connected = true;
            self.lost = None;
            return 100;
        }
        if !self.ever_connected {
            return 0;
        }
        let lost = *self.lost.get_or_insert(now);
        (100 - now.wrapping_sub(lost).min(1000) / 10) as u8
    }
}
/// Exclusive end; one SSD1306 page is 128 physical columns.
pub fn dirty_span(previous: &[u8], next: &[u8], force: bool) -> Option<(usize, usize)> {
    assert_eq!(previous.len(), 128);
    assert_eq!(next.len(), 128);
    if force {
        return Some((0, 128));
    }
    let start = previous.iter().zip(next).position(|(a, b)| a != b)?;
    let end = previous
        .iter()
        .zip(next)
        .rposition(|(a, b)| a != b)
        .unwrap()
        + 1;
    Some((start, end))
}

pub const PAGE_COLUMNS: usize = 128;
pub const PAGE_COMMAND_BYTES: usize = 6;
pub const DATA_CHUNK_BYTES: usize = 16;
pub const MAX_DIRTY_RUNS: usize = PAGE_COLUMNS / 2;
pub const MAX_SPAN_GROUPS: usize = 16;

/// Bytes submitted to TWIM and number of writes. Each write also transmits one
/// I2C address byte. ACK bits/start/stop timing and software overhead are not
/// measured here; this is a deterministic byte-cost model, not a power claim.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferCost {
    pub write_bytes: u16,
    pub transactions: u16,
}
impl TransferCost {
    pub fn span(columns: usize) -> Self {
        assert!((1..=PAGE_COLUMNS).contains(&columns));
        let chunks = columns.div_ceil(DATA_CHUNK_BYTES);
        Self {
            // Command control byte + six commands, then one control byte per
            // <=16-byte data write. This matches the physical adapter in ui.rs.
            write_bytes: (1 + PAGE_COMMAND_BYTES + columns + chunks) as u16,
            transactions: (1 + chunks) as u16,
        }
    }
    pub fn bus_bytes(self) -> u16 {
        self.write_bytes + self.transactions
    }
    pub fn plus(self, other: Self) -> Self {
        Self {
            write_bytes: self.write_bytes + other.write_bytes,
            transactions: self.transactions + other.transactions,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u8,
    pub end: u8,
}
impl Span {
    pub fn cost(self) -> TransferCost {
        TransferCost::span((self.end - self.start) as usize)
    }
    pub fn page_command(self, page: u8) -> [u8; PAGE_COMMAND_BYTES] {
        [0x21, self.start, self.end - 1, 0x22, page, page]
    }
}

/// A 128-column page has at most 64 contiguous changed runs. Small gaps are
/// merged before DP; under the current wire model at most 16 groups remain.
pub struct SpanPlan {
    spans: [Span; MAX_SPAN_GROUPS],
    len: u8,
    dirty_runs: u8,
    candidate_groups: u8,
}
impl SpanPlan {
    fn new() -> Self {
        Self {
            spans: [Span { start: 0, end: 0 }; MAX_SPAN_GROUPS],
            len: 0,
            dirty_runs: 0,
            candidate_groups: 0,
        }
    }
    fn push(&mut self, span: Span) {
        self.spans[self.len as usize] = span;
        self.len += 1;
    }
    pub fn spans(&self) -> &[Span] {
        &self.spans[..self.len as usize]
    }
    pub fn dirty_runs(&self) -> u8 {
        self.dirty_runs
    }
    pub fn candidate_groups(&self) -> u8 {
        self.candidate_groups
    }
    pub fn candidate_evaluations(&self) -> u16 {
        let count = self.candidate_groups as u16;
        if count <= 1 {
            0
        } else {
            count * (count + 1) / 2
        }
    }
    pub fn cost(&self) -> TransferCost {
        self.spans()
            .iter()
            .fold(TransferCost::default(), |cost, span| cost.plus(span.cost()))
    }
}

/// Minimum estimated I2C-byte partition of changed columns. Splitting pays for
/// every page command/control/address byte and for 16-byte chunk boundaries.
/// Keep the old single span on a tie, avoiding extra transactions for no saving.
pub fn dirty_spans(previous: &[u8], next: &[u8], force: bool) -> SpanPlan {
    let mut plan = SpanPlan::new();
    let Some((first, last)) = dirty_span(previous, next, force) else {
        return plan;
    };
    let single = Span {
        start: first as u8,
        end: last as u8,
    };
    if force {
        plan.push(single);
        return plan;
    }
    let mut groups = [Span { start: 0, end: 0 }; MAX_SPAN_GROUPS];
    let mut count = 0;
    let mut column = first;
    while column < last {
        if previous[column] == next[column] {
            column += 1;
            continue;
        }
        let start = column;
        while column < last && previous[column] != next[column] {
            column += 1;
        }
        plan.dirty_runs += 1;
        // Merging two spans across <=6 unchanged columns cannot cost more:
        // a separate command costs 8 bus bytes, whereas merging adds <=6 data
        // bytes and at most one extra control/address pair (2 bytes). This is
        // valid for any span lengths, including 16-byte chunk boundaries.
        if count != 0 && start - groups[count - 1].end as usize <= 6 {
            groups[count - 1].end = column as u8;
        } else {
            assert!(count < MAX_SPAN_GROUPS, "OLED span-group bound exceeded");
            groups[count] = Span {
                start: start as u8,
                end: column as u8,
            };
            count += 1;
        }
    }
    plan.candidate_groups = count as u8;
    if count == 1 {
        plan.push(single);
        return plan;
    }
    // At most 64 original runs; after the safe merges there are at most 16
    // groups (one changed column + >=7 gap columns each), so <=136 candidates.
    let mut best = [0u16; MAX_SPAN_GROUPS + 1];
    let mut starts = [0u8; MAX_SPAN_GROUPS + 1];
    let mut runs = [0u8; MAX_SPAN_GROUPS + 1];
    for end in 1..=count {
        best[end] = u16::MAX;
        for start in 0..end {
            let length = (groups[end - 1].end - groups[start].start) as usize;
            let cost = best[start] + TransferCost::span(length).bus_bytes();
            let run_count = runs[start] + 1;
            if cost < best[end] || (cost == best[end] && run_count < runs[end]) {
                best[end] = cost;
                starts[end] = start as u8;
                runs[end] = run_count;
            }
        }
    }
    if best[count] >= single.cost().bus_bytes() {
        plan.push(single);
        return plan;
    }
    let mut end = count;
    while end != 0 {
        let start = starts[end] as usize;
        plan.push(Span {
            start: groups[start].start,
            end: groups[end - 1].end,
        });
        end = start;
    }
    plan.spans[..plan.len as usize].reverse();
    plan
}

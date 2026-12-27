//! Deterministic typing progress. Counts usages, never stores entered text.
pub const LEVEL_KEYS: u32 = 10_000;
pub const PAW_MS: u32 = 180;
pub const AWARD_MS: u32 = 3500;
static DURATION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(AWARD_MS);
pub fn set_duration(mode: u8) {
    DURATION.store(
        [3500, 1500, 6000, 0][mode.min(3) as usize],
        core::sync::atomic::Ordering::Relaxed,
    );
}
fn duration() -> u32 {
    DURATION.load(core::sync::atomic::Ordering::Relaxed)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Day {
    pub day: u16,
    pub chars: u32,
    pub seconds: u32,
    pub peak: u16,
    pub presses: u16,
}
impl Day {
    pub const EMPTY: Self = Self {
        day: 0,
        chars: 0,
        seconds: 0,
        peak: 0,
        presses: 0,
    };
    pub fn encode(self, d: &mut [u8]) {
        d[..2].copy_from_slice(&self.day.to_le_bytes());
        d[2..6].copy_from_slice(&self.chars.to_le_bytes());
        d[6..9].copy_from_slice(&self.seconds.to_le_bytes()[..3]);
        d[9..11].copy_from_slice(&self.peak.to_le_bytes());
        d[11..13].copy_from_slice(&self.presses.to_le_bytes());
    }
    pub fn decode(d: &[u8]) -> Self {
        Self {
            day: u16::from_le_bytes([d[0], d[1]]),
            chars: u32::from_le_bytes(d[2..6].try_into().unwrap()),
            seconds: u32::from_le_bytes([d[6], d[7], d[8], 0]),
            peak: u16::from_le_bytes([d[9], d[10]]),
            presses: u16::from_le_bytes([d[11], d[12]]),
        }
    }
}
pub const ACTIVE_MS: u32 = 5000;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub days: [Day; 4],
    pub link: [u8; 11],
    pub options: [u8; 16],
    pub left_keys: u32,
    pub right_keys: u32,
    pub gesture_rate: u8,
    pub physical: u32,
    pub total: u32,
    pub lifetime_secs: u32,
    pub best: u16,
    pub achievements: u16,
    pub page: u8,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub fingers: [u32; 10],
    pub left_keys: u32,
    pub right_keys: u32,
    pub gesture_rate: u8,
    pub session_best: u16,
    pub combo: u32,
    pub combo_best: u32,
    pub physical: u32,
    pub session_physical: u32,
    pub total: u32,
    pub session: u32,
    pub active_secs: u32,
    pub lifetime_secs: u32,
    pub best: u16,
    pub paws: u8,
    pub action: u8,
    pub idle_ms: u32,
    pub award: u8,
    pub award_value: u32,
    pub page: u8,
    pub action_ms: u16,
    pub award_ms: u16,
    pub level: u32,
    pub xp: u32,
    pub xp_next: u32,
    pub achievements: u32,
    pub held_paws: u8,
    pub paw_left_ms: u8,
    pub paw_right_ms: u8,
}
pub fn level(total: u32) -> u32 {
    1 + total / LEVEL_KEYS
}
pub fn unlocked(total: u32) -> u8 {
    [20, 30, 50, 100, 125, 150]
        .iter()
        .filter(|threshold| level(total) >= **threshold)
        .count() as u8
}
pub fn action_duration(action: u8) -> u32 {
    match action {
        1 => 525,
        2 => 400,
        3 | 4 => 500,
        _ => 0,
    }
}
pub fn achievement_label(id: u8) -> &'static str {
    match id {
        1 => "1K CHARS",
        2 => "1M CHARS",
        3 => "60 WPM",
        4 => "100 WPM",
        5 => "1 HOUR",
        6 => "LV100",
        7 => "BAMBOO",
        8 => "EMOTES",
        _ => "",
    }
}
#[derive(Clone, Copy, Default)]
struct Award {
    kind: u8,
    value: u32,
}
pub struct State {
    pub heat: [u32; 60],
    day_clock: Option<(u16, u32)>,
    // Number of second boundaries to skip before a fully dated 60 s window.
    daily_buckets: u8,
    daily_active_ms: u32,
    notification: bool,
    pub fingers: [u32; 10],
    pub session_best: u16,
    pub combo: u32,
    pub combo_best: u32,
    pub progress: Progress,
    pub session_physical: u32,
    pub session: u32,
    pub active_secs: u32,
    pub revision: u32,
    last_tick: u32,
    idle_ms: u32,
    last_text: u32,
    text_day: Option<u16>,
    has_text: bool,
    active_remainder: u32,
    held: u64,
    live_peak: u8,
    paw_time: [u32; 2],
    paw_known: u8,
    action: u8,
    action_at: u32,
    minute: [u16; 61],
    minute_sum: u32,
    minute_slot: u8,
    minute_remainder: u32,
    minute_elapsed: u32,
    award: Award,
    award_at: u32,
    queue: [Award; 8],
    queue_len: u8,
    last_speed_notice: u16,
}
impl State {
    pub const fn new() -> Self {
        Self {
            fingers: [0; 10],
            heat: [0; 60],
            day_clock: None,
            daily_buckets: 0,
            daily_active_ms: 0,
            notification: false,
            progress: Progress {
                days: [Day::EMPTY; 4],
                link: [0; 11],
                options: [0; 16],
                left_keys: 0,
                right_keys: 0,
                gesture_rate: 0,
                physical: 0,
                total: 0,
                lifetime_secs: 0,
                best: 0,
                achievements: 0,
                page: 0,
            },
            session_best: 0,
            combo: 0,
            combo_best: 0,
            session_physical: 0,
            session: 0,
            active_secs: 0,
            revision: 0,
            last_tick: 0,
            idle_ms: 0,
            last_text: 0,
            text_day: None,
            has_text: false,
            active_remainder: 0,
            held: 0,
            live_peak: 0,
            paw_time: [0; 2],
            paw_known: 0,
            action: 0,
            action_at: 0,
            minute: [0; 61],
            minute_sum: 0,
            minute_slot: 0,
            minute_remainder: 0,
            minute_elapsed: 0,
            award: Award { kind: 0, value: 0 },
            award_at: 0,
            queue: [Award { kind: 0, value: 0 }; 8],
            queue_len: 0,
            last_speed_notice: 0,
        }
    }
    pub fn restore(&mut self, progress: Progress) {
        self.progress = Progress {
            physical: progress.physical.saturating_add(self.session_physical),
            total: progress.total.saturating_add(self.session),
            lifetime_secs: progress.lifetime_secs.saturating_add(self.active_secs),
            best: progress.best.max(self.progress.best),
            achievements: progress.achievements | self.progress.achievements,
            days: progress.days,
            link: progress.link,
            options: progress.options,
            page: progress.page.min(7),
            left_keys: progress.left_keys.saturating_add(self.progress.left_keys),
            right_keys: progress.right_keys.saturating_add(self.progress.right_keys),
            gesture_rate: progress.gesture_rate.min(3),
        };
        self.last_speed_notice = self.progress.best;
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn reset(&mut self, now: u32) {
        if self.day_clock.is_some() {
            self.advance(now);
        }
        let revision = self.revision.wrapping_add(1);
        let link = self.progress.link;
        let options = self.progress.options;
        let rate = self.progress.gesture_rate;
        let clock = self.day_clock;
        let held = self.held;
        *self = Self::new();
        self.held = held;
        self.live_peak = self.live_matrix().0.count_ones() as u8;
        if let Some((day, ms)) = clock {
            self.set_clock(day, ms);
        }
        self.progress.link = link;
        self.progress.options = options;
        self.progress.gesture_rate = rate;
        self.last_tick = now;
        self.revision = revision;
    }
    pub fn take_notification(&mut self) -> bool {
        core::mem::take(&mut self.notification)
    }
    fn notify(&mut self, kind: u8, value: u32, now: u32) {
        if duration() == 0 {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        if self.award.kind == 0 {
            self.notification = true;
            self.award = Award { kind, value };
            self.award_at = now;
            return;
        }
        if kind == 3 {
            if let Some(existing) = self.queue[..self.queue_len as usize]
                .iter_mut()
                .find(|award| award.kind == 3)
            {
                existing.value = value;
                return;
            }
        }
        if self.queue_len == 8 {
            // Preserve level/unlock notifications over noisy record-speed notices.
            if let Some(index) = self.queue.iter().position(|award| award.kind == 3) {
                for i in index..7 {
                    self.queue[i] = self.queue[i + 1];
                }
                self.queue_len = 7;
            } else {
                return;
            }
        }
        self.queue[self.queue_len as usize] = Award { kind, value };
        self.queue_len += 1;
    }
    fn achievements(&mut self, now: u32) {
        let values = [
            self.progress.total >= 1000,
            self.progress.total >= 1_000_000,
            self.progress.best >= 60,
            self.progress.best >= 100,
            self.progress.lifetime_secs >= 3600,
            level(self.progress.total) >= 100,
            level(self.progress.total) >= 5,
            level(self.progress.total) >= 10,
        ];
        for (index, achieved) in values.into_iter().enumerate() {
            let bit = 1 << index;
            if achieved && self.progress.achievements & bit == 0 {
                self.progress.achievements |= bit;
                self.notify(4, index as u32 + 1, now);
            }
        }
    }
    // A caller can capture its timestamp before awaiting I/O. Use modular
    // ordering so that a late snapshot never looks like 49 days of idle.
    fn ordered(&self, now: u32) -> u32 {
        if now.wrapping_sub(self.last_tick) > i32::MAX as u32 {
            self.last_tick
        } else {
            now
        }
    }
    pub fn set_clock(&mut self, day: u16, ms: u32) {
        if day == 0 || ms >= 86400000 {
            return;
        }
        if self.day_clock.map(|v| v.0) != Some(day) {
            // Skip a partially filled bucket containing undated/previous-day input.
            self.daily_buckets = 59
                + u8::from(
                    self.minute_remainder != 0 || self.minute[self.minute_slot as usize] != 0,
                );
            self.daily_active_ms = 0;
            self.text_day = None;
        }
        self.day_clock = Some((day, ms));
    }
    // Allocate a slot only on an actual key or character. Merely keeping the
    // board powered or receiving a time sync must not evict four active days.
    fn active_day(&mut self) -> Option<&mut Day> {
        let day = self.day_clock?.0;
        if self.progress.days[0].day != day {
            if let Some(i) = self.progress.days.iter().position(|v| v.day == day) {
                self.progress.days[..=i].rotate_right(1);
            } else {
                self.progress.days.rotate_right(1);
                self.progress.days[0] = Day { day, ..Day::EMPTY };
            }
        }
        Some(&mut self.progress.days[0])
    }
    pub fn dated(&self) -> bool {
        self.day_clock.is_some()
    }
    pub fn advance(&mut self, now: u32) {
        let now = self.ordered(now);
        let elapsed = now.wrapping_sub(self.last_tick);
        self.idle_ms = self.idle_ms.saturating_add(elapsed);
        // Retire one-shot gestures permanently, independently of physical holds.
        for side in 0..2 {
            if now.wrapping_sub(self.paw_time[side]) >= PAW_MS {
                self.paw_known &= !(1 << side);
            }
        }
        if now.wrapping_sub(self.action_at) >= action_duration(self.action) {
            self.action = 0;
        }
        if self.has_text {
            let age = self.last_tick.wrapping_sub(self.last_text);
            let active = elapsed.min(ACTIVE_MS.saturating_sub(age));
            if age.saturating_add(elapsed) >= ACTIVE_MS {
                self.has_text = false;
                self.combo = 0;
            }
            let sum = self.active_remainder + active;
            let secs = sum / 1000;
            self.active_remainder = sum % 1000;
            self.active_secs = self.active_secs.saturating_add(secs);
            if let Some((day, ms)) = self.day_clock
                && self.progress.days[0].day == day
                && self.progress.days[0].chars != 0
                && self.text_day == Some(day)
            {
                self.daily_active_ms += active.min(86400000 - ms);
                let d = &mut self.progress.days[0];
                d.seconds = d
                    .seconds
                    .saturating_add(self.daily_active_ms / 1000)
                    .min(86400);
                self.daily_active_ms %= 1000;
            }
            self.progress.lifetime_secs = self.progress.lifetime_secs.saturating_add(secs);
            if secs != 0 {
                self.revision = self.revision.wrapping_add(1);
            }
        }
        self.last_tick = now;
        let remainder = self.minute_remainder;
        let sum = self.minute_remainder as u64 + elapsed as u64;
        let steps = sum / 1000;
        self.minute_remainder = (sum % 1000) as u32;
        let completed = self.minute_elapsed / 1000;
        self.minute_elapsed = self.minute_elapsed.saturating_add(elapsed).min(60_000);
        // Complete the earliest eligible window BEFORE expiring older buckets.
        // No keys occurred during this gap, so later windows cannot be faster.
        let mut candidate = 0;
        for offset in 1..=steps.min(61) {
            self.minute_slot = (self.minute_slot + 1) % 61;
            let slot = self.minute_slot as usize;
            self.minute_sum -= self.minute[slot] as u32;
            self.minute[slot] = 0;
            if completed + offset as u32 >= 60 {
                candidate = candidate.max(self.minute_sum);
            }
            if let Some((day, ms)) = self.day_clock
                && offset as u32 * 1000 - remainder <= 86400000 - ms
            {
                if self.daily_buckets > 0 {
                    self.daily_buckets -= 1;
                } else if self.progress.days[0].day == day {
                    let d = &mut self.progress.days[0];
                    let wpm = (self.minute_sum / 5).min(u16::MAX as u32) as u16;
                    if wpm > d.peak {
                        d.peak = wpm;
                        self.revision = self.revision.wrapping_add(1);
                    }
                }
            }
        }
        if steps > 61 {
            self.minute_slot = ((self.minute_slot as u64 + steps - 61) % 61) as u8;
        }
        if candidate != 0 {
            let wpm = (candidate / 5).min(u16::MAX as u32) as u16;
            self.session_best = self.session_best.max(wpm);
            if wpm > self.progress.best {
                self.progress.best = wpm;
                self.revision = self.revision.wrapping_add(1);
                if wpm >= self.last_speed_notice.saturating_add(5) {
                    self.last_speed_notice = wpm;
                    self.notify(3, wpm as u32, now);
                }
            }
        }
        if let Some((day, ms)) = self.day_clock {
            let sum = u64::from(ms) + u64::from(elapsed);
            self.set_clock(
                day.saturating_add((sum / 86400000) as u16),
                (sum % 86400000) as u32,
            );
        }
        if self.award.kind != 0 && now.wrapping_sub(self.award_at) >= duration() {
            self.revision = self.revision.wrapping_add(1);
            self.award = Award { kind: 0, value: 0 };
            if self.queue_len != 0 {
                self.award = self.queue[0];
                self.notification = true;
                for index in 1..self.queue_len as usize {
                    self.queue[index - 1] = self.queue[index];
                }
                self.queue_len -= 1;
                self.award_at = now;
            }
        }
        self.achievements(now);
    }
    pub fn resync_key(&mut self, row: u8, col: u8, pressed: bool, time: u32) {
        if row >= 10 || col >= 6 {
            return;
        }
        self.advance(time);
        let bit = 1u64 << (row * 6 + col);
        if pressed {
            self.held |= bit;
            self.live_peak = self.live_peak.max(self.live_matrix().0.count_ones() as u8);
        } else {
            self.held &= !bit;
        }
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn key(&mut self, row: u8, col: u8, pressed: bool, now: u32) {
        let now = self.ordered(now);
        self.advance(now);
        if row >= 10 || col >= 6 {
            return;
        }
        let bit = 1u64 << (row as usize * 6 + col as usize);
        let was_down = self.held & bit != 0;
        if was_down != pressed {
            self.revision = self.revision.wrapping_add(1);
        }
        if pressed {
            self.held |= bit;
            self.live_peak = self.live_peak.max(self.live_matrix().0.count_ones() as u8);
            if !was_down {
                let count = &mut self.heat[row as usize * 6 + col as usize];
                *count = count.saturating_add(1);
                if let Some(d) = self.active_day() {
                    d.presses = d.presses.saturating_add(1);
                }
                self.progress.physical = self.progress.physical.saturating_add(1);
                self.session_physical = self.session_physical.saturating_add(1);
                let side = usize::from(row >= 5);
                // Matrix columns run from the outer edge towards the thumb on both halves.
                let finger = if row % 5 == 4 {
                    4
                } else {
                    [0, 0, 1, 2, 3, 3][col as usize]
                };
                let count = &mut self.fingers[side * 5 + finger];
                *count = count.saturating_add(1);
                let count = if side == 0 {
                    &mut self.progress.left_keys
                } else {
                    &mut self.progress.right_keys
                };
                *count = count.saturating_add(1);
                self.paw_time[side] = now;
                self.paw_known |= 1 << side;
                self.idle_ms = 0;
            }
        } else {
            self.held &= !bit;
        }
    }
    pub fn encoder(&mut self, id: u8, clockwise: bool, pressed: bool, now: u32) {
        let now = self.ordered(now);
        self.advance(now);
        if !pressed {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.idle_ms = 0;
        self.action = if clockwise { 3 } else { 4 };
        self.action_at = now;
        let side = usize::from(id != 0);
        self.paw_time[side] = now;
        self.paw_known |= 1 << side;
    }
    pub fn record(&mut self, usage: u8, text: bool, now: u32) {
        let now = self.ordered(now);
        self.advance(now);
        if usage == 44 || usage == 42 {
            self.action = if usage == 44 { 1 } else { 2 };
            self.action_at = now;
        }
        if text || usage == 44 || usage == 42 {
            self.revision = self.revision.wrapping_add(1);
        }
        if !text {
            return;
        }
        let previous_level = level(self.progress.total);
        let previous_unlock = unlocked(self.progress.total);
        if let Some(d) = self.active_day() {
            d.chars = d.chars.saturating_add(1);
        }
        self.progress.total = self.progress.total.saturating_add(1);
        self.session = self.session.saturating_add(1);
        let slot = self.minute_slot as usize;
        let old = self.minute[slot];
        self.minute[slot] = old.saturating_add(1);
        self.minute_sum += (self.minute[slot] - old) as u32;
        self.combo = self.combo.saturating_add(1);
        self.combo_best = self.combo_best.max(self.combo);
        self.has_text = true;
        self.last_text = now;
        self.text_day = self.day_clock.map(|v| v.0);
        self.idle_ms = 0;
        if unlocked(self.progress.total) > previous_unlock {
            self.notify(2, unlocked(self.progress.total) as u32, now);
        } else if level(self.progress.total) > previous_level {
            self.notify(1, level(self.progress.total), now);
        }
        self.achievements(now);
    }
    pub fn change_page(&mut self, next: bool) {
        self.progress.page = if next {
            (self.progress.page + 1) % 8
        } else {
            (self.progress.page + 7) % 8
        };
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn reset_peak(&mut self) {
        self.live_peak = self.live_matrix().0.count_ones() as u8;
    }
    pub fn live_matrix(&self) -> (u64, u8) {
        // Two 5x6 halves. Exclude the two encoder switches.
        (self.held & (0x1fff_ffff | (0x1fff_ffffu64 << 30)), self.live_peak)
    }
    pub fn release_right(&mut self) {
        self.held &= (1u64 << 30) - 1;
        self.paw_known &= 1;
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn snapshot(&mut self, now: u32) -> Snapshot {
        let now = self.ordered(now);
        self.advance(now);
        let held_paws =
            u8::from(self.held & ((1u64 << 30) - 1) != 0) | (u8::from(self.held >> 30 != 0) << 1);
        let age = |side: usize| {
            if self.paw_known & (1 << side) != 0 {
                now.wrapping_sub(self.paw_time[side]).min(255) as u8
            } else {
                255
            }
        };
        let left = age(0);
        let right = age(1);
        let paws =
            held_paws | u8::from((left as u32) < PAW_MS) | (u8::from((right as u32) < PAW_MS) << 1);
        let action_age = now.wrapping_sub(self.action_at);
        let action = if action_age < action_duration(self.action) {
            self.action
        } else {
            0
        };
        let award = self.award.kind;
        Snapshot {
            fingers: self.fingers,
            left_keys: self.progress.left_keys,
            right_keys: self.progress.right_keys,
            gesture_rate: self.progress.gesture_rate,
            combo: self.combo,
            combo_best: self.combo_best,
            session_best: self.session_best,
            physical: self.progress.physical,
            session_physical: self.session_physical,
            total: self.progress.total,
            session: self.session,
            active_secs: self.active_secs,
            lifetime_secs: self.progress.lifetime_secs,
            best: self.progress.best,
            paws,
            action,
            idle_ms: self.idle_ms,
            award,
            award_value: if award != 0 { self.award.value } else { 0 },
            page: self.progress.page,
            action_ms: if action != 0 { action_age as u16 } else { 0 },
            award_ms: if award != 0 {
                now.wrapping_sub(self.award_at).min(u16::MAX as u32) as u16
            } else {
                0
            },
            level: level(self.progress.total),
            xp: self.progress.total % LEVEL_KEYS,
            xp_next: LEVEL_KEYS,
            achievements: self.progress.achievements as u32,
            held_paws,
            paw_left_ms: left,
            paw_right_ms: right,
        }
    }
}

/// Age a received snapshot locally; held paws stay up until the next event,
/// while short pulses/actions/toasts expire even with no new BLE packets.
pub fn age_snapshot(mut snapshot: Snapshot, elapsed: u32) -> Snapshot {
    snapshot.idle_ms = snapshot.idle_ms.saturating_add(elapsed);
    snapshot.paw_left_ms = (snapshot.paw_left_ms as u32)
        .saturating_add(elapsed)
        .min(255) as u8;
    snapshot.paw_right_ms = (snapshot.paw_right_ms as u32)
        .saturating_add(elapsed)
        .min(255) as u8;
    snapshot.paws = snapshot.held_paws
        | u8::from((snapshot.paw_left_ms as u32) < PAW_MS)
        | (u8::from((snapshot.paw_right_ms as u32) < PAW_MS) << 1);
    if snapshot.action != 0 {
        let age = (snapshot.action_ms as u32).saturating_add(elapsed);
        if age >= action_duration(snapshot.action) {
            snapshot.action = 0;
            snapshot.action_ms = 0;
        } else {
            snapshot.action_ms = age as u16;
        }
    }
    if snapshot.award != 0 {
        let age = (snapshot.award_ms as u32).saturating_add(elapsed);
        if age >= duration() {
            snapshot.award = 0;
            snapshot.award_value = 0;
            snapshot.award_ms = 0;
        } else {
            snapshot.award_ms = age as u16;
        }
    }
    snapshot
}

/// Atomic page-dependent progress mirror. Incomplete/stale generations never apply.
pub struct RemoteRx {
    pub extended: bool,
    pub fingers_supported: bool,
    epoch: Option<u16>,
    mask: u8,
    snapshot: Snapshot,
    received: u32,
}
impl RemoteRx {
    pub const fn new() -> Self {
        Self {
            extended: false,
            fingers_supported: false,
            epoch: None,
            mask: 0,
            snapshot: Snapshot {
                fingers: [0; 10],
                left_keys: 0,
                right_keys: 0,
                gesture_rate: 0,
                session_best: 0,
                combo: 0,
                combo_best: 0,
                physical: 0,
                session_physical: 0,
                total: 0,
                session: 0,
                active_secs: 0,
                lifetime_secs: 0,
                best: 0,
                paws: 0,
                action: 0,
                idle_ms: 0,
                award: 0,
                award_value: 0,
                page: 0,
                action_ms: 0,
                award_ms: 0,
                level: 1,
                xp: 0,
                xp_next: LEVEL_KEYS,
                achievements: 0,
                held_paws: 0,
                paw_left_ms: 255,
                paw_right_ms: 255,
            },
            received: 0,
        }
    }
    fn begin(&mut self, epoch: u16) -> bool {
        if let Some(current) = self.epoch {
            if current != epoch {
                if epoch.wrapping_sub(current) as i16 <= 0 {
                    return false;
                }
                self.mask = 0;
                self.snapshot = Snapshot {
                    paw_left_ms: 255,
                    paw_right_ms: 255,
                    xp_next: LEVEL_KEYS,
                    ..Snapshot::default()
                };
                self.epoch = Some(epoch);
            }
        } else {
            self.epoch = Some(epoch);
        }
        true
    }
    pub fn core(&mut self, epoch: u16, value: Snapshot) -> Option<(Snapshot, u32)> {
        if !self.begin(epoch) || self.mask & 1 != 0 {
            return None;
        }
        self.snapshot.total = value.total;
        self.snapshot.session = value.session;
        self.snapshot.active_secs = value.active_secs;
        self.snapshot.lifetime_secs = value.lifetime_secs;
        self.snapshot.best = value.best;
        self.snapshot.achievements = value.achievements;
        self.snapshot.page = value.page.min(if self.fingers_supported {
            7
        } else if self.extended {
            6
        } else {
            3
        });
        self.snapshot.level = level(value.total);
        self.snapshot.xp = value.total % LEVEL_KEYS;
        self.mask |= 1;
        self.complete()
    }
    pub fn live(
        &mut self,
        epoch: u16,
        physical: u32,
        session_physical: u32,
        award: u8,
        value: u32,
        age: u16,
        now: u32,
    ) -> Option<(Snapshot, u32)> {
        if !self.begin(epoch) || self.mask & 2 != 0 {
            return None;
        }
        self.snapshot.physical = physical;
        self.snapshot.session_physical = session_physical;
        self.snapshot.award = if (1..=4).contains(&award) && (age as u32) < duration() {
            award
        } else {
            0
        };
        self.snapshot.award_value = if self.snapshot.award != 0 { value } else { 0 };
        self.snapshot.award_ms = if self.snapshot.award != 0 { age } else { 0 };
        self.received = now;
        self.mask |= 2;
        self.complete()
    }
    pub fn extra(
        &mut self,
        epoch: u16,
        left_keys: u32,
        right_keys: u32,
        combo: u32,
        combo_best: u32,
        session_best: u16,
    ) -> Option<(Snapshot, u32)> {
        if !self.extended
            || !self.begin(epoch)
            || self.mask & 4 != 0
            || self.mask == 3 && !matches!(self.snapshot.page, 1 | 4 | 5)
        {
            return None;
        }
        self.snapshot.left_keys = left_keys;
        self.snapshot.right_keys = right_keys;
        self.snapshot.combo = combo;
        self.snapshot.combo_best = combo_best;
        self.snapshot.session_best = session_best;
        self.mask |= 4;
        self.complete()
    }
    pub fn fingers(&mut self, epoch: u16, part: u8, counts: [u32; 5]) -> Option<(Snapshot, u32)> {
        if !self.fingers_supported
            || part > 1
            || !self.begin(epoch)
            || (self.mask & 1 != 0 && self.snapshot.page != 7)
        {
            return None;
        }
        let bit = 8 << part;
        if self.mask & bit != 0 {
            return None;
        }
        self.snapshot.fingers[part as usize * 5..part as usize * 5 + 5].copy_from_slice(&counts);
        self.mask |= bit;
        self.complete()
    }
    fn complete(&self) -> Option<(Snapshot, u32)> {
        (self.mask & 3 == 3
            && (!self.fingers_supported || self.snapshot.page != 7 || self.mask & 24 == 24)
            && (!self.extended || !matches!(self.snapshot.page, 1 | 4 | 5) || self.mask & 4 != 0))
            .then_some((self.snapshot, self.received))
    }
}

//! Fixed-size input merger for the single RIGHT matrix. The two transports
//! share an edge counter, not independent streams of presses and releases.
use heapless::Deque;

// Bits 30 and 31 represent the two directions of RIGHT's one EC11.
// A valid snapshot cannot hold both directions simultaneously.
pub const TIMEOUT: u64 = 100;
/// Only negotiated peers send fresh images every 80 ms while a key is held.
pub const HOLD_TIMEOUT: u64 = 480;
pub const REPAIR_MS: u64 = 80;
/// Even a suppressed wire-first press must advance an idle BLE heartbeat.
/// Never postpone a repair already in flight.
pub fn hold_deadline(due: u64, at: u64, pressed: bool, frame: Frame) -> u64 {
    if pressed && frame.held.count_ones() == 1 {
        due.min(at.saturating_add(REPAIR_MS))
    } else {
        due
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireOutcome {
    Accepted,
    Duplicate,
    Qualifying,
    Rejected,
}
impl WireOutcome {
    pub fn accepted(self) -> bool {
        matches!(self, Self::Accepted | Self::Duplicate)
    }
}
pub const HISTORY: usize = 8;
// LEFT has one matrix publisher. A ticket is assigned before waiting for
// channel space, so a blocked publication is also covered by the cutoff.
pub struct LeftQueue {
    published: u16,
    fresh: u16,
    ignored: u32,
}
impl LeftQueue {
    pub const fn new() -> Self {
        Self { published: 0, fresh: 0, ignored: 0 }
    }
    pub fn switch(&mut self) {
        self.fresh = 0;
    }
    pub fn publish(&mut self) -> u16 {
        self.published = self.published.wrapping_add(1) & 4095;
        self.fresh = (self.fresh + 1).min(2048);
        self.published
    }
    pub fn accept(&mut self, id: u8, down: bool, ticket: u16) -> bool {
        let bit = 1u32 << id;
        if down && self.published.wrapping_sub(ticket) & 4095 >= self.fresh {
            self.ignored |= bit;
            return false;
        }
        let keep = down || self.ignored & bit == 0;
        self.ignored &= !bit;
        keep
    }
}
pub fn valid(mask: u32) -> bool {
    mask >> 30 != 3
}
pub fn acknowledged(seq: u16, ack: u16) -> bool {
    ack.wrapping_sub(seq) < 0x8000
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub seq: u16,
    pub held: u32,
}
impl Frame {
    pub fn pack(self) -> [u8; 6] {
        let [a, b] = self.seq.to_le_bytes();
        let [c, d, e, f] = self.held.to_le_bytes();
        [a, b, c, d, e, f]
    }
    pub fn unpack([a, b, c, d, e, f]: [u8; 6]) -> Self {
        Self {
            seq: u16::from_le_bytes([a, b]),
            held: u32::from_le_bytes([c, d, e, f]),
        }
    }
}
/// Version 0x0935. Three spare bits per switch ID encode two independent
/// edge ages or release durations (ms + 1, zero for absent). A dropped notification can
/// therefore be repaired without comparing clocks on different MCUs.
pub fn timed_history(mut history: [u8; HISTORY], spans: [u16; 2]) -> [u8; HISTORY] {
    for (i, id) in history.iter_mut().enumerate() {
        *id = (*id & 31) | ((spans[i / 4] >> (3 * (i % 4))) as u8) << 5;
    }
    history
}
pub fn decode_history(mut history: [u8; HISTORY]) -> ([u8; HISTORY], [u16; 2]) {
    let mut spans = [0; 2];
    for (i, id) in history.iter_mut().enumerate() {
        spans[i / 4] |= u16::from(*id >> 5) << (3 * (i % 4));
        *id &= 31;
    }
    (history, spans)
}
pub fn route_fresh(at: u64, now: u64) -> bool {
    now.wrapping_sub(at) < 2000
}

pub struct Source {
    pressed_at: [u64; 32],
    last_up: u64,
    gap: u16,
    pub spans: [u16; 2],
    pub frame: Frame,
    pub history: [u8; HISTORY],
}
impl Source {
    pub const fn new() -> Self {
        Self {
            frame: Frame { seq: 0, held: 0 },
            history: [255; HISTORY],
            pressed_at: [0; 32],
            last_up: 0,
            gap: 0,
            spans: [0; 2],
        }
    }
    pub fn update(&mut self, row: u8, col: u8, pressed: bool) -> Frame {
        if row < 5 && col < 6 {
            return self.update_id(row * 6 + col, pressed);
        }
        self.frame
    }
    pub fn update_id(&mut self, id: u8, pressed: bool) -> Frame {
        self.update_at(id, pressed, 0)
    }
    // A held level also needs source-time evidence. A delayed pre-threshold
    // heartbeat must not fire a hold on arrival after the threshold.
    pub fn timing(&self, now: u64) -> [u16; 2] {
        let mut spans = self.spans;
        for (i, span) in spans.iter_mut().enumerate() {
            let id = self.history[i];
            if id < 30 && *span == 0 && self.frame.held & (1 << id) != 0 {
                *span = now.wrapping_sub(self.pressed_at[id as usize]).min(4094) as u16 + 1;
            }
        }
        spans
    }
    // RC9.57 only. Consecutive edges of one key have complementary
    // levels. A fresh re-press carries [gap, previous hold], its release
    // carries [hold, gap]. Thus losing either event still preserves the
    // gap. Later heartbeats revert to [age, 0] to confirm real holds.
    pub fn timing57(&self, now: u64) -> [u16; 2] {
        let mut spans = self.timing(now);
        let id = self.history[0];
        if id < 30 && self.history[1] == id {
            if self.frame.held & (1 << id) == 0 {
                spans[1] = self.gap;
            } else if spans[0] <= 40 {
                spans[0] = self.gap;
            } else {
                spans[1] = 0;
            }
        }
        spans
    }
    pub fn update_at(&mut self, id: u8, pressed: bool, at: u64) -> Frame {
        if id < 32 {
            let bit = 1 << id;
            if (self.frame.held & bit != 0) != pressed {
                self.spans[1] = self.spans[0];
                let start = &mut self.pressed_at[id as usize];
                self.spans[0] = if pressed {
                    self.gap = if self.history[0] == id {
                        at.wrapping_sub(self.last_up).min(4094) as u16 + 1
                    } else { 0 };
                    *start = at;
                    0
                } else {
                    self.last_up = at;
                    at.wrapping_sub(*start).min(4094) as u16 + 1
                };
                self.frame.held ^= bit;
                self.frame.seq = self.frame.seq.wrapping_add(1);
                self.history.rotate_right(1);
                self.history[0] = id;
            }
        }
        self.frame
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Edge {
    pub id: u8,
    pub down: bool,
    pub resync: bool,
}

fn consistent(base: Frame, snap: Frame, history: [u8; HISTORY]) -> bool {
    let count = snap.seq.wrapping_sub(base.seq) as usize;
    if count > HISTORY {
        return false;
    }
    let mut mask = base.held;
    for &id in history[..count].iter().rev() {
        if id >= 32 {
            return false;
        }
        mask ^= 1 << id;
        if !valid(mask) {
            return false;
        }
    }
    mask == snap.held
}

pub struct Router {
    pub cookie: u16,
    pub ble: bool,
    pub wire_count: u32,
    pub radio_count: u16,
    pub route: u8,
    route_at: u64,
    observed_at: u64,
    // Preserve the last accepted sequence across brief carrier loss.
    // The full 16-bit ordering becomes ambiguous after a long separation.
    fence_cookie: u16,
    frame: Frame,
    last: Option<u64>,
    gap_since: Option<u64>,
    qualified: bool,
    qualifying: bool,
    candidate: Option<Frame>,
    replacement: Option<(u16, u64, Frame)>,
    last_radio: Option<u64>,
    confirmed_at: Option<u64>,
    handoff_until: u64,
    watchdog: bool,
    synced: bool,
    queue: Deque<u8, 64>,
    // A switch fences the current FIFO prefix, including a publisher
    // blocked on the keyboard channel. No truncated session counter.
    old_prefix: u8,
    old_held: u32,
    published: u16,
    fresh: u16,
    ignored: u32,
    current: u32,
    // Same horizon as the transport journal. Older queued edges still
    // unwind in order, but cannot borrow a newer release's timestamp.
    durations: [u16; HISTORY],
    // The subscriber consumes presses in ticket order. Include the
    // blocked publisher and the currently dispatched message.
    press_gaps: [u16; 20],
    gaps: [u16; 2],
    ages: [(u8, u16); 2],
    spans: [u16; 2],
    delivered: u32,
}
impl Router {
    pub const fn new() -> Self {
        Self {
            cookie: 0,
            ble: false,
            wire_count: 0,
            radio_count: 0,
            route: 0,
            route_at: 0,
            observed_at: 0,
            fence_cookie: 0,
            frame: Frame { seq: 0, held: 0 },
            last: None,
            gap_since: None,
            qualified: false,
            qualifying: false,
            candidate: None,
            replacement: None,
            last_radio: None,
            confirmed_at: None,
            handoff_until: 0,
            watchdog: false,
            synced: false,
            queue: Deque::new(),
            old_prefix: 0,
            old_held: 0,
            published: 0,
            fresh: 0,
            ignored: 0,
            current: 0,
            durations: [0; HISTORY],
            press_gaps: [0; 20],
            gaps: [0; 2],
            ages: [(255, 0); 2],
            spans: [0; 2],
            delivered: 0,
        }
    }
    pub fn recent_route(&self, now: u64) -> u8 {
        if route_fresh(self.route_at, now)
            && ((self.route == 1 && self.ble) || (self.route == 2 && self.active(now)))
        {
            self.route
        } else {
            0
        }
    }
    pub fn active(&self, now: u64) -> bool {
        self.qualified && self.last.is_some_and(|t| now.saturating_sub(t) < TIMEOUT)
    }
    pub fn expiry(&self) -> Option<u64> {
        if !self.synced {
            return None;
        }
        if !self.ble {
            return self.last.map(|t| t + TIMEOUT);
        }
        if !self.watchdog || self.frame.held == 0 {
            return None;
        }
        self.last_radio.map(|t| {
            (t + HOLD_TIMEOUT)
                .max(self.last.map_or(0, |w| w + TIMEOUT))
                .max(self.handoff_until)
        })
    }
    pub fn right_confirmed(&self, row: u8, col: u8, since: u64) -> bool {
        if !(5..10).contains(&row) || col >= 6 || (self.ble && !self.watchdog) {
            return true;
        }
        let bit = 1u32 << ((row - 5) * 6 + col);
        self.synced && self.frame.held & bit != 0 && self.confirmed_at.is_some_and(|t| t >= since)
    }
    pub fn hold_ready(&self, row: u8, col: u8, since: u64, threshold: u64) -> bool {
        if !self.right_confirmed(row, col, since) {
            return false;
        }
        if !(5..10).contains(&row) || col >= 6 || threshold > 4094 {
            return true;
        }
        let id = (row - 5) * 6 + col;
        self.ages
            .iter()
            .find(|(k, _)| *k == id)
            .is_none_or(|&(_, span)| u64::from(span) > threshold)
    }

    pub fn watch(&mut self, enabled: bool) {
        self.watchdog = enabled;
    }
    pub fn tick(&mut self, now: u64) {
        if self.ble && self.expiry().is_some_and(|t| now >= t) {
            // BLE can remain logically connected for seconds after loss of power.
            self.reconcile(0);
            self.synced = false;
            self.qualified = false;
            self.last = None;
            self.candidate = None;
        } else if !self.ble && self.synced && !self.active(now) {
            self.reconcile(0);
            self.synced = false;
            self.qualified = false;
        }
    }
    pub fn disconnect(&mut self, now: u64) {
        self.ble = false;
        self.route = 0;
        self.replacement = None;
        self.tick(now);
    }
    // Suppress a replayed offline tap if this same physical edge (or a
    // newer one) already arrived through TRRS during the BLE outage.
    pub fn discover(&mut self, cookie: u16, now: u64) {
        self.tick(now);
        if cookie != 0 && !self.ble && !self.active(now) && cookie != self.cookie {
            self.last = None;
            self.qualified = false;
            self.candidate = None;
            self.route = 0;
            self.cookie = cookie;
        }
    }
    pub fn disable_wire(&mut self, now: u64) {
        self.route = 0;
        self.replacement = None;
        self.last = None;
        self.qualified = false;
        self.tick(now);
        if !self.ble {
            self.cookie = 0;
        }
    }
    pub fn already_seen(&self, cookie: u16, snap: Frame) -> bool {
        cookie != 0
            && cookie == self.cookie
            && acknowledged(snap.seq.wrapping_sub(1), self.frame.seq)
    }
    pub fn hello(&mut self, cookie: u16, snap: Frame, now: u64) {
        if cookie == 0 || !valid(snap.held) {
            return;
        }
        self.tick(now);
        self.gap_since = None;
        self.ages = [(255, 0); 2];
        self.replacement = None;
        self.last_radio = Some(now);
        self.candidate = None;
        if cookie != self.cookie {
            self.last = None;
            self.qualified = false;
            self.cookie = cookie;
            self.route = 0;
        } else if self.fence_cookie == cookie
            && (self.active(now)
                || self
                    .confirmed_at
                    .is_some_and(|t| now.saturating_sub(t) < 5000))
            && snap.seq.wrapping_sub(self.frame.seq) >= 0x8000
        {
            // A queued Hello may arrive after the 100 ms wire lease.
            // Keep the accepted sequence even after releasing a timed-out hold.
            self.ble = true;
            return;
        }
        self.ble = true;
        self.fence_cookie = cookie;
        self.confirmed_at = Some(now);
        self.synced = true;
        self.reconcile(snap.held);
        self.frame.seq = snap.seq;
    }
    pub fn radio(&mut self, snap: Frame) {
        if !self.ble || !valid(snap.held) {
            return;
        }
        let delta = snap.seq.wrapping_sub(self.frame.seq);
        if delta == 0 || delta >= 0x8000 {
            return;
        }
        let changed = snap.held ^ self.frame.held;
        if delta == 1 && changed.count_ones() == 1 {
            self.toggle(changed.trailing_zeros() as u8, false, false);
        } else {
            // A missed notification must not keep an old modifier held.
            self.reconcile(snap.held);
        }
        self.frame.seq = snap.seq;
    }
    /// A fresh duplicate is useful only if it matches the full image.
    /// Stale or inconsistent reports must not keep an old modifier alive.
    pub fn timed_radio(&mut self, now: u64, snap: Frame, packed: [u8; HISTORY]) {
        let (history, spans) = decode_history(packed);
        self.spans = spans;
        self.observe_radio(now, snap, history);
        if self.ble && self.synced && self.frame == snap {
            self.ages = [(history[0], spans[0]), (history[1], spans[1])];
        }
        self.spans = [0; 2];
    }
    fn unpack57(&mut self, snap: Frame, packed: [u8; HISTORY]) -> [u8; HISTORY] {
        let (history, mut spans) = decode_history(packed);
        let id = history[0];
        if id < 30 && history[1] == id {
            if snap.held & (1 << id) == 0 {
                self.gaps[1] = core::mem::take(&mut spans[1]);
            } else if spans[1] != 0 {
                self.gaps[0] = core::mem::take(&mut spans[0]);
            }
        }
        timed_history(history, spans)
    }
    pub fn radio57(&mut self, now: u64, snap: Frame, packed: [u8; HISTORY]) {
        let packed = self.unpack57(snap, packed);
        self.timed_radio(now, snap, packed);
        self.gaps = [0; 2];
    }
    pub fn wire57(&mut self, now: u64, cookie: u16, snap: Frame, packed: [u8; HISTORY]) -> WireOutcome {
        let packed = self.unpack57(snap, packed);
        let outcome = self.timed_wire(now, cookie, snap, packed);
        self.gaps = [0; 2];
        outcome
    }
    pub fn timed_wire(
        &mut self,
        now: u64,
        cookie: u16,
        snap: Frame,
        packed: [u8; HISTORY],
    ) -> WireOutcome {
        let (history, spans) = decode_history(packed);
        self.spans = spans;
        let result = self.receive_wire(now, cookie, snap, history);
        if result.accepted() {
            self.ages = [(history[0], spans[0]), (history[1], spans[1])];
        }
        self.spans = [0; 2];
        result
    }
    pub fn observe_radio(&mut self, now: u64, snap: Frame, history: [u8; HISTORY]) {
        if !self.ble || !valid(snap.held) || snap.seq.wrapping_sub(self.frame.seq) >= 0x8000 {
            return;
        }
        self.observed_at = now;
        if !self.synced {
            self.reconcile(snap.held);
            self.frame.seq = snap.seq;
            self.synced = true;
            self.candidate = None;
        } else {
            self.radio_history(snap, history);
        }
        if self.frame == snap {
            self.confirmed_at = Some(now);
            self.replacement = None;
            self.last_radio = Some(now);
        }
    }
    /// A periodic full snapshot repairs a dropped last release or FIFO gap.
    pub fn radio_history(&mut self, snap: Frame, history: [u8; HISTORY]) {
        if !self.ble || !valid(snap.held) {
            return;
        }
        let n = snap.seq.wrapping_sub(self.frame.seq) as usize;
        if n == 0 || n >= 0x8000 {
            return;
        }
        if n <= HISTORY && (self.watchdog || n <= 3 || history[3] != 255) {
            let mut mask = self.frame.held;
            for &id in history[..n].iter().rev() {
                if id >= 32 {
                    return;
                }
                mask ^= 1 << id;
                if !valid(mask) {
                    return;
                }
            }
            if mask != snap.held {
                return;
            }
            #[cfg(target_arch = "arm")]
            if n > 1 {
                crate::panda_link::repaired((n - 1) as u16);
            }
            for (i, &id) in history[..n].iter().enumerate().rev() {
                self.edge(id, false, false, i);
            }
            self.frame.seq = snap.seq;
        } else {
            self.radio(snap);
        }
    }
    pub fn wire(&mut self, now: u64, cookie: u16, snap: Frame, history: [u8; HISTORY]) -> bool {
        self.receive_wire(now, cookie, snap, history).accepted()
    }
    pub fn receive_wire(
        &mut self,
        now: u64,
        cookie: u16,
        snap: Frame,
        history: [u8; HISTORY],
    ) -> WireOutcome {
        self.tick(now);
        // A powered-off RIGHT can remain logically connected until BLE
        // supervision fires. Never retire it on a single discovery response.
        if self.ble && self.watchdog && cookie != 0 && cookie != self.cookie && valid(snap.held) {
            if self.active(now)
                || self
                    .last_radio
                    .is_none_or(|t| now.saturating_sub(t) < HOLD_TIMEOUT)
                || now < self.handoff_until
            {
                return WireOutcome::Rejected;
            }
            let Some((tag, at, base)) = self.replacement.replace((cookie, now, snap)) else {
                return WireOutcome::Qualifying;
            };
            if tag != cookie || now <= at || now - at >= TIMEOUT {
                return WireOutcome::Qualifying;
            }
            if !consistent(base, snap, history) {
                self.replacement = None;
                return WireOutcome::Rejected;
            }
            self.disconnect(now);
            self.discover(cookie, now);
            self.candidate = Some(base);
            self.last = Some(at);
            self.last_radio = None;
            self.confirmed_at = None;
            self.handoff_until = 0;
            self.watchdog = false;
        }
        if !self.active(now) && self.route == 2 {
            self.route = 0;
        }
        self.observed_at = now;
        let duplicate = self.synced && self.frame == snap;
        let first = self.frame.held == 0 && snap.held != 0;
        if self.merge_wire(now, cookie, snap, history) {
            self.fence_cookie = cookie;
            self.replacement = None;
            self.confirmed_at = Some(now);
            if first && self.ble && self.watchdog {
                // With a stale idle image, allow up to three heartbeat slots
                // for the radio to confirm the new hold. Duplicates cannot
                // extend this grace period indefinitely.
                self.handoff_until = now + REPAIR_MS * 3;
            }
            if duplicate {
                WireOutcome::Duplicate
            } else {
                WireOutcome::Accepted
            }
        } else if self.qualifying {
            WireOutcome::Qualifying
        } else {
            WireOutcome::Rejected
        }
    }
    fn merge_wire(&mut self, now: u64, cookie: u16, snap: Frame, history: [u8; HISTORY]) -> bool {
        self.qualifying = false;
        if cookie == 0 || cookie != self.cookie || !valid(snap.held) {
            return false;
        }
        let delta = snap.seq.wrapping_sub(self.frame.seq);
        if self.synced && (delta >= 0x8000 || delta == 0 && snap.held != self.frame.held) {
            return false;
        }
        let n = delta as usize;
        if self.synced && n <= HISTORY && !consistent(self.frame, snap, history) {
            return false;
        }
        if !self.active(now) {
            self.gap_since = None;
        }
        self.qualified = self.last.is_some_and(|t| now.saturating_sub(t) < TIMEOUT);
        self.last = Some(now);
        if !self.qualified {
            self.qualifying = true;
            self.candidate = (!self.synced).then_some(snap);
            return false;
        }
        // Never publish the discovery frame on its own. Validate the entire
        // transition chain first, including quick presses between the polls.
        if !self.synced
            && let Some(base) = self.candidate.take()
        {
            let count = snap.seq.wrapping_sub(base.seq) as usize;
            if count <= HISTORY {
                if !consistent(base, snap, history) {
                    self.qualified = false;
                    self.last = None;
                    return false;
                }
                self.reconcile(base.held);
                #[cfg(target_arch = "arm")]
                if count > 1 {
                    crate::panda_link::repaired((count - 1) as u16);
                }
                for (i, &id) in history[..count].iter().enumerate().rev() {
                    self.edge(id, false, true, i);
                }
                self.frame.seq = snap.seq;
                self.synced = true;
                return true;
            }
        }
        if !self.synced || n > HISTORY {
            if self.ble {
                // Briefly prefer the ordered radio FIFO over a lossy chord
                // reconstruction. Never defer held-state repair indefinitely.
                let first = *self.gap_since.get_or_insert(now);
                if now.saturating_sub(first) < 32 {
                    self.qualifying = true;
                    // Carrier is healthy, but these edges are not committed.
                    // Do not ACK them or the preferred-wire peer may drop its BLE copy.
                    return false;
                }
            }
            self.reconcile(snap.held);
            self.synced = true;
        } else {
            #[cfg(target_arch = "arm")]
            if n > 1 {
                crate::panda_link::repaired((n - 1) as u16);
            }
            for (i, &id) in history[..n].iter().enumerate().rev() {
                self.edge(id, false, true, i);
            }
        }
        self.gap_since = None;
        self.frame.seq = snap.seq;
        true
    }
    fn reconcile(&mut self, target: u32) {
        // Apply releases before restoring holds. Do not count recovered holds as typing.
        for mut bits in [self.frame.held & !target, target & !self.frame.held] {
            while bits != 0 {
                self.toggle(bits.trailing_zeros() as u8, true, false);
                bits &= bits - 1;
            }
        }
    }
    fn toggle(&mut self, id: u8, recovery: bool, wire: bool) {
        self.edge(id, recovery, wire, HISTORY);
    }
    fn edge(&mut self, id: u8, recovery: bool, wire: bool, index: usize) {
        self.ages = [(255, 0); 2];
        self.frame.held ^= 1 << id;
        let down = self.frame.held & (1 << id) != 0;
        if !down {
            self.old_held &= !(1 << id);
        }
        if !recovery && down {
            self.route_at = self.observed_at;
            self.route = if wire { 2 } else { 1 };
            if id < 30 && !wire {
                self.radio_count = self.radio_count.wrapping_add(1);
            }
        }
        if wire && down && id < 30 {
            self.wire_count = self.wire_count.saturating_add(1);
        }
        // The source is always one of 32 physical switches/encoder directions.
        // Store edge flags in unused bits instead of allocating a bool per flag.
        let packed = id | ((down as u8) << 5) | ((recovery as u8) << 6);
        #[cfg(target_arch = "arm")]
        {
            if recovery {
                crate::panda_link::repaired(1);
            }
            crate::panda_link::queue_depth((self.queue.len() + 1).min(64));
        }
        let duration = if down && id < 30 {
            self.gaps.get(index).copied().unwrap_or(0)
        } else if !down && id < 30 {
            self.spans.get(index).copied().unwrap_or(0)
        } else {
            0
        };
        if self.queue.push_back(packed).is_ok() {
            self.durations.rotate_right(1);
            self.durations[0] = duration;
        } else {
            #[cfg(target_arch = "arm")]
            crate::panda_link::queue_overflow();
            // Bounded overload recovery: reconcile against the last dispatched state.
            let goal = self.frame.held;
            self.queue.clear();
            self.frame.held = self.delivered;
            // Rebuild the old prefix first. A key released and pressed
            // again on the new host must not inherit the previous fence.
            self.reconcile(goal & (self.delivered | self.old_held));
            self.old_prefix = self.queue.len() as u8;
            self.reconcile(goal); // At most 32 edges into a fresh 64-entry queue.
        }
    }
    pub fn host_changed(&mut self) {
        self.old_held = self.frame.held;
        self.old_prefix = self.queue.len() as u8;
        self.fresh = 0;
        self.current = 0;
    }
    // Only the single publisher calls this. Old queued presses precede
    // every new press, including when a second switch races publication.
    pub fn publish_next(&mut self) -> Option<(Edge, u16)> {
        let old = self.old_prefix != 0;
        let (edge, span) = self.pop_timed()?;
        if !edge.down {
            return Some((edge, span));
        }
        // A down has no duration. Reuse those 12 bits for its FIFO ticket.
        // Count only fresh tickets, so host switches alone can never wrap.
        self.published = self.published.wrapping_add(1) & 4095;
        self.press_gaps.rotate_right(1);
        self.press_gaps[0] = span;
        if !old {
            self.fresh = (self.fresh + 1).min(2048);
        }
        Some((edge, self.published))
    }
    pub fn press_gap(&self, ticket: u16) -> u16 {
        self.press_gaps.get(usize::from(self.published.wrapping_sub(ticket) & 4095))
            .copied().unwrap_or(0)
    }
    pub fn accept_press(&mut self, id: u8, ticket: u16) -> bool {
        let bit = 1u32 << id;
        if self.published.wrapping_sub(ticket) & 4095 >= self.fresh {
            self.ignored |= bit;
            return false;
        }
        self.ignored &= !bit;
        self.current |= bit;
        true
    }
    // None drops the partner of a refused down. Some(true) unwinds
    // a real owner from the previous host without triggering a tap.
    pub fn accept_release(&mut self, id: u8) -> Option<bool> {
        let bit = 1u32 << id;
        let old = self.current & bit == 0;
        self.current &= !bit;
        if self.ignored & bit != 0 {
            self.ignored &= !bit;
            return None;
        }
        Some(old)
    }

    pub fn pop(&mut self) -> Option<Edge> {
        self.pop_timed().map(|(edge, _)| edge)
    }
    pub fn pop_timed(&mut self) -> Option<(Edge, u16)> {
        let packed = self.queue.pop_front()?;
        self.old_prefix = self.old_prefix.saturating_sub(1);
        let duration = self.durations.get(self.queue.len()).copied().unwrap_or(0);
        let edge = Edge {
            id: packed & 31,
            down: packed & 32 != 0,
            resync: packed & 64 != 0,
        };
        self.delivered ^= 1 << edge.id;
        Some((edge, duration))
    }
    pub fn pending(&self) -> bool {
        !self.queue.is_empty()
    }
}

/// The radio peer must have been observed on this host *before* going
/// offline. A new baseline cannot retroactively authorize an offline tap.
/// Permit at most one marker in the keyboard queue. Never replace its owner.
#[derive(Default)]
pub(super) struct WakeGate {
    previous: Option<(u16, u32)>,
    pending: Option<(u16, u32)>,
}
impl WakeGate {
    pub const fn new() -> Self {
        Self {
            previous: None,
            pending: None,
        }
    }
    pub fn observe(&mut self, peer: u16, generation: u32) -> bool {
        let session = (peer, generation);
        self.previous.replace(session) == Some(session) && peer != 0
    }
    pub fn reserve(&mut self, generation: u32) -> bool {
        if self.pending.is_some() || !self.previous.is_some_and(|(_, g)| g == generation) {
            return false;
        }
        self.pending = self.previous;
        true
    }
    pub fn consume(&mut self, peer: u16, generation: u32) -> bool {
        self.pending.take() == Some((peer, generation)) && peer != 0
    }
    pub fn disconnect(&mut self) {
        if self.pending.is_some() {
            // Keep the reservation until the old FIFO marker is drained.
            self.pending = Some((0, 0));
        }
    }
}

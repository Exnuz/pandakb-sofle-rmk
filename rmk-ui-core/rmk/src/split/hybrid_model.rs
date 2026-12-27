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
pub struct Source {
    pub frame: Frame,
    pub history: [u8; HISTORY],
}
impl Source {
    pub const fn new() -> Self {
        Self {
            frame: Frame { seq: 0, held: 0 },
            history: [255; HISTORY],
        }
    }
    pub fn update(&mut self, row: u8, col: u8, pressed: bool) -> Frame {
        if row < 5 && col < 6 {
            return self.update_id(row * 6 + col, pressed);
        }
        self.frame
    }
    pub fn update_id(&mut self, id: u8, pressed: bool) -> Frame {
        if id < 32 {
            let bit = 1 << id;
            if (self.frame.held & bit != 0) != pressed {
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
    queue: Deque<Edge, 64>,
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
            delivered: 0,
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
            self.cookie = cookie;
        }
    }
    pub fn disable_wire(&mut self, now: u64) {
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
        self.replacement = None;
        self.last_radio = Some(now);
        self.candidate = None;
        if cookie != self.cookie {
            self.last = None;
            self.qualified = false;
            self.cookie = cookie;
        } else if self.synced && self.active(now) && snap.seq.wrapping_sub(self.frame.seq) >= 0x8000
        {
            // Live wire may have overtaken the queued Hello image.
            self.ble = true;
            return;
        }
        self.ble = true;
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
    pub fn observe_radio(&mut self, now: u64, snap: Frame, history: [u8; HISTORY]) {
        if !self.ble || !valid(snap.held) || snap.seq.wrapping_sub(self.frame.seq) >= 0x8000 {
            return;
        }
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
            for &id in history[..n].iter().rev() {
                self.toggle(id, false, false);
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
                || self.last_radio.is_none_or(|t| now.saturating_sub(t) < HOLD_TIMEOUT)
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
        let duplicate = self.synced && self.frame == snap;
        let first = self.frame.held == 0 && snap.held != 0;
        if self.merge_wire(now, cookie, snap, history) {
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
                for &id in history[..count].iter().rev() {
                    self.toggle(id, false, true);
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
            for &id in history[..n].iter().rev() {
                self.toggle(id, false, true);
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
        self.frame.held ^= 1 << id;
        let down = self.frame.held & (1 << id) != 0;
        if !recovery && down {
            self.route = if wire { 2 } else { 1 };
            if id < 30 && !wire {
                self.radio_count = self.radio_count.wrapping_add(1);
            }
        }
        if wire && down && id < 30 {
            self.wire_count = self.wire_count.saturating_add(1);
        }
        if self
            .queue
            .push_back(Edge {
                id,
                down,
                resync: recovery,
            })
            .is_err()
        {
            // Bounded overload recovery: reconcile against the last dispatched state.
            let goal = self.frame.held;
            self.queue.clear();
            self.frame.held = self.delivered;
            self.reconcile(goal); // At most 32 edges into a fresh 64-entry queue.
        }
    }
    pub fn pop(&mut self) -> Option<Edge> {
        let edge = self.queue.pop_front()?;
        self.delivered ^= 1 << edge.id;
        Some(edge)
    }
    pub fn pending(&self) -> bool {
        !self.queue.is_empty()
    }
}

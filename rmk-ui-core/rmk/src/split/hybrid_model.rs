//! Fixed-size input merger for the single RIGHT matrix. The two transports
//! share an edge counter, not independent streams of presses and releases.
use heapless::Deque;

// Bits 30 and 31 represent the two directions of RIGHT's one EC11.
// A valid snapshot cannot hold both directions simultaneously.
pub const TIMEOUT: u64 = 100;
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
    pub history: [u8; 3],
}
impl Source {
    pub const fn new() -> Self {
        Self {
            frame: Frame { seq: 0, held: 0 },
            history: [255; 3],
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
                self.history = [id, self.history[0], self.history[1]];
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

pub struct Router {
    pub cookie: u16,
    pub ble: bool,
    pub wire_count: u16,
    pub radio_count: u16,
    pub route: u8,
    frame: Frame,
    last: Option<u64>,
    gap_since: Option<u64>,
    qualified: bool,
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
            synced: false,
            queue: Deque::new(),
            delivered: 0,
        }
    }
    pub fn active(&self, now: u64) -> bool {
        self.qualified && self.last.is_some_and(|t| now.saturating_sub(t) < TIMEOUT)
    }
    pub fn expiry(&self) -> Option<u64> {
        if self.ble || !self.synced {
            None
        } else {
            self.last.map(|t| t + TIMEOUT)
        }
    }
    pub fn tick(&mut self, now: u64) {
        if !self.ble && self.synced && !self.active(now) {
            self.reconcile(0);
            self.synced = false;
            self.qualified = false;
        }
    }
    pub fn disconnect(&mut self, now: u64) {
        self.ble = false;
        self.tick(now);
    }
    // Suppress a replayed offline tap if this same physical edge (or a
    // newer one) already arrived through TRRS during the BLE outage.
    pub fn discover(&mut self, cookie: u16, now: u64) {
        self.tick(now);
        if cookie != 0 && !self.ble && !self.active(now) && cookie != self.cookie {
            self.last = None;
            self.qualified = false;
            self.cookie = cookie;
        }
    }
    pub fn disable_wire(&mut self, now: u64) {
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
    /// A periodic full snapshot repairs a dropped last release, and can
    /// reconstruct up to three missing edges in exact order after overflow.
    pub fn radio_history(&mut self, snap: Frame, history: [u8; 3]) {
        if !self.ble || !valid(snap.held) {
            return;
        }
        let n = snap.seq.wrapping_sub(self.frame.seq) as usize;
        if n == 0 || n >= 0x8000 {
            return;
        }
        if n <= 3 {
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
    pub fn wire(&mut self, now: u64, cookie: u16, snap: Frame, history: [u8; 3]) -> bool {
        self.tick(now);
        if cookie == 0 || cookie != self.cookie || !valid(snap.held) {
            return false;
        }
        let delta = snap.seq.wrapping_sub(self.frame.seq);
        if self.synced && (delta >= 0x8000 || delta == 0 && snap.held != self.frame.held) {
            return false;
        }
        let n = delta as usize;
        if self.synced && n <= 3 {
            let mut check = self.frame.held;
            for &id in history[..n].iter().rev() {
                if id >= 32 {
                    return false;
                }
                check ^= 1 << id;
                if !valid(check) {
                    return false;
                }
            }
            if check != snap.held {
                return false;
            }
        }
        if !self.active(now) {
            self.gap_since = None;
        }
        self.qualified = self.last.is_some_and(|t| now.saturating_sub(t) < TIMEOUT);
        self.last = Some(now);
        if !self.qualified {
            return false;
        }
        if !self.synced || n > 3 {
            if self.ble {
                // Briefly prefer the ordered radio FIFO over a lossy chord
                // reconstruction. Never defer held-state repair indefinitely.
                let first = *self.gap_since.get_or_insert(now);
                if now.saturating_sub(first) < 32 {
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
            self.wire_count = self.wire_count.wrapping_add(1);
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

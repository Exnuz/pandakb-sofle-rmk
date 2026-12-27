//! RC9.14. A single publisher orders mirrored BLE and TRRS events. Wire is
//! enabled by a matching BLE boot tag, which correlates sessions, not identity.
use core::cell::RefCell;
use core::sync::atomic::{AtomicU16, Ordering::Relaxed};

use super::hybrid_model::{Frame, Router, Source, TIMEOUT};
use crate::{
    RawMutex,
    event::{KeyboardEvent, publish_event_async},
};
use embassy_sync::{blocking_mutex::Mutex, signal::Signal};
use embassy_time::{Instant, Timer};

static SOURCE: Mutex<RawMutex, RefCell<Source>> = Mutex::new(RefCell::new(Source::new()));
static RIGHT_COOKIE: AtomicU16 = AtomicU16::new(0);
static ACK: Mutex<RawMutex, RefCell<Option<u64>>> = Mutex::new(RefCell::new(None));
static ROUTER: Mutex<RawMutex, RefCell<Router>> = Mutex::new(RefCell::new(Router::new()));
static WORK: Signal<RawMutex, ()> = Signal::new();

pub(crate) fn record(row: u8, col: u8, pressed: bool) -> [u8; 6] {
    SOURCE.lock(|s| s.borrow_mut().update(row, col, pressed).pack())
}

pub(crate) fn begin_right() -> u16 {
    // Random BLE connection timing varies between boots. Zero is reserved.
    let mut tag = RIGHT_COOKIE.load(Relaxed);
    if tag == 0 {
        let t = Instant::now().as_ticks();
        tag = ((t ^ (t >> 16) ^ (t >> 32)) as u16).max(1);
        RIGHT_COOKIE.store(tag, Relaxed);
    }
    tag
}
pub fn right_snapshot() -> (u16, u32, u16, [u8; 3]) {
    SOURCE.lock(|s| {
        let s = s.borrow();
        (
            s.frame.seq,
            s.frame.held,
            RIGHT_COOKIE.load(Relaxed),
            s.history,
        )
    })
}
pub fn right_ack() {
    ACK.lock(|a| *a.borrow_mut() = Some(now()));
}
pub fn left_cookie() -> u16 {
    ROUTER.lock(|s| s.borrow().cookie)
}
fn now() -> u64 {
    Instant::now().as_millis()
}
pub fn wired_active() -> bool {
    let t = now();
    if RIGHT_COOKIE.load(Relaxed) != 0 {
        ACK.lock(|a| {
            a.borrow()
                .is_some_and(|last| t.saturating_sub(last) < TIMEOUT)
        })
    } else {
        ROUTER.lock(|s| s.borrow().active(t))
    }
}
pub fn wired_presses() -> u16 {
    ROUTER.lock(|s| s.borrow().wire_count)
}

pub fn left_receive(seq: u16, keys: u32, cookie: u16, history: [u8; 3]) -> bool {
    let (active, work) = ROUTER.lock(|s| {
        let mut router = s.borrow_mut();
        let need_timer = router.expiry().is_none();
        let active = router.wire(now(), cookie, Frame { seq, held: keys }, history);
        (
            active,
            router.pending() || need_timer && router.expiry().is_some(),
        )
    });
    if work {
        WORK.signal(());
    }
    active
}
pub(crate) fn left_begin(cookie: u16, snap: [u8; 6]) -> bool {
    let repeated = ROUTER.lock(|s| {
        let mut router = s.borrow_mut();
        let image = Frame::unpack(snap);
        let repeated = router.already_seen(cookie, image);
        router.hello(cookie, image, now());
        repeated
    });
    WORK.signal(());
    repeated
}
pub(crate) fn left_frame(snap: [u8; 6]) {
    ROUTER.lock(|s| s.borrow_mut().radio(Frame::unpack(snap)));
    WORK.signal(());
}
pub(crate) fn left_disconnect() {
    ROUTER.lock(|s| s.borrow_mut().disconnect(now()));
    WORK.signal(());
}
/// Sole publisher for hybrid RIGHT matrix. The shipped Sofle has row offset
/// five and column offset zero. No timer polling while BLE is available.
pub async fn start_left() {
    loop {
        let (edge, deadline) = ROUTER.lock(|s| {
            let mut router = s.borrow_mut();
            router.tick(now());
            (router.pop(), router.expiry())
        });
        if let Some(edge) = edge {
            let mut event = KeyboardEvent::key(5 + edge.id / 6, edge.id % 6, edge.down);
            event.resync = edge.resync;
            if !edge.resync {
                crate::ble::sleep::report_activity();
            }
            publish_event_async(event).await;
        } else if let Some(ms) = deadline {
            embassy_futures::select::select(WORK.wait(), Timer::at(Instant::from_millis(ms + 1)))
                .await;
        } else {
            WORK.wait().await;
        }
    }
}

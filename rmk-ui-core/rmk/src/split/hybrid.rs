//! RC9.26. Both transports share one edge sequence and one publisher.
//! A boot tag correlates snapshots. It is not authentication.
use super::SplitMessage;
use crate::input_device::rotary_encoder::Direction;
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
use embassy_sync::channel::Channel;

pub use super::hybrid_model::WireOutcome;
use super::hybrid_model::{Frame, Router, Source, TIMEOUT};
use crate::{
    RawMutex,
    event::{KeyboardEvent, publish_event_async},
};
use embassy_sync::{blocking_mutex::Mutex, signal::Signal};
use embassy_time::{Instant, Timer};

static SOURCE: Mutex<RawMutex, RefCell<Source>> = Mutex::new(RefCell::new(Source::new()));
static LOCAL_HITS: Mutex<RawMutex, RefCell<crate::panda_history::PendingHits>> =
    Mutex::new(RefCell::new(crate::panda_history::PendingHits::new()));
pub fn local_keys() -> u32 {
    SOURCE.lock(|s| s.borrow().frame.held & 0x1fff_ffff)
}
pub fn take_local_hits() -> u32 {
    LOCAL_HITS.lock(|v| v.borrow_mut().take(now()) as u32)
}

static RIGHT_COOKIE: AtomicU16 = AtomicU16::new(0);
static ACK: Mutex<RawMutex, RefCell<Option<(u64, u16)>>> = Mutex::new(RefCell::new(None));
static WAKE_GATE: Mutex<RawMutex, RefCell<super::hybrid_model::WakeGate>> =
    Mutex::new(RefCell::new(super::hybrid_model::WakeGate::new()));
pub(super) fn reserve_wake() -> bool {
    crate::state::active_transport().is_some()
        && WAKE_GATE.lock(|g| g.borrow_mut().reserve(crate::state::route_generation()))
}
pub(crate) fn consume_wake() -> bool {
    let peer = left_cookie();
    WAKE_GATE.lock(|g| {
        g.borrow_mut()
            .consume(peer, crate::state::route_generation())
    })
}
static ROUTER: Mutex<RawMutex, RefCell<Router>> = Mutex::new(RefCell::new(Router::new()));
use super::hybrid_model::LeftQueue;
static LEFT: Mutex<RawMutex, RefCell<LeftQueue>> = Mutex::new(RefCell::new(LeftQueue::new()));
pub(crate) fn tag_left(mut event: KeyboardEvent) -> KeyboardEvent {
    if matches!(event.pos, crate::event::KeyboardEventPos::Key(p) if p.row < 5 && p.col < 6) {
        let ticket = if event.pressed { LEFT.lock(|s| s.borrow_mut().publish()) } else { 0 };
        event.local = (0x2000 | ticket).to_le_bytes();
    }
    event
}
pub(crate) fn switch_destination() {
    LEFT.lock(|s| s.borrow_mut().switch());
}
pub(crate) fn host_changed() {
    ROUTER.lock(|s| s.borrow_mut().host_changed());
}
pub(crate) fn accept_input(event: &mut KeyboardEvent) -> bool {
    use crate::event::KeyboardEventPos;
    // Include the in-flight publisher and current subscriber read.
    const _: () = core::assert!(crate::KEYBOARD_EVENT_CHANNEL_SIZE + 2 <= 20);
    let raw = u16::from_le_bytes(event.local);
    if raw & 0xf000 == 0x2000 && let KeyboardEventPos::Key(pos) = event.pos {
        event.local = [0; 2];
        return LEFT.lock(|s| s.borrow_mut().accept(pos.row * 6 + pos.col, event.pressed, raw & 4095));
    }
    let Some(ticket) = event.take_hybrid() else {
        return true;
    };
    let id = match event.pos {
        KeyboardEventPos::Key(pos) => (pos.row - 5) * 6 + pos.col,
        KeyboardEventPos::RotaryEncoder(pos) => if pos.direction == Direction::Clockwise { 30 } else { 31 },
    };
    ROUTER.lock(|s| {
        let mut router = s.borrow_mut();
        if event.pressed {
            if !router.accept_press(id, ticket) {
                return false;
            }
            if !event.resync() {
                event.set_duration(router.press_gap(ticket));
            }
            return true;
        }
        match router.accept_release(id) {
            None => false,
            Some(cleanup) => {
                if cleanup {
                    event.set_resync(true);
                } else if crate::panda_system::RIGHT_VERSION.load(Relaxed) >= 0x0939 {
                    event.allow_gap_repair();
                }
                true
            }
        }
    })
}
pub(crate) static RETIRE_RADIO: Signal<RawMutex, ()> = Signal::new();
static WORK: Signal<RawMutex, ()> = Signal::new();

static LEGACY: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static ROUTE: Mutex<RawMutex, RefCell<(u8, u64)>> = Mutex::new(RefCell::new((0, 0)));
pub fn allow_wire() -> bool {
    !LEGACY.load(Relaxed)
}
pub fn control_ready() -> bool {
    READY.load(Relaxed) && (crate::DIAGNOSTIC_SPLIT.load(Relaxed) || wired_active())
}
pub(super) fn mark_ready() {
    READY.store(true, Relaxed);
}
pub(super) fn reset_control() {
    READY.store(false, Relaxed);
    receive_route(0);
    crate::panda_history::reset();
}
pub(super) fn receive_route(route: u8) {
    ROUTE.lock(|r| *r.borrow_mut() = (route.min(2), now()));
}
pub fn last_route() -> u8 {
    if RIGHT_COOKIE.load(Relaxed) != 0 {
        let (route, at) = ROUTE.lock(|r| *r.borrow());
        if control_ready() && super::hybrid_model::route_fresh(at, now()) {
            route
        } else {
            0
        }
    } else {
        ROUTER.lock(|s| s.borrow().recent_route(now()))
    }
}
pub(super) fn set_legacy(old: bool) {
    LEGACY.store(old, Relaxed);
    if old {
        ACK.lock(|s| *s.borrow_mut() = None);
        ROUTER.lock(|s| s.borrow_mut().disable_wire(now()));
        WORK.signal(());
    }
}
pub(super) static GAP_TIMING: AtomicBool = AtomicBool::new(false);
pub(crate) fn record(id: u8, pressed: bool) -> ([u8; 6], [u8; 8], [u16; 2]) {
    let (frame, history, spans, changed) = SOURCE.lock(|s| {
        let mut src = s.borrow_mut();
        let before = src.frame.seq;
        let frame = src.update_at(id, pressed, now());
        (
            frame.pack(),
            src.history,
            if GAP_TIMING.load(Relaxed) { src.timing57(now()) } else { src.timing(now()) },
            frame.seq != before,
        )
    });
    if changed && id < 29 {
        if pressed {
            LOCAL_HITS.lock(|v| v.borrow_mut().add(now(), 1 << id));
        }
        crate::panda_lighting::OLED_WAKE.signal(());
    }
    (frame, history, spans)
}
pub(super) fn image() -> ([u8; 6], [u8; 8], [u16; 2]) {
    SOURCE.lock(|s| {
        let src = s.borrow();
        (src.frame.pack(), src.history, if GAP_TIMING.load(Relaxed) { src.timing57(now()) } else { src.timing(now()) })
    })
}

/// Called once before the wire task starts. Zero is reserved for discovery.
pub fn seed_right(tag: u16) {
    let _ = RIGHT_COOKIE.compare_exchange(0, tag.max(1), Relaxed, Relaxed);
}
pub fn begin_right() -> u16 {
    // Fallback for boards without a hardware seed hook.
    let mut tag = RIGHT_COOKIE.load(Relaxed);
    if tag == 0 {
        let t = Instant::now().as_ticks();
        tag = ((t ^ (t >> 16) ^ (t >> 32)) as u16).max(1);
        RIGHT_COOKIE.store(tag, Relaxed);
    }
    tag
}
pub fn right_snapshot() -> (u16, u32, u16, [u8; 8]) {
    right_image(false, false)
}
pub fn right_image(timed: bool, gap: bool) -> (u16, u32, u16, [u8; 8]) {
    SOURCE.lock(|s| {
        let s = s.borrow();
        (
            s.frame.seq,
            s.frame.held,
            RIGHT_COOKIE.load(Relaxed),
            if timed {
                super::hybrid_model::timed_history(s.history, if gap { s.timing57(now()) } else { s.timing(now()) })
            } else {
                s.history
            },
        )
    })
}
static WIRED_WAKE: Signal<RawMutex, ()> = Signal::new();
static ACK_NOTIFY: Signal<RawMutex, ()> = Signal::new();
pub fn right_ack(seq: u16) {
    ACK.lock(|a| *a.borrow_mut() = Some((now(), seq)));
    ACK_NOTIFY.signal(());
    if !crate::DIAGNOSTIC_SPLIT.load(Relaxed) {
        WIRED_WAKE.signal(());
    }
}
pub(super) fn confirmed(seq: u16) -> bool {
    ACK.lock(|a| {
        a.borrow().is_some_and(|(t, ack)| {
            now().saturating_sub(t) < TIMEOUT && super::hybrid_model::acknowledged(seq, ack)
        })
    })
}
pub(super) async fn wait_ack() {
    ACK_NOTIFY.wait().await;
}
pub fn left_cookie() -> u16 {
    ROUTER.lock(|s| s.borrow().cookie)
}
fn now() -> u64 {
    Instant::now().as_millis()
}
pub fn wired_active() -> bool {
    if !allow_wire() {
        return false;
    }
    let t = now();
    if RIGHT_COOKIE.load(Relaxed) != 0 {
        ACK.lock(|a| {
            a.borrow()
                .is_some_and(|(last, _)| t.saturating_sub(last) < TIMEOUT)
        })
    } else {
        ROUTER.lock(|s| s.borrow().active(t))
    }
}
pub fn wired_presses() -> u16 {
    ROUTER.lock(|s| s.borrow().wire_count.min(u16::MAX as u32) as u16)
}

pub(crate) fn right_confirmed(row: u8, col: u8, since_ms: u64, threshold: u64) -> bool {
    !allow_wire() || ROUTER.lock(|s| s.borrow().hold_ready(row, col, since_ms, threshold))
}

pub fn left_receive(
    seq: u16,
    keys: u32,
    cookie: u16,
    history: [u8; 8],
    timed: bool,
    gap: bool,
) -> WireOutcome {
    if !allow_wire()
        || crate::panda_link::mode() == 1
        || cookie == 0
        || !super::hybrid_model::valid(keys)
    {
        return WireOutcome::Rejected;
    }
    let (active, work, retire) = ROUTER.lock(|s| {
        let mut router = s.borrow_mut();
        let need_timer = router.expiry().is_none();
        let radio = router.ble;
        router.discover(cookie, now());
        let frame = Frame { seq, held: keys };
        let active = if timed && gap {
            router.wire57(now(), cookie, frame, history)
        } else if timed {
            router.timed_wire(now(), cookie, frame, history)
        } else {
            router.receive_wire(now(), cookie, frame, history)
        };
        (
            active,
            router.pending() || need_timer && router.expiry().is_some(),
            radio && !router.ble,
        )
    });
    if retire {
        RETIRE_RADIO.signal(());
    }
    if work {
        WORK.signal(());
    }
    if active.accepted() && !crate::DIAGNOSTIC_SPLIT.load(Relaxed) {
        WIRED_WAKE.signal(());
    }
    active
}
pub(crate) fn left_begin(cookie: u16, snap: [u8; 6], watchdog: bool) -> bool {
    let repeated = ROUTER.lock(|s| {
        let mut router = s.borrow_mut();
        let image = Frame::unpack(snap);
        let repeated = router.already_seen(cookie, image);
        router.hello(cookie, image, now());
        router.watch(watchdog);
        repeated
    });
    WORK.signal(());
    let known = WAKE_GATE.lock(|g| {
        g.borrow_mut()
            .observe(cookie, crate::state::route_generation())
    });
    repeated || !known
}
pub(crate) fn left_frame(snap: [u8; 6], history: Option<[u8; 8]>, timed: bool) {
    let (wake, count) = ROUTER.lock(|s| {
        let mut r = s.borrow_mut();
        let prev = r.radio_count;
        let f = Frame::unpack(snap);
        if let Some(hist) = history {
            if timed && crate::panda_system::RIGHT_VERSION.load(Relaxed) >= 0x0939 {
                r.radio57(now(), f, hist);
            } else if timed {
                r.timed_radio(now(), f, hist);
            } else {
                r.observe_radio(now(), f, hist);
            }
        } else {
            r.radio(f);
        }
        (r.pending(), r.radio_count.wrapping_sub(prev))
    });
    let cookie = left_cookie();
    WAKE_GATE.lock(|g| {
        g.borrow_mut()
            .observe(cookie, crate::state::route_generation())
    });
    for _ in 0..count {
        crate::panda_link::radio_press();
    }
    if wake {
        WORK.signal(());
    }
}
pub(crate) fn left_disconnect() {
    RETIRE_RADIO.reset();
    WAKE_GATE.lock(|g| g.borrow_mut().disconnect());
    ROUTER.lock(|s| s.borrow_mut().disconnect(now()));
    WIRED_WAKE.signal(());
    WORK.signal(());
}
/// Sole publisher for hybrid RIGHT matrix. The shipped Sofle has row offset
/// five and column offset zero. Only arm a BLE watchdog for actual holds.
pub async fn start_left() {
    loop {
        let (edge, deadline) = ROUTER.lock(|s| {
            let mut router = s.borrow_mut();
            router.tick(now());
            (router.publish_next(), router.expiry())
        });
        if let Some((edge, marker)) = edge {
            let mut event = if edge.id < 30 {
                KeyboardEvent::key(5 + edge.id / 6, edge.id % 6, edge.down)
            } else {
                KeyboardEvent::rotary_encoder(
                    1,
                    if edge.id == 30 {
                        Direction::Clockwise
                    } else {
                        Direction::CounterClockwise
                    },
                    edge.down,
                )
            };
            event.set_hybrid(edge.resync, marker);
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

// Single-flight, bounded wire mailbox in each direction. The control tasks
// use the cable only without a BLE session so palette epochs never interleave.
static OUT: Channel<RawMutex, SplitMessage, 2> = Channel::new();
static IN: Channel<RawMutex, SplitMessage, 4> = Channel::new();
fn standalone() -> bool {
    !crate::DIAGNOSTIC_SPLIT.load(Relaxed) && wired_active()
}
fn payload() -> [u8; 32] {
    let mut bytes = [255; 32];
    if standalone()
        && let Ok(msg) = OUT.try_receive()
    {
        if postcard::to_slice(&msg, &mut bytes).is_err() {
            return [255; 32];
        }
    }
    bytes
}
fn enqueue(message: SplitMessage) {
    if OUT.try_send(message).is_err() {
        crate::panda_link::control_drop(true);
    }
}
fn control(data: [u8; 32]) {
    if standalone()
        && data[0] != 255
        && let Ok(msg) = postcard::from_bytes::<SplitMessage>(&data)
    {
        if IN.try_send(msg).is_err() {
            crate::panda_link::control_drop(false);
        }
    }
}
pub fn pending_control() -> bool {
    standalone() && !OUT.is_empty()
}
pub fn left_payload() -> [u8; 32] {
    payload()
}
pub fn right_payload() -> [u8; 32] {
    payload()
}
pub fn left_control(data: [u8; 32]) {
    control(data)
}
pub fn right_control(data: [u8; 32]) {
    control(data)
}

async fn wait_standalone() {
    while !standalone() {
        WIRED_WAKE.wait().await;
    }
    IN.clear();
    OUT.clear();
}

pub async fn control_left() {
    'session: loop {
        wait_standalone().await;
        crate::panda_colors::set_sync(false, None);
        let mut epoch = super::panda_sync::WireEpoch::start(Instant::now().as_ticks() as u32);
        let mut opening = Instant::now();
        let mut version = 0;
        let mut sync = super::driver::PandaSync::new();
        crate::panda_link::reset_ui_metrics();
        sync.hello(
            super::panda_sync::CAPABILITIES,
            crate::panda_system::VERSION,
        );
        let mut due = Instant::now();
        let mut previous = None;
        while standalone() {
            while let Ok(msg) = IN.try_receive() {
                match msg {
                    SplitMessage::PandaPaletteAck {
                        generation,
                        checksum,
                    } => sync.acknowledge(generation, checksum),
                    SplitMessage::WireDrops57(token, counts)
                        if epoch.ready() && token == epoch.token() && version >= 0x0939 =>
                    {
                        crate::panda_link::right_counts(Some(counts));
                    }
                    SplitMessage::UiAck53(token, fps, age) if epoch.ready() => {
                        sync.ui_ack(token, fps, age, false)
                    }
                    SplitMessage::LinkReport(data) => crate::panda_link::receive_report(data),
                    SplitMessage::BatteryStatus(b) => super::driver::set_peripheral_battery(0, b.0),
                    SplitMessage::PandaHello { version: peer, .. } => {
                        if version != 0 && peer != version {
                            continue 'session;
                        }
                        version = peer;
                        crate::panda_system::RIGHT_VERSION.store(version, Relaxed)
                    }
                    SplitMessage::WireReady(echo) if version >= 0x091f => {
                        let was_ready = epoch.ready();
                        if !epoch.confirm(echo) && was_ready {
                            // RIGHT re-entered its control loop first. Restart
                            // all stateful senders, including ACKed palettes.
                            continue 'session;
                        }
                    }
                    _ => (),
                }
            }
            if OUT.is_full() {
                Timer::after_millis(5).await;
                continue;
            }
            // Keep compact input polls running during the barrier. Older
            // RIGHT versions announce themselves but do not know WireOpen.
            if version == 0 || (version >= 0x091f && !epoch.ready()) {
                if version != 0 && Instant::now() >= opening {
                    enqueue(SplitMessage::WireOpen(epoch.token()));
                    opening = Instant::now() + embassy_time::Duration::from_millis(180);
                }
                Timer::after_millis(10).await;
                continue;
            }
            let status = crate::state::current_connection_status();
            if Instant::now() >= due || previous != Some(status) {
                due = Instant::now() + embassy_time::Duration::from_secs(1);
                previous = Some(status);
                enqueue(SplitMessage::ConnectionStatus(status));
            } else if let Ok(msg) =
                embassy_time::with_timeout(embassy_time::Duration::from_millis(30), sync.next())
                    .await
                && standalone()
            {
                let mut msg = msg;
                if let SplitMessage::Ui53(_, _, ref mut session) = msg {
                    *session = epoch.token();
                }
                if let SplitMessage::Ripple53(ref mut data) = msg {
                    data[20..24].copy_from_slice(&epoch.token().to_le_bytes());
                }
                if let SplitMessage::Live49(ref mut data) = msg {
                    data[22..26].copy_from_slice(&epoch.token().to_le_bytes());
                }
                if let SplitMessage::LinkHistory {
                    part: 2,
                    ref mut samples,
                    ..
                } = msg
                {
                    samples[11..].copy_from_slice(&epoch.token().to_le_bytes());
                }
                enqueue(msg);
            }
        }
        OUT.clear();
        if !crate::DIAGNOSTIC_SPLIT.load(Relaxed) {
            crate::panda_stats::right_disconnected();
            crate::panda_system::RIGHT_VERSION.store(0, Relaxed);
            crate::panda_system::RIGHT_BATTERY.store(255, Relaxed);
            crate::panda_link::forget_peer();
            crate::panda_colors::set_sync(false, None);
        }
    }
}

pub async fn control_right() {
    loop {
        wait_standalone().await;
        // A new control session starts a new graph and Live sequence.
        crate::panda_history::reset_matrix();
        crate::panda_stats::reset_remote();
        let mut epoch = super::panda_sync::WireEpoch::default();
        let mut palette = super::panda_sync::PaletteRx::new();
        palette.enable_delta(true);
        let mut stats = crate::panda_stats_model::RemoteRx::new();
        stats.extended = true;
        stats.fingers_supported = true;
        let mut ack = None;
        let mut drops_supported = false;
        let mut report = 0;
        let mut due = Instant::now();
        while standalone() {
            if !OUT.is_full() {
                if let Some(msg) = ack.take() {
                    enqueue(msg);
                } else if crate::panda_link::take_oled_change() {
                    enqueue(SplitMessage::LinkReport(crate::panda_link::report_frame()));
                } else if Instant::now() >= due {
                    let msg = match report {
                        0 => SplitMessage::PandaHello {
                            version: crate::panda_system::VERSION,
                            capabilities: super::panda_sync::CAPABILITIES,
                        },
                        1 => SplitMessage::WireReady(epoch.token()),
                        2 => SplitMessage::LinkReport(crate::panda_link::report_frame()),
                        4 => SplitMessage::WireDrops57(epoch.token(), crate::panda_link::control_counts()),
                        _ => SplitMessage::BatteryStatus(
                            crate::input_device::battery::current_battery_status().into(),
                        ),
                    };
                    enqueue(msg);
                    report = (report + 1) % if drops_supported { 5 } else { 4 };
                    if report == 0 {
                        due = Instant::now() + embassy_time::Duration::from_millis(900);
                    }
                }
            }
            if let Ok(message) =
                embassy_time::with_timeout(embassy_time::Duration::from_millis(30), IN.receive())
                    .await
                && standalone()
            {
                if let SplitMessage::LinkConfig { data, .. } = message {
                    drops_supported = epoch.token() != 0 && data[11] & 0x40 != 0;
                }
                match message {
                    SplitMessage::Ui53(_, _, session)
                        if session == 0 || session != epoch.token() => {}
                    SplitMessage::Ripple53(data)
                        if epoch.token() == 0 || data[20..24] != epoch.token().to_le_bytes() => {}
                    SplitMessage::Live49(data)
                        if epoch.token() == 0 || data[22..26] != epoch.token().to_le_bytes() => {}
                    SplitMessage::LinkHistory {
                        part: 2, samples, ..
                    } if !crate::panda_history::wire_matches(&samples, epoch.token()) => {}
                    SplitMessage::WireOpen(token) if token != 0 => {
                        if epoch.open(token) {
                            drops_supported = false;
                            report = 0;
                            due = Instant::now();
                            OUT.clear();
                            palette = super::panda_sync::PaletteRx::new();
                            palette.enable_delta(true);
                            stats = crate::panda_stats_model::RemoteRx::new();
                            stats.extended = true;
                            stats.fingers_supported = true;
                            crate::panda_lighting::reset_ripple();
                            reset_control();
                            crate::panda_link::restore_display(0);
                            crate::panda_stats::reset_remote();
                        }
                        ack = Some(SplitMessage::WireReady(token));
                    }
                    SplitMessage::ConnectionStatus(status) => {
                        crate::state::update_status(|c| *c = status)
                    }
                    _ => super::peripheral::apply_control(
                        message,
                        &mut palette,
                        &mut stats,
                        &mut ack,
                    ),
                }
            }
        }
        OUT.clear();
        if !crate::DIAGNOSTIC_SPLIT.load(Relaxed) {
            reset_control();
            crate::state::update_status(|c| *c = rmk_types::connection::ConnectionStatus::new());
            crate::panda_system::TEST.store(false, Relaxed);
            crate::panda_stats::right_disconnected();
        }
    }
}

#[cfg(feature = "subrating")]
use bt_hci::{cmd::le::LeSetHostFeature, controller::ControllerCmdSync};
use embassy_futures::join::join;
use embassy_time::{Duration, Instant, Timer};
use rmk_types::connection::ConnectionStatus;
use trouble_host::prelude::*;

#[cfg(feature = "storage")]
use super::PeerAddress;
use super::{GattSplitMessage, SplitMessage};
use crate::ble::adv::{Adv, advertise};
use crate::event::{
    CentralConnectedEvent, KeyboardEvent, SleepStateEvent, SubscribableEvent, publish_event,
};
use crate::split::driver::{SplitDriverError, SplitReader, SplitWriter};
use crate::split::peripheral::SplitPeripheral;
use crate::state::update_status;

/// Gatt service used in split peripheral to send split message to central
#[gatt_service(uuid = "4dd5fbaa-18e5-4b07-bf0a-353698659946")]
pub(crate) struct SplitBleService {
    #[characteristic(uuid = "0e6313e3-bd0b-45c2-8d2e-37a2e8128bc3", read, notify, indicate)]
    pub(crate) message_to_central: GattSplitMessage,

    #[characteristic(
        uuid = "4b3514fb-cae4-4d38-a097-3a2a3d1c3b9c",
        write_without_response,
        read,
        notify
    )]
    pub(crate) message_to_peripheral: GattSplitMessage,
}

/// Gatt server in split peripheral
#[gatt_server]
pub(crate) struct BleSplitPeripheralServer {
    pub(crate) service: SplitBleService,
}

/// BLE driver for split peripheral
pub(crate) struct BleSplitPeripheralDriver<'stack, 'server, 'c, P: PacketPool> {
    message_to_peripheral: Characteristic<GattSplitMessage>,
    message_to_central: Characteristic<GattSplitMessage>,
    conn: &'c GattConnection<'stack, 'server, P>,
}

impl<'stack, 'server, 'c, P: PacketPool> BleSplitPeripheralDriver<'stack, 'server, 'c, P> {
    pub(crate) fn new(
        server: &'server BleSplitPeripheralServer,
        conn: &'c GattConnection<'stack, 'server, P>,
    ) -> Self {
        Self {
            message_to_central: server.service.message_to_central.clone(),
            message_to_peripheral: server.service.message_to_peripheral.clone(),
            conn,
        }
    }
}

impl<'stack, 'server, 'c, P: PacketPool> SplitReader
    for BleSplitPeripheralDriver<'stack, 'server, 'c, P>
{
    async fn read(&mut self) -> Result<SplitMessage, SplitDriverError> {
        let message = loop {
            match self.conn.next().await {
                GattConnectionEvent::Disconnected { reason } => {
                    error!("Disconnected from central: {:?}", reason);
                    if !crate::split::hybrid::wired_active() {
                        update_status(|c| *c = ConnectionStatus::new());
                    }
                    return Err(SplitDriverError::Disconnected);
                }
                GattConnectionEvent::Gatt { event: gatt_event } => {
                    match &gatt_event {
                        GattEvent::Read(event) => {
                            info!("Gatt read event: {:?}", event.handle());
                        }
                        GattEvent::Write(event) => {
                            // Write to peripheral
                            if event.handle() == self.message_to_peripheral.handle {
                                let parsed = event.with_data(|_, data| {
                                    trace!("Got message from central: {:?}", data);
                                    postcard::from_bytes::<SplitMessage>(data)
                                });
                                match parsed {
                                    Ok(message) => {
                                        trace!("Message from central: {:?}", message);
                                        break message;
                                    }
                                    Err(e) => {
                                        error!("Postcard deserialize split message error: {}", e)
                                    }
                                }
                            } else {
                                info!("Gatt write other event: {:?}", event.handle());
                            }
                        }
                        _ => debug!("Other gatt event"),
                    };
                    match gatt_event.accept() {
                        Ok(r) => r.send().await,
                        Err(e) => warn!("[gatt] error sending response: {:?}", e),
                    }
                }
                GattConnectionEvent::ConnectionParamsUpdated {
                    conn_interval,
                    peripheral_latency,
                    supervision_timeout,
                } => info!(
                    "[split] params updated: interval {:?}us, latency {:?}, timeout {:?}ms",
                    conn_interval.as_micros(),
                    peripheral_latency,
                    supervision_timeout.as_millis()
                ),
                GattConnectionEvent::SubratingParamsUpdated {
                    subrate_factor,
                    peripheral_latency,
                    continuation_number,
                    supervision_timeout,
                } => info!(
                    "[split] subrating updated: subrate {:?}, latency {:?}, continuation {:?}, timeout {:?}ms",
                    subrate_factor,
                    peripheral_latency,
                    continuation_number,
                    supervision_timeout.as_millis()
                ),
                GattConnectionEvent::PhyUpdated { tx_phy, rx_phy } => {
                    info!("[split] PHY updated: {:?}, {:?}", tx_phy, rx_phy)
                }
                _ => (),
            }
        };
        Ok(message)
    }
}

impl<'stack, 'server, 'c, P: PacketPool> SplitWriter
    for BleSplitPeripheralDriver<'stack, 'server, 'c, P>
{
    async fn write(&mut self, message: &SplitMessage) -> Result<usize, SplitDriverError> {
        let gatt_msg = GattSplitMessage::try_from(message)?;
        debug!("Writing split message to central: {:?}", message);
        self.message_to_central
            .notify(self.conn, &gatt_msg, true)
            .await
            .map_err(|e| {
                error!("BLE notify error: {:?}", e);
                SplitDriverError::BleError(1)
            })?;
        Ok(gatt_msg.len)
    }
}

/// Let the controller accept the central's subrate requests on the split link.
///
/// Must run concurrently with `ble_task()` (whose runner serves the HCI command)
/// and before any advertising, since the flag only applies to links opened after
/// it is set.
#[cfg(feature = "subrating")]
async fn init_subrating_host_feature<C: Controller + ControllerCmdSync<LeSetHostFeature>>(
    stack: &Stack<'_, C, impl PacketPool>,
) {
    const CONN_SUBRATING_HOST_BIT: u8 = 38;
    let cmd = LeSetHostFeature::new(CONN_SUBRATING_HOST_BIT, 1);
    if let Err(e) = stack.command(cmd).await {
        error!(
            "[split_peri] error setting subrating host feature flag: {:?}",
            e
        );
    }
}

/// Initialize and run the nRF peripheral keyboard service via BLE.
///
/// # Arguments
///
/// * `id` - The id of the peripheral
/// * `central_addr` - The address of the central
/// * `stack` - The stack to use
pub async fn initialize_nrf_ble_split_peripheral_and_run<
    'b,
    's: 'b,
    #[cfg(feature = "subrating")] C: Controller + ControllerCmdSync<LeSetHostFeature>,
    #[cfg(not(feature = "subrating"))] C: Controller,
>(
    id: usize,
    stack: &'b Stack<'s, C, DefaultPacketPool>,
) {
    crate::DIAGNOSTIC_SPLIT.store(false, core::sync::atomic::Ordering::Relaxed);
    crate::panda_lighting::wake();
    publish_event(CentralConnectedEvent { connected: false });

    let mut peripheral = stack.peripheral();
    let runner = stack.runner();

    // First, read central address from storage
    let mut central_addr = crate::storage::read_peer_address(0)
        .await
        .filter(|a| a.is_valid)
        .map(|a| a.address);

    let peri_task = async {
        // Set subrating host support before any advertising/connecting
        #[cfg(feature = "subrating")]
        init_subrating_host_feature(stack).await;

        let server = BleSplitPeripheralServer::new_default("rmk").unwrap();
        let mut retry_attempt = 0u8;
        loop {
            reconnect_offline().await;
            if !crate::split::hybrid::wired_active() {
                update_status(|c| *c = ConnectionStatus::new());
                crate::split::hybrid::reset_control();
            }
            crate::DIAGNOSTIC_SPLIT.store(false, core::sync::atomic::Ordering::Relaxed);
            crate::panda_lighting::wake();
            publish_event(CentralConnectedEvent { connected: false });
            if !crate::split::hybrid::wired_active() {
                crate::panda_system::TEST.store(false, core::sync::atomic::Ordering::Relaxed);
                crate::panda_stats::right_disconnected();
            }
            publish_event(SleepStateEvent::new(false));
            match split_peripheral_advertise(id, central_addr, &mut peripheral, &server).await {
                Ok(conn) => {
                    retry_attempt = 0;
                    info!("Connected to the central");
                    // Continue serving wire control until Hello negotiates the BLE stream.
                    crate::panda_lighting::wake();
                    publish_event(CentralConnectedEvent { connected: true });
                    let mut peripheral =
                        SplitPeripheral::new(BleSplitPeripheralDriver::new(&server, &conn));
                    let new_addr = conn.raw().peer_address().addr.into_inner();
                    if central_addr != Some(new_addr) {
                        info!("Saving central address to storage");
                        if crate::storage::write_peer_address(PeerAddress {
                            peer_id: 0,
                            is_valid: true,
                            address: new_addr,
                        })
                        .await
                        {
                            central_addr = Some(new_addr);
                        }
                    }
                    peripheral.run().await;
                    info!("Disconnected from the central");
                }
                Err(BleHostError::BleHost(Error::Timeout)) => {
                    // Timeout, wait new keys to continue
                    error!("Connect to central timeout");
                    publish_event(SleepStateEvent::new(true));
                    let mut sub = KeyboardEvent::subscriber();
                    sub.clear();
                    let delay = crate::split::panda_sync::retry_delay_ms(
                        crate::panda_link::power(
                            crate::panda_ui::usb_powered(),
                            crate::panda_system::POWER.load(core::sync::atomic::Ordering::Relaxed),
                        ),
                        true,
                        retry_attempt,
                    );
                    if let embassy_futures::select::Either::First(_) =
                        embassy_futures::select::select(
                            sub.next_message_pure(),
                            Timer::after_millis(delay as u64),
                        )
                        .await
                    {
                        retry_attempt = 0;
                        crate::panda_system::LAST_ACTIVITY.store(
                            embassy_time::Instant::now().as_millis() as u32,
                            core::sync::atomic::Ordering::Relaxed,
                        );
                    } else {
                        retry_attempt = retry_attempt.saturating_add(1);
                    }
                    continue;
                }
                Err(e) => {
                    #[cfg(feature = "defmt")]
                    let e = defmt::Debug2Format(&e);
                    error!("Advertise error: {:?}", e);
                    let delay = crate::split::panda_sync::retry_delay_ms(
                        crate::panda_link::power(
                            crate::panda_ui::usb_powered(),
                            crate::panda_system::POWER.load(core::sync::atomic::Ordering::Relaxed),
                        ),
                        false,
                        retry_attempt,
                    );
                    Timer::after_millis(delay as u64).await;
                    retry_attempt = retry_attempt.saturating_add(1);
                    continue;
                }
            };
        }
    };

    join(
        crate::ble::ble_task(runner, &crate::ble::NoopHandler),
        join(peri_task, track_physical_keys()),
    )
    .await;
}

/// Reconnect to the saved central, falling back to seeking any central when it
/// does not answer.
async fn split_peripheral_advertise<'a, 'b, C: Controller>(
    id: usize,
    central_addr: Option<[u8; 6]>,
    peripheral: &mut Peripheral<'a, C, DefaultPacketPool>,
    server: &'b BleSplitPeripheralServer<'_>,
) -> Result<GattConnection<'a, 'b, DefaultPacketPool>, BleHostError<C::Error>> {
    if let Some(addr) = central_addr {
        let directed = Adv::Directed(Address::random(addr));
        let eco = crate::panda_link::power(
            crate::panda_ui::usb_powered(),
            crate::panda_system::POWER.load(core::sync::atomic::Ordering::Relaxed),
        ) == 1;
        match advertise(
            peripheral,
            &server.server,
            directed,
            Duration::from_secs(if eco { 3 } else { 10 }),
        )
        .await
        {
            Err(BleHostError::BleHost(Error::Timeout)) => warn!("[adv] Try update central_addr"),
            result => return result,
        }
    }
    let seeking = Adv::SplitPeripheral { id: id as u8 };
    let eco = crate::panda_link::power(
        crate::panda_ui::usb_powered(),
        crate::panda_system::POWER.load(core::sync::atomic::Ordering::Relaxed),
    ) == 1;
    advertise(
        peripheral,
        &server.server,
        seeking,
        Duration::from_secs(if eco { 30 } else { 300 }),
    )
    .await
}

static RECONNECT: embassy_sync::blocking_mutex::Mutex<
    crate::RawMutex,
    core::cell::RefCell<crate::split::panda_sync::ReconnectKeys>,
> = embassy_sync::blocking_mutex::Mutex::new(core::cell::RefCell::new(
    crate::split::panda_sync::ReconnectKeys::new(),
));
static RECONNECT_REQUEST: embassy_sync::signal::Signal<crate::RawMutex, bool> =
    embassy_sync::signal::Signal::new();
static RECONNECT_DONE: embassy_sync::signal::Signal<
    crate::RawMutex,
    (u64, Option<u8>, u32, [u8; 6]),
> = embassy_sync::signal::Signal::new();
pub async fn reconnect_offline() {
    RECONNECT_DONE.reset();
    RECONNECT_REQUEST.signal(false);
    RECONNECT_DONE.wait().await;
}
pub async fn reconnect_snapshot() -> (u64, Option<u8>, u32, [u8; 6]) {
    RECONNECT_DONE.reset();
    RECONNECT_REQUEST.signal(true);
    RECONNECT_DONE.wait().await
}
pub async fn track_physical_keys() {
    use crate::event::{KeyboardEvent, KeyboardEventPos, SubscribableEvent};
    let mut sub = KeyboardEvent::subscriber();
    let mut online = false;
    loop {
        match embassy_futures::select::select(sub.next_message_pure(), RECONNECT_REQUEST.wait())
            .await
        {
            embassy_futures::select::Either::First(e) => {
                use crate::input_device::rotary_encoder::Direction;
                let id = match e.pos {
                    KeyboardEventPos::Key(k) if k.row < 5 && k.col < 6 => k.row * 6 + k.col,
                    KeyboardEventPos::RotaryEncoder(r)
                        if r.id == 1 && r.direction != Direction::None =>
                    {
                        if r.direction == Direction::Clockwise {
                            30
                        } else {
                            31
                        }
                    }
                    _ => continue,
                };
                let (frame, history, spans) = crate::split::hybrid::record(id, e.pressed);
                let at = Instant::now();
                crate::panda_lighting::wake();
                crate::panda_system::LAST_ACTIVITY
                    .store(at.as_millis() as u32, core::sync::atomic::Ordering::Relaxed);
                if let KeyboardEventPos::Key(k) = e.pos {
                    RECONNECT.lock(|s| {
                        s.borrow_mut().key(
                            k.row,
                            k.col,
                            e.pressed,
                            embassy_time::Instant::now().as_millis() as u32,
                        )
                    });
                } else {
                    RECONNECT.lock(|s| s.borrow_mut().encoder(at.as_millis() as u32));
                }
                if online {
                    if e.pressed {
                        ONLINE_REVISION.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                    }
                    // Never let radio congestion stall the independent wire matrix.
                    // RC9.20 frames contain the current state and recent edge history.
                    let entry = (e, frame, history, spans, at);
                    if RECONNECT_EVENTS.try_send(entry).is_err() {
                        RECONNECT_EVENTS.clear();
                        let _ = RECONNECT_EVENTS.try_send(entry);
                        OVERFLOW.store(true, core::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
            embassy_futures::select::Either::Second(next) => {
                online = next;
                complete_reconnect(next);
            }
        }
    }
}
static RECONNECT_EVENTS: embassy_sync::channel::Channel<
    crate::RawMutex,
    (KeyboardEvent, [u8; 6], [u8; 8], [u16; 2], Instant),
    32,
> = embassy_sync::channel::Channel::new();
fn complete_reconnect(online: bool) {
    // The same collector owns snapshot and queue cutover: no overlap, gap or duplicate wake tap.
    RECONNECT_EVENTS.clear();
    OVERFLOW.store(false, core::sync::atomic::Ordering::Relaxed);
    let snapshot = RECONNECT.lock(|s| {
        let mut state = s.borrow_mut();
        if online {
            state.connect(embassy_time::Instant::now().as_millis() as u32)
        } else {
            state.offline();
            (0, None)
        }
    });
    let (seq, held, _, _) = crate::split::hybrid::right_snapshot();
    let frame = crate::split::hybrid_model::Frame { seq, held }.pack();
    RECONNECT_DONE.signal((snapshot.0, snapshot.1, reconnect_revision(), frame));
}
static OVERFLOW: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub async fn reconnect_next_key(
    link: bool,
    extended: bool,
    repair_due: Instant,
) -> Option<(KeyboardEvent, [u8; 6], [u8; 8], [u16; 2])> {
    use crate::split::{hybrid, hybrid_model::Frame};
    loop {
        RECONNECT_EVENTS.ready_to_receive().await;
        if OVERFLOW.swap(false, core::sync::atomic::Ordering::Relaxed) && !link {
            return None;
        }
        let Ok((key, frame, history, spans, at)) = RECONNECT_EVENTS.try_peek() else {
            continue;
        };
        if link && crate::panda_link::mode() == 2 && hybrid::wired_active() {
            if hybrid::confirmed(Frame::unpack(frame).seq) {
                // Acknowledgement suppresses duplicate events, but not the
                // first heartbeat that leaves the one-second idle cadence.
                let _ = RECONNECT_EVENTS.try_receive();
                if extended
                    && crate::split::hybrid_model::hold_deadline(
                        repair_due.as_millis(),
                        at.as_millis(),
                        key.pressed,
                        Frame::unpack(frame),
                    ) < repair_due.as_millis()
                {
                    return Some((key, frame, history, spans));
                }
                continue;
            }
            // Peek first so an incoming BLE write cannot cancel a queued transition.
            let deadline = at + Duration::from_millis(32);
            if Instant::now() < deadline {
                embassy_futures::select::select(hybrid::wait_ack(), Timer::at(deadline)).await;
                continue;
            }
        }
        let _ = RECONNECT_EVENTS.try_receive();
        return Some((key, frame, history, spans));
    }
}

static ONLINE_REVISION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub fn reconnect_revision() -> u32 {
    ONLINE_REVISION.load(core::sync::atomic::Ordering::Relaxed)
}

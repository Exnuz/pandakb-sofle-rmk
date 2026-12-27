#[cfg(feature = "_ble")]
#[cfg(all(feature = "_ble", feature = "subrating"))]
use bt_hci::{cmd::le::LeSetHostFeature, controller::ControllerCmdSync};
use embassy_futures::select::{Either, select};
#[cfg(not(feature = "_ble"))]
use embedded_io_async::{Read, Write};
use futures::FutureExt;
#[cfg(all(feature = "_ble", feature = "storage"))]
use {super::ble::PeerAddress, crate::channel::FLASH_CHANNEL};
#[cfg(feature = "_ble")]
use {
    crate::event::{BatteryStatusEvent, ChargingStateEvent, EventSubscriber},
    rmk_types::battery::BatteryStatus,
    trouble_host::prelude::*,
};

use super::SplitMessage;
use super::driver::{SplitReader, SplitWriter};
use crate::event::{
    KeyboardEvent, LayerChangeEvent, LedIndicatorEvent, PointingEvent, SleepStateEvent,
    SubscribableEvent, publish_event,
};
#[cfg(feature = "display")]
use crate::event::{ModifierEvent, WpmUpdateEvent};
#[cfg(not(feature = "_ble"))]
use crate::split::serial::SerialSplitDriver;
use crate::state::update_status;

/// Run the split peripheral service. On BLE builds this owns the peripheral's
/// whole BLE stack, sized to its single link (the central) — nothing else
/// uses it.
///
/// # Arguments
///
/// * `id` - (optional) The id of the peripheral
/// * `controller` - (optional) The BLE controller
/// * `address` - (optional) The BLE address of this peripheral
/// * `serial` - (optional) serial port used to send peripheral split message. This argument is enabled only for serial split now
pub async fn run_rmk_split_peripheral<
    #[cfg(all(feature = "_ble", feature = "subrating"))] C: Controller + ControllerCmdSync<LeSetHostFeature>,
    #[cfg(all(feature = "_ble", not(feature = "subrating")))] C: Controller,
    #[cfg(not(feature = "_ble"))] S: Write + Read,
>(
    #[cfg(feature = "_ble")] id: usize,
    #[cfg(feature = "_ble")] controller: C,
    #[cfg(feature = "_ble")] address: [u8; 6],
    #[cfg(not(feature = "_ble"))] serial: S,
) {
    #[cfg(not(feature = "_ble"))]
    {
        let mut peripheral = SplitPeripheral::new(SerialSplitDriver::new(serial));
        loop {
            peripheral.run().await;
        }
    }

    #[cfg(feature = "_ble")]
    {
        // Exactly one link — the central.
        let mut resources: HostResources<DefaultPacketPool, 1, 4> = HostResources::new();
        let stack = trouble_host::new(controller, &mut resources)
            .set_random_address(Address::random(address))
            .build();
        crate::split::ble::peripheral::initialize_nrf_ble_split_peripheral_and_run(id, &stack)
            .await;
    }
}

/// The split peripheral instance.
pub(crate) struct SplitPeripheral<S: SplitWriter + SplitReader> {
    split_driver: S,
    #[cfg(feature = "dfu_split")]
    dfu_handler: Option<crate::dfu::SplitDfuHandler>,
}

impl<S: SplitWriter + SplitReader> SplitPeripheral<S> {
    async fn send(&mut self, message: &SplitMessage) -> Result<(), ()> {
        for attempt in 0..3 {
            match self.split_driver.write(message).await {
                Ok(_) => return Ok(()),
                Err(super::driver::SplitDriverError::Disconnected) => return Err(()),
                Err(_) => {
                    if attempt < 2 {
                        embassy_time::Timer::after_millis(10u64 << attempt).await;
                    }
                }
            }
        }
        Err(())
    }
    pub(crate) fn new(split_driver: S) -> Self {
        Self {
            split_driver,
            #[cfg(feature = "dfu_split")]
            dfu_handler: None,
        }
    }

    /// Run the peripheral keyboard service.
    ///
    /// The peripheral uses the general matrix, does scanning and sends key events through `SplitWriter`.
    /// It also receives split messages from the central through `SplitReader`.
    pub(crate) async fn run(&mut self) {
        // Proactively announce our firmware hash so the central can detect
        // us even when it booted first and already gave up waiting for a query response.
        #[cfg(feature = "dfu_split")]
        {
            let hash = crate::dfu::read_embedded_firmware_hash();
            self.split_driver
                .write(&SplitMessage::FirmwareHashResponse(hash))
                .await
                .ok();
        }

        #[cfg(not(feature = "_ble"))]
        let mut key_sub = KeyboardEvent::subscriber();
        #[cfg(feature = "_ble")]
        let mut resync_pending = true;
        #[cfg(feature = "_ble")]
        let mut hybrid = false;
        #[cfg(feature = "_ble")]
        let hello_deadline = embassy_time::Instant::now() + embassy_time::Duration::from_secs(4);
        #[cfg(feature = "_ble")]
        let mut link = false;
        #[cfg(feature = "_ble")]
        let mut extended_link = false;
        #[cfg(feature = "_ble")]
        let mut timed = false;
        #[cfg(feature = "_ble")]
        let mut report_due = embassy_time::Instant::now();
        #[cfg(feature = "_ble")]
        let mut repair_due = report_due;
        #[cfg(feature = "_ble")]
        let mut last_image = None;
        #[cfg(feature = "_ble")]
        let mut pending_wake: Option<(u8, u32, u32)> = None;
        let mut remote_palette = crate::panda_colors::RemotePalette::default();
        let mut palette_rx = super::panda_sync::PaletteRx::new();
        let mut stats_rx = crate::panda_stats_model::RemoteRx::new();
        let mut modern = false;
        let mut pending_ack: Option<SplitMessage> = None;
        #[cfg(feature = "_ble")]
        let mut charging_state_sub = ChargingStateEvent::subscriber();
        let mut pointing_sub = PointingEvent::subscriber();
        #[cfg(feature = "_ble")]
        let mut battery_sub = BatteryStatusEvent::subscriber();

        loop {
            let read_message_to_send = async {
                let next_key = async {
                    #[cfg(feature = "_ble")]
                    {
                        match super::ble::peripheral::reconnect_next_key(
                            link,
                            extended_link,
                            repair_due,
                        )
                        .await
                        {
                            None => SplitMessage::PandaHello {
                                version: 0,
                                capabilities: 0,
                            },
                            Some((_, frame, history, spans)) if link => {
                                link_frame(extended_link, frame, history, timed, spans)
                            }
                            Some((key, frame, _, _))
                                if hybrid
                                    && matches!(
                                        key.pos,
                                        crate::event::KeyboardEventPos::Key(_)
                                    ) =>
                            {
                                let mut image = super::hybrid_model::Frame::unpack(frame);
                                image.held &= (1 << 30) - 1;
                                SplitMessage::PandaHybridFrame(image.pack())
                            }
                            Some((key, _, _, _)) => SplitMessage::Key(key),
                        }
                    }
                    #[cfg(not(feature = "_ble"))]
                    {
                        SplitMessage::Key(key_sub.next_message_pure().await)
                    }
                };
                crate::select_biased_with_feature! {
                    e = next_key.fuse() => e,
                    with_feature("_ble"): _ = async {if resync_pending {embassy_time::Timer::at(hello_deadline).await;} else {core::future::pending::<()>().await;}}.fuse() => SplitMessage::PandaHello{version:0,capabilities:0},
                    with_feature("_ble"): _ = async {if link {embassy_time::Timer::at(repair_due).await;} else {core::future::pending::<()>().await;}}.fuse() => {
                        let (frame,history,spans)=super::hybrid::image();
                        link_frame(extended_link,frame,history,timed,spans)
                    },
                    with_feature("_ble"): _ = async {if link {let _=embassy_futures::select::select(embassy_time::Timer::at(report_due),crate::panda_link::REPORT_WAKE.wait()).await;} else {core::future::pending::<()>().await;}}.fuse()=>SplitMessage::LinkReport(crate::panda_link::report_frame()),
                    ack = async {
                        match pending_ack {
                            Some(message) => message,
                            None => core::future::pending().await,
                        }
                    }.fuse() => ack,
                    with_feature("_ble"): e = charging_state_sub.next_message_pure().fuse() => {
                        SplitMessage::BatteryStatus(BatteryStatus::Available {
                            charge_state: e.charging.into(),
                            level: None,
                        }.into())
                    },
                    e = pointing_sub.next_message_pure().fuse() => SplitMessage::Pointing(e),
                    with_feature("_ble"): e = battery_sub.next_event().fuse() => SplitMessage::BatteryStatus(e),
                }
            };

            match select(read_message_to_send, self.split_driver.read()).await {
                Either::Second(m) => match m {
                    // Process split messages from the central
                    Ok(split_message) => {
                        let mut hello_replied = false;
                        #[cfg(feature = "_ble")]
                        if resync_pending
                            && matches!(split_message, SplitMessage::PandaHello { .. })
                        {
                            resync_pending = false;

                            let (held, tap, revision, frame) =
                                super::ble::peripheral::reconnect_snapshot().await;
                            pending_wake = tap.map(|id| {
                                (
                                    id,
                                    embassy_time::Instant::now().as_millis() as u32,
                                    revision,
                                )
                            });
                            hybrid = matches!(split_message,SplitMessage::PandaHello{version,..} if version>=0x090e);
                            link = matches!(split_message,SplitMessage::PandaHello{version,..} if version>=0x0914);
                            timed = matches!(split_message,SplitMessage::PandaHello{version,..} if version>=0x0935);
                            super::hybrid::GAP_TIMING.store(
                                matches!(split_message,SplitMessage::PandaHello{version,..} if version>=0x0939),
                                core::sync::atomic::Ordering::Relaxed,
                            );
                            extended_link = matches!(split_message,SplitMessage::PandaHello{version,..} if version>=0x091a);
                            super::hybrid::set_legacy(!link);
                            crate::panda_lighting::reset_ripple();
                            crate::panda_history::reset_matrix();
                            crate::panda_stats::reset_remote();
                            crate::panda_link::restore_display(0);
                            crate::DIAGNOSTIC_SPLIT
                                .store(true, core::sync::atomic::Ordering::Relaxed);
                            let fresh = matches!(split_message,SplitMessage::PandaHello{version,..} if version>=0x090d);
                            if fresh {
                                if self
                                    .send(&SplitMessage::PandaHello {
                                        version: crate::panda_system::VERSION,
                                        capabilities: super::panda_sync::CAPABILITIES,
                                    })
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                                hello_replied = true;
                            }
                            if hybrid {
                                let cookie = super::hybrid::begin_right();
                                if self
                                    .send(&if link {
                                        SplitMessage::LinkStart { cookie, frame }
                                    } else {
                                        let mut old = frame;
                                        old[5] &= 0x3f;
                                        SplitMessage::PandaHybridStart { cookie, frame: old }
                                    })
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            let legacy_holds = if hybrid { 0 } else { held };
                            for id in 0..60u8 {
                                if legacy_holds & (1u64 << id) != 0 {
                                    if self
                                        .send(&if fresh {
                                            SplitMessage::PandaResyncHold { id }
                                        } else {
                                            SplitMessage::Key(KeyboardEvent::key(
                                                id / 6,
                                                id % 6,
                                                true,
                                            ))
                                        })
                                        .await
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                            }
                        }
                        match split_message {
                            SplitMessage::PandaHello {
                                capabilities,
                                version,
                            } => {
                                stats_rx.fingers_supported = version >= 0x090d;
                                stats_rx.extended = version >= 0x0909
                                    && capabilities & super::panda_sync::STATS_CAPABILITY != 0;
                                palette_rx.enable_delta(
                                    capabilities & super::panda_sync::DELTA_CAPABILITY != 0,
                                );
                                modern = capabilities & super::panda_sync::BASE_CAPABILITIES
                                    == super::panda_sync::BASE_CAPABILITIES;
                                if !hello_replied
                                    && self
                                        .send(&SplitMessage::PandaHello {
                                            version: crate::panda_system::VERSION,
                                            capabilities: super::panda_sync::CAPABILITIES,
                                        })
                                        .await
                                        .is_err()
                                {
                                    break;
                                }
                                #[cfg(feature = "_ble")]
                                if let Some((id, at, revision)) = pending_wake.take() {
                                    if super::panda_sync::wake_tap_allowed(
                                        at,
                                        embassy_time::Instant::now().as_millis() as u32,
                                        revision,
                                        super::ble::peripheral::reconnect_revision(),
                                        capabilities & super::panda_sync::WAKE_CAPABILITY != 0,
                                    ) {
                                        if self
                                            .send(&SplitMessage::PandaWakeTap { id })
                                            .await
                                            .is_err()
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                            SplitMessage::ConnectionStatus(status) => {
                                trace!("Received central connection status: {:?}", status);
                                update_status(|c| *c = status);
                                // The central sends this only after subscribing to split notifications.
                                #[cfg(feature = "_ble")]
                                self.split_driver
                                    .write(&SplitMessage::BatteryStatus(
                                        crate::input_device::battery::current_battery_status()
                                            .into(),
                                    ))
                                    .await
                                    .ok();
                            }
                            #[cfg(all(feature = "_ble", feature = "storage"))]
                            SplitMessage::ClearPeer => {
                                // Clear the peer address
                                FLASH_CHANNEL
                                    .send(crate::storage::FlashOperationMessage::PeerAddress(
                                        PeerAddress::new(0, false, [0; 6]),
                                    ))
                                    .await;
                            }
                            SplitMessage::KeyboardIndicator(indicator) => {
                                // Publish KeyboardIndicator event
                                publish_event(LedIndicatorEvent::new(
                                    rmk_types::led_indicator::LedIndicator::from_bits(indicator),
                                ));
                            }
                            SplitMessage::PandaKeyColors(offset, data) if !modern => {
                                remote_palette.receive(offset, data)
                            }
                            SplitMessage::Layer(layer) => {
                                crate::panda_ui::LAYER
                                    .store(layer, core::sync::atomic::Ordering::Relaxed);
                                // Publish Layer event
                                publish_event(LayerChangeEvent::new(layer));
                            }
                            #[cfg(feature = "display")]
                            SplitMessage::Wpm(wpm) => publish_event(WpmUpdateEvent::new(wpm)),
                            #[cfg(feature = "display")]
                            SplitMessage::Modifier(bits) => {
                                crate::panda_ui::MODS
                                    .store(bits, core::sync::atomic::Ordering::Relaxed);
                                publish_event(ModifierEvent {
                                    modifier: rmk_types::modifier::ModifierCombination::from_bits(
                                        bits,
                                    ),
                                });
                            }
                            SplitMessage::SleepState(sleeping) => {
                                publish_event(SleepStateEvent::new(sleeping));
                            }
                            // --- dfu_split: firmware update handlers ---
                            #[cfg(feature = "dfu_split")]
                            SplitMessage::FirmwareHashQuery => {
                                let hash = crate::dfu::read_embedded_firmware_hash();
                                info!("dfu_split: hash query, responding with {:#x}", hash);
                                self.split_driver
                                    .write(&SplitMessage::FirmwareHashResponse(hash))
                                    .await
                                    .ok();
                            }
                            #[cfg(feature = "dfu_split")]
                            SplitMessage::FirmwareChunk { offset, len, data } => {
                                if self.dfu_handler.is_none() {
                                    self.dfu_handler = crate::dfu::SplitDfuHandler::new();
                                    if self.dfu_handler.is_none() {
                                        error!(
                                            "dfu_split: FlashManager not initialized, skipping chunk"
                                        );
                                        continue;
                                    }
                                }
                                let handler = self.dfu_handler.as_mut().unwrap();
                                let actual_len = len as usize;
                                let chunk_data = &data.0[..actual_len];
                                match handler.write_chunk(offset as u32, chunk_data) {
                                    Ok(()) => {
                                        debug!(
                                            "dfu_split: wrote {} bytes at offset {}",
                                            actual_len, offset
                                        );
                                        let ack = SplitMessage::FirmwareChunkAck {
                                            offset,
                                            crc: crate::crc32::crc32(chunk_data),
                                        };
                                        self.split_driver.write(&ack).await.ok();
                                    }
                                    Err(()) => {
                                        error!("dfu_split: write error at offset {}", offset)
                                    }
                                }
                            }
                            #[cfg(feature = "dfu_split")]
                            SplitMessage::FirmwareUpdateComplete => {
                                if let Some(ref mut handler) = self.dfu_handler {
                                    let dfu_crc = handler.compute_dfu_crc();
                                    info!("dfu_split: DFU partition CRC: {:#010x}", dfu_crc);
                                    let crc_msg = SplitMessage::FirmwareCrcReport(dfu_crc);
                                    self.split_driver.write(&crc_msg).await.ok();
                                    info!("dfu_split: CRC report sent");

                                    let deadline = embassy_time::Instant::now()
                                        + embassy_time::Duration::from_secs(5);
                                    let ok = loop {
                                        match select(
                                            self.split_driver.read(),
                                            embassy_time::Timer::at(deadline),
                                        )
                                        .await
                                        {
                                            Either::First(Ok(SplitMessage::FirmwareCrcOk)) => {
                                                info!(
                                                    "dfu_split: central confirmed CRC, resetting"
                                                );
                                                break true;
                                            }
                                            Either::First(Ok(SplitMessage::FirmwareCrcFail)) => {
                                                warn!(
                                                    "dfu_split: central rejected CRC, stopping update"
                                                );
                                                break false;
                                            }
                                            Either::First(Ok(_)) => {}
                                            Either::First(Err(e)) => {
                                                error!("read error: {:?}", e);
                                                break false;
                                            }
                                            Either::Second(_) => {
                                                error!("timeout");
                                                break false;
                                            }
                                        }
                                    };

                                    if ok {
                                        self.split_driver
                                            .write(&SplitMessage::FirmwareUpdateConfirm)
                                            .await
                                            .ok();
                                        embassy_time::Timer::after_millis(50).await;
                                        handler.mark_updated_and_reset().ok();
                                    } else {
                                        self.dfu_handler = None;
                                    }
                                } else {
                                    error!("dfu_split: no active DFU session");
                                }
                            }
                            message
                                if modern
                                    || matches!(message, SplitMessage::PandaUiSettings { .. }) =>
                            {
                                apply_control(
                                    message,
                                    &mut palette_rx,
                                    &mut stats_rx,
                                    &mut pending_ack,
                                );
                            }
                            _ => (),
                        }
                    }
                    Err(e) => {
                        error!("Split message read error: {:?}", e);
                        if let crate::split::driver::SplitDriverError::Disconnected = e {
                            break;
                        }
                    }
                },
                Either::First(e) => {
                    #[cfg(feature = "_ble")]
                    if matches!(
                        e,
                        SplitMessage::PandaHello {
                            version: 0,
                            capabilities: 0
                        }
                    ) {
                        // An unnegotiated legacy stream must never race a live wire.
                        // Restart and acquire an ordered baseline instead.
                        return;
                    }
                    #[cfg(feature = "_ble")]
                    if matches!(e, SplitMessage::LinkReport(_)) {
                        crate::panda_link::take_oled_change();
                        report_due =
                            embassy_time::Instant::now() + embassy_time::Duration::from_secs(1);
                    }
                    #[cfg(feature = "_ble")]
                    if let SplitMessage::LinkFrame { frame, .. }
                    | SplitMessage::LinkFrame8 { frame, .. }
                    | SplitMessage::LinkTimed53 { frame, .. } = e
                    {
                        let now = embassy_time::Instant::now();
                        let seq = super::hybrid_model::Frame::unpack(frame).seq;
                        repair_due = now
                            + embassy_time::Duration::from_millis(
                                if last_image == Some(seq)
                                    && (!extended_link
                                        || super::hybrid_model::Frame::unpack(frame).held == 0)
                                {
                                    1000
                                } else {
                                    super::hybrid_model::REPAIR_MS
                                },
                            );
                        last_image = Some(seq);
                    }
                    #[cfg(feature = "_ble")]
                    if matches!(e,SplitMessage::Key(key) if key.pressed)
                        || matches!(
                            e,
                            SplitMessage::PandaHybridFrame(_)
                                | SplitMessage::LinkFrame { .. }
                                | SplitMessage::LinkFrame8 { .. }
                                | SplitMessage::LinkTimed53 { .. }
                        )
                    {
                        pending_wake = None;
                    }
                    debug!("Writing split message {:?} to central", e);
                    if matches!(e, SplitMessage::Key(_)) {
                        crate::panda_lighting::wake();
                        crate::panda_system::record_activity(embassy_time::Instant::now().as_millis());
                    }
                    if matches!(
                        e,
                        SplitMessage::PandaPaletteAck { .. }
                            | SplitMessage::LiveAck(_)
                            | SplitMessage::UiAck53(..)
                    ) {
                        pending_ack = None;
                        // No retry sleeps on the input path. An absent ACK
                        // triggers the central's bounded full-frame retry.
                        if matches!(
                            self.split_driver.write(&e).await,
                            Err(super::driver::SplitDriverError::Disconnected)
                        ) {
                            break;
                        }
                    } else if self.send(&e).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}

fn apply_stats(snapshot: crate::panda_stats::Snapshot, time: u32) {
    if snapshot.page != 0 {
        crate::panda_history::clear_matrix();
    }
    crate::panda_stats::receive(snapshot, time);
}

/// The same allowlist and receiver state machine serve both links. Peer
/// clearing, firmware and host controls cannot arrive over the wire.
pub(super) fn apply_control(
    message: SplitMessage,
    palette_rx: &mut super::panda_sync::PaletteRx,
    stats_rx: &mut crate::panda_stats_model::RemoteRx,
    pending_ack: &mut Option<SplitMessage>,
) {
    let mut challenge = 0;
    let message = match message {
        SplitMessage::Ui53(
            [mode, brightness, layer, mods, leds, lo, hi, hue, sat, speed],
            token,
            _,
        ) => {
            challenge = token;
            if mode == 9 {
                crate::panda_lighting::enable_remote_ripple();
            }
            SplitMessage::PandaUiSettings {
                mode,
                brightness,
                layer,
                mods,
                leds,
                wpm: u16::from_le_bytes([lo, hi]),
                hue,
                sat,
                speed,
            }
        }
        m => m,
    };
    match message {
        SplitMessage::Ripple53(d) => {
            crate::panda_lighting::receive_ripple(
                d,
                embassy_time::Instant::now().as_millis() as u32,
            );
        }
        SplitMessage::LivePrefs(opts, epoch) => {
            use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
            static LAST: AtomicU32 = AtomicU32::new(0);
            if LAST.swap(epoch, Relaxed) != epoch {
                crate::panda_history::reset();
                crate::panda_stats::reset_remote();
                *stats_rx = crate::panda_stats_model::RemoteRx::new();
                stats_rx.extended = true;
                stats_rx.fingers_supported = true;
            }
            if opts != crate::panda_link::display_options() {
                crate::panda_link::restore_display(opts);
                if !crate::panda_history::live_requested() {
                    crate::panda_history::clear_matrix();
                }
                crate::panda_lighting::OLED_WAKE.signal(());
            }
        }
        SplitMessage::Live49(d) if crate::panda_history::live_requested() => {
            crate::panda_history::receive49(d)
        }
        SplitMessage::LivePing(stamp) if pending_ack.is_none() => {
            *pending_ack = Some(SplitMessage::LiveAck(stamp));
        }
        SplitMessage::LinkConfig { data, route } => {
            crate::panda_link::receive_config(data);
            if !crate::panda_history::live_requested() {
                crate::panda_history::clear_matrix();
            }
            #[cfg(feature = "_ble")]
            super::hybrid::receive_route(route);
        }
        SplitMessage::LinkHistory {
            part,
            epoch,
            samples,
            average,
            period,
        } => {
            if part != 2 || crate::panda_link::settings()[1] == 1 {
                crate::panda_history::receive(part, epoch, samples, average, period);
            }
        }
        SplitMessage::PandaSystemSettings {
            clock,
            activity,
            power,
            timeout,
            menu_timeout,
            contrast,
            flags,
            animation,
        } => {
            use crate::panda_system as system;
            use core::sync::atomic::Ordering::Relaxed;
            let uptime = embassy_time::Instant::now().as_millis();
            let local = uptime as u32;
            system::PHASE_OFFSET.store(clock.wrapping_sub(local), Relaxed);
            let current = system::activity_at(uptime);
            let activity = super::panda_sync::merge_activity(
                local,
                current,
                clock,
                activity,
            );
            if crate::panda_link::shared() {
                if activity != current {
                    system::record_activity(uptime - u64::from(local.wrapping_sub(activity)));
                }
            } else if flags & 5 == 5 {
                crate::panda_stats::wake_page(local);
            }
            system::POWER.store(power.min(2), Relaxed);
            crate::panda_lighting::wake();
            system::TIMEOUT.store(timeout.min(3), Relaxed);
            system::MENU_TIMEOUT.store(menu_timeout.min(3), Relaxed);
            system::CONTRAST.store(contrast, Relaxed);
            system::DISPLAY.store(flags & 1 != 0, Relaxed);
            system::RGB_TIMEOUT.store((flags >> 4) & 3, Relaxed);
            system::DEBOUNCE.store(flags >> 6, Relaxed);
            system::TEST.store(flags & 2 != 0, Relaxed);
            system::ANIMATION.store(animation.min(2), Relaxed);
        }
        SplitMessage::PandaLightingSettings { zone, flags } => {
            crate::panda_lighting::wake();
            use crate::panda_lighting as light;
            use core::sync::atomic::Ordering::Relaxed;
            light::ZONE.store(zone.min(2), Relaxed);
            light::CAPS_INDICATOR.store(flags & 1 != 0, Relaxed);
            light::LOW_BATTERY.store(flags & 2 != 0, Relaxed);
        }
        SplitMessage::PandaRightPreferences { flags } => crate::panda_prefs::receive_right(flags),
        SplitMessage::PandaStatsFingers {
            epoch,
            part,
            counts,
        } => {
            if let Some((snapshot, time)) = stats_rx.fingers(epoch, part, counts) {
                apply_stats(snapshot, time);
            }
        }
        SplitMessage::PandaStatsCore {
            epoch,
            total,
            session,
            active_secs,
            lifetime_secs,
            best,
            achievements,
            page,
        } => {
            let core = crate::panda_stats::Snapshot {
                total,
                session,
                active_secs,
                lifetime_secs,
                best,
                achievements: achievements as u32,
                page,
                ..Default::default()
            };
            if let Some((snapshot, time)) = stats_rx.core(epoch, core) {
                apply_stats(snapshot, time);
            }
        }
        SplitMessage::PandaStatsExtra {
            epoch,
            left_keys,
            right_keys,
            combo,
            combo_best,
            session_best,
        } => {
            if let Some((snapshot, time)) = stats_rx.extra(
                epoch,
                left_keys,
                right_keys,
                combo,
                combo_best,
                session_best,
            ) {
                apply_stats(snapshot, time);
            }
        }
        SplitMessage::PandaStatsLive {
            epoch,
            physical,
            session_physical,
            award,
            award_value,
            award_ms,
        } => {
            let now = embassy_time::Instant::now().as_millis() as u32;
            if let Some((snapshot, time)) = stats_rx.live(
                epoch,
                physical,
                session_physical,
                award,
                award_value,
                award_ms,
                now,
            ) {
                apply_stats(snapshot, time);
            }
        }
        SplitMessage::PandaTestState {
            count,
            row,
            col,
            encoder,
        } => {
            use crate::panda_system as system;
            use core::sync::atomic::Ordering::Relaxed;
            system::TEST_COUNT.store(count, Relaxed);
            system::TEST_ROW.store(row, Relaxed);
            system::TEST_COL.store(col, Relaxed);
            system::TEST_ENCODER.store(encoder, Relaxed);
        }
        SplitMessage::PandaPalettePart {
            generation,
            part,
            data,
        } => {
            let received = palette_rx.receive(generation, part, data);
            if let Some(palette) = received.apply {
                crate::panda_lighting::wake();
                use core::sync::atomic::Ordering::Relaxed;
                for (target, value) in crate::panda_colors::REMOTE.iter().zip(palette) {
                    target.store(value, Relaxed);
                }
                if !received.immediate {
                    crate::panda_colors::REMOTE_BLEND.fetch_add(1, Relaxed);
                }
                crate::panda_colors::REVISION.fetch_add(1, Relaxed);
            }
            if let Some((generation, checksum)) = received.ack {
                // A single outstanding generation needs one ACK.
                // Ready key events always win the next dispatch.
                *pending_ack = Some(SplitMessage::PandaPaletteAck {
                    generation,
                    checksum,
                });
            }
        }
        SplitMessage::PandaUiSettings {
            mode,
            brightness,
            layer,
            mods,
            leds,
            wpm,
            hue,
            sat,
            speed,
        } => {
            use crate::panda_ui as ui;
            use core::sync::atomic::Ordering::Relaxed;
            crate::panda_lighting::wake();
            ui::RGB.store(mode, Relaxed);
            ui::BRIGHT.store(brightness, Relaxed);
            ui::LAYER.store(layer, Relaxed);
            ui::MODS.store(mods, Relaxed);
            ui::LEDS.store(leds, Relaxed);
            ui::WPM.store(wpm, Relaxed);
            if challenge != 0 && pending_ack.is_none() {
                let (fps, age) = crate::panda_history::metrics();
                *pending_ack = Some(SplitMessage::UiAck53(challenge, fps, age));
            }
            #[cfg(feature = "_ble")]
            super::hybrid::mark_ready();
            crate::panda_lighting::HUE.store(hue, Relaxed);
            crate::panda_lighting::SAT.store(sat, Relaxed);
            crate::panda_lighting::SPEED.store(speed, Relaxed);
        }

        _ => (),
    }
}

#[cfg(feature = "_ble")]
fn link_frame(
    extended: bool,
    frame: [u8; 6],
    history: [u8; 8],
    timed: bool,
    spans: [u16; 2],
) -> SplitMessage {
    if timed {
        SplitMessage::LinkTimed53 {
            frame,
            history: super::hybrid_model::timed_history(history, spans),
        }
    } else if extended {
        SplitMessage::LinkFrame8 { frame, history }
    } else {
        SplitMessage::LinkFrame {
            frame,
            history: [history[0], history[1], history[2]],
        }
    }
}

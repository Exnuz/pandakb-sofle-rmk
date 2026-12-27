//! The abstracted driver layer of the split keyboard.
//!
use core::cell::Cell;
use core::sync::atomic::Ordering::Relaxed;

use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::Mutex as BlockingMutex;
use embassy_time::{Duration, Instant, Timer};
use futures::FutureExt;
use rmk_types::battery::BatteryStatus;
#[cfg(feature = "rynk")]
use rmk_types::protocol::rynk::PeripheralStatus;

use super::{PeripheralMatrixConfig, SplitMessage};
#[cfg(feature = "_ble")]
use crate::event::{BatteryStatusEvent, PeripheralBatteryEvent};
use crate::event::{
    KeyboardEvent, KeyboardEventPos, PeripheralConnectedEvent, SubscribableEvent, publish_event,
    publish_event_async,
};
use crate::panda_colors::{PALETTE_BYTES, PALETTE_PART_BYTES, PALETTE_PARTS};

pub(super) struct PandaSync {
    pub(super) link: bool,
    extended_link: bool,
    config: Option<([u8; 12], u8)>,
    config_due: Instant,
    history_due: Instant,
    matrix: crate::panda_history::MatrixTx,
    matrix_poll: bool,
    initial: super::panda_sync::UiSync,
    ripple: Option<(u32, u32)>,
    ripple_seq: u32,
    repeat_live: bool,
    live_options: Option<(u16, u32)>,
    last_graph: Option<([u8; 30], u16, u8)>,
    graph_refresh: Instant,
    history: [Option<SplitMessage>; 2],
    poll_at: Instant,
    refresh_at: Instant,
    settings: Option<([u8; 8], u16)>,
    pending_settings: Option<SplitMessage>,
    palette: Option<[u8; PALETTE_BYTES]>,
    part: u8,
    modern: bool,
    stats_peer: bool,
    extended: bool,
    newest: bool,
    right_preferences: Option<u16>,
    pending_right: Option<SplitMessage>,
    pending_fingers: [Option<SplitMessage>; 2],
    blink_flags: bool,
    pending_extra: Option<SplitMessage>,
    lighting_peer: bool,
    lighting_settings: Option<[u8; 2]>,
    pending_lighting: Option<SplitMessage>,
    stats_key: Option<[u32; 13]>,
    stats_epoch: u16,
    stats_due: Instant,
    stats_refresh: Instant,
    pending_stats_core: Option<SplitMessage>,
    pending_stats_live: Option<SplitMessage>,
    tx: super::panda_sync::PaletteTx,
    palette_key: Option<(u32, u32, u8, u8, u64, u8, u8, u8, u8)>,
    blink: bool,
    palette_active: bool,
    offered_origin: Option<(u32, u8, u8)>,
    system: Option<[u8; 6]>,
    last_activity: u32,
    test: Option<[u8; 4]>,
    pending_system: Option<SplitMessage>,
    pending_test: Option<SplitMessage>,
    system_refresh: Instant,
    hello_at: Instant,
    hello_attempts: u8,
}

impl PandaSync {
    pub(super) fn new() -> Self {
        Self {
            link: false,
            extended_link: false,
            config: None,
            config_due: Instant::now(),
            history_due: Instant::now(),
            matrix: Default::default(),
            matrix_poll: true,
            initial: Default::default(),
            ripple: None,
            ripple_seq: 0,
            repeat_live: false,
            live_options: None,
            last_graph: None,
            graph_refresh: Instant::now(),
            history: [None; 2],
            poll_at: Instant::now(),
            refresh_at: Instant::now(),
            settings: None,
            pending_settings: None,
            palette: None,
            part: PALETTE_PARTS,
            modern: false,
            stats_peer: false,
            extended: false,
            newest: false,
            right_preferences: None,
            pending_right: None,
            pending_fingers: [None; 2],
            blink_flags: false,
            pending_extra: None,
            lighting_peer: false,
            lighting_settings: None,
            pending_lighting: None,
            stats_key: None,
            stats_epoch: 0,
            stats_due: Instant::now(),
            stats_refresh: Instant::now(),
            pending_stats_core: None,
            pending_stats_live: None,
            tx: super::panda_sync::PaletteTx::new(),
            palette_key: None,
            blink: false,
            palette_active: false,
            offered_origin: None,
            system: None,
            last_activity: 0,
            test: None,
            pending_system: None,
            pending_test: None,
            system_refresh: Instant::now(),
            hello_at: Instant::now(),
            hello_attempts: 0,
        }
    }

    pub(super) fn hello(&mut self, capabilities: u8, version: u16) {
        self.link = version >= 0x0914;
        self.extended_link = version >= 0x091a;
        self.extended = version >= 0x0909;
        self.newest = version >= 0x090d;
        self.tx
            .enable_delta(capabilities & super::panda_sync::DELTA_CAPABILITY != 0);
        self.stats_peer = capabilities & super::panda_sync::STATS_CAPABILITY != 0;
        self.lighting_peer = capabilities & super::panda_sync::LIGHTING_CAPABILITY != 0;
        if capabilities & super::panda_sync::BASE_CAPABILITIES
            == super::panda_sync::BASE_CAPABILITIES
            && !self.modern
        {
            self.modern = true;
            self.settings = None;
            self.system = None;
            self.palette = None;
            self.palette_key = None;
            self.part = PALETTE_PARTS;
            self.refresh_at = Instant::now();
            self.system_refresh = Instant::now();
        }
        self.hello_attempts = 3;
    }

    pub(super) fn acknowledge(&mut self, generation: u16, checksum: u32) {
        self.tx.acknowledge(generation, checksum);
    }
    pub(super) fn ui_ack(&mut self, token: u32, fps: u8, age: u16, radio: bool) {
        if let Some((first, rtt)) = self
            .initial
            .accept(Instant::now().as_millis(), token)
        {
            crate::panda_link::ui_metrics(fps, age, first, rtt, radio);
        }
    }
    pub(super) async fn next(&mut self) -> SplitMessage {
        use crate::{panda_lighting as lighting, panda_ui as ui};
        loop {
            let visible = super::panda_sync::palette_visible(
                Instant::now().as_millis() as u32,
                crate::panda_system::LAST_ACTIVITY.load(Relaxed),
                ui::BRIGHT.load(Relaxed),
                crate::panda_link::power(
                    ui::usb_powered(),
                    crate::panda_system::POWER.load(Relaxed),
                ),
                crate::panda_system::RGB_TIMEOUT.load(Relaxed),
                ui::usb_powered(),
                ui::PAGE.load(Relaxed) != 0,
            );
            // The other side can use a different supply or a different brightness.
            let visible = if self.link && crate::panda_link::peer_fresh() {
                crate::panda_link::right_visible()
            } else {
                visible
            };
            let mut wants_live = false;
            let mut live = false;
            let v53 = self.link && crate::panda_system::RIGHT_VERSION.load(Relaxed) >= 0x0935;
            let modern_live = crate::panda_system::RIGHT_VERSION.load(Relaxed) >= 0x0931;
            if self.link {
                let t = Instant::now();
                #[cfg(feature = "_ble")]
                let route = super::hybrid::last_route();
                #[cfg(not(feature = "_ble"))]
                let route = 0;
                let mut data = crate::panda_link::config_frame();
                if !self.extended_link {
                    data[10] = 1;
                    data[1] = data[1].min(2);
                }
                if t >= self.config_due || self.config != Some((data, route)) {
                    crate::panda_link::report_route(route);
                    if t >= self.config_due {
                        self.repeat_live = true;
                        self.config_due = t + Duration::from_secs(1);
                    }
                    self.config = Some((data, route));
                    return SplitMessage::LinkConfig { data, route };
                }
                let page = crate::panda_stats::current_page();
                if modern_live {
                    let opts = (
                        crate::panda_link::display_options(),
                        crate::panda_stats::reset_epoch(),
                    );
                    if self.repeat_live || self.live_options != Some(opts) {
                        self.repeat_live = false;
                        if self.live_options.is_some_and(|prev| prev.1 != opts.1) {
                            self.history = [None; 2];
                            self.history_due = t;
                            self.last_graph = None;
                            self.pending_stats_core = None;
                            self.pending_stats_live = None;
                            self.pending_fingers = [None; 2];
                            self.pending_extra = None;
                            self.stats_key = None;
                            self.stats_due = t;
                            self.pending_settings = None;
                            self.settings = None;
                            self.refresh_at = t;
                        }
                        self.live_options = Some(opts);
                        return SplitMessage::LivePrefs(opts.0, opts.1);
                    }
                    if !v53
                        && crate::DIAGNOSTIC_SPLIT.load(Relaxed)
                        && let Some(stamp) = crate::panda_link::probe()
                    {
                        return SplitMessage::LivePing(stamp);
                    }
                }
                if if modern_live {
                    page == 0 && crate::panda_history::live_requested()
                } else {
                    crate::panda_history::live_enabled(
                        crate::panda_system::RIGHT_VERSION.load(Relaxed),
                        data[1],
                        page,
                    )
                } {
                    wants_live = crate::panda_system::DISPLAY.load(Relaxed);
                    live = wants_live && crate::panda_link::right_oled();
                    self.last_graph = None;
                    self.history = [None; 2];
                    self.history_due = t;
                } else if t >= self.history_due {
                    self.history_due = t + Duration::from_secs(1);
                    if crate::panda_stats::snapshot(t.as_millis() as u32).page == 0
                        && crate::panda_system::DISPLAY.load(Relaxed)
                        && (!self.extended_link || crate::panda_link::right_oled())
                    {
                        let (epoch, first, average, period) = crate::panda_history::part(0);
                        let (_, second, _, _) = crate::panda_history::part(1);
                        let mut graph = [0; 30];
                        graph[..15].copy_from_slice(&first);
                        graph[15..].copy_from_slice(&second);
                        let image = (graph, average, period);
                        if epoch != 0 && (self.last_graph != Some(image) || t >= self.graph_refresh)
                        {
                            self.last_graph = Some(image);
                            self.graph_refresh = t + Duration::from_secs(2);
                            for (i, samples) in [first, second].into_iter().enumerate() {
                                self.history[i] = Some(SplitMessage::LinkHistory {
                                    part: i as u8,
                                    epoch,
                                    samples,
                                    average,
                                    period,
                                });
                            }
                        }
                    } else {
                        self.last_graph = None;
                        self.history = [None; 2];
                    }
                }
            }
            self.tx
                .set_retry_floor(super::panda_sync::palette_retry_floor(
                    crate::panda_link::power(
                        ui::usb_powered(),
                        crate::panda_system::POWER.load(Relaxed),
                    ),
                    visible,
                ));
            if self.modern {
                let previous_retries = self.tx.retries();
                let next = self.tx.next(Instant::now().as_millis() as u32);
                if self.tx.retries() != previous_retries {
                    let _ = crate::panda_system::RETRIES
                        .try_update(Relaxed, Relaxed, |v| Some(v.saturating_add(1)));
                }
                if let Some((generation, part, data)) = next {
                    return SplitMessage::PandaPalettePart {
                        generation,
                        part,
                        data,
                    };
                }
            } else if let Some(palette) = &self.palette
                && self.part < PALETTE_PARTS
            {
                let start = self.part as usize * PALETTE_PART_BYTES;
                self.part += 1;
                let mut bytes = [0; PALETTE_PART_BYTES];
                bytes.copy_from_slice(&palette[start..start + PALETTE_PART_BYTES]);
                return SplitMessage::PandaKeyColors((start / 3) as u8, bytes);
            }
            let wait_for_palette = self.modern
                && !self.palette_active
                // The first complete generation is safe to show even if a newer
                // animation frame was coalesced while its ACK was in flight.
                && !(v53 && matches!(self.pending_settings,Some(SplitMessage::PandaUiSettings {mode:9,..})))
                && !self.tx.ready_to_display()
                && matches!(
                    self.pending_settings,
                    Some(SplitMessage::PandaUiSettings { mode: 8 | 9, .. })
                );
            if !wait_for_palette {
                if let Some(settings) = self.pending_settings.take() {
                    self.palette_active =
                        matches!(settings, SplitMessage::PandaUiSettings { mode: 8 | 9, .. });
                    if v53
                        && let SplitMessage::PandaUiSettings {
                            mode,
                            brightness,
                            layer,
                            mods,
                            leds,
                            wpm,
                            hue,
                            sat,
                            speed,
                        } = settings
                    {
                        let stamp = Instant::now().as_millis();
                        let token =
                            if crate::panda_link::needs_metrics() || self.initial.request(stamp) {
                                let token = crate::panda_link::next_ui_token();
                                self.initial.sent(stamp, token);
                                token
                            } else {
                                0
                            };
                        let [lo, hi] = wpm.to_le_bytes();
                        return SplitMessage::Ui53(
                            [mode, brightness, layer, mods, leds, lo, hi, hue, sat, speed],
                            token,
                            0,
                        );
                    }
                    return settings;
                }
            }
            if let Some(mut settings) = self.pending_system.take() {
                if let SplitMessage::PandaSystemSettings { ref mut clock, .. } = settings {
                    *clock = Instant::now().as_millis() as u32;
                }
                return settings;
            }
            if let Some(test) = self.pending_test.take() {
                return test;
            }
            if let Some(settings) = self.pending_lighting.take() {
                return settings;
            }
            if let Some(settings) = self.pending_right.take() {
                return settings;
            }
            if let Some(stats) = self.pending_stats_core.take() {
                return stats;
            }
            if let Some(stats) = self.pending_stats_live.take() {
                return stats;
            }

            if let Some(extra) = self.pending_extra.take() {
                return extra;
            }
            for part in &mut self.pending_fingers {
                if let Some(message) = part.take() {
                    return message;
                }
            }
            // The new peer renders waves locally. Retransmit a complete
            // age-corrected snapshot only on input or during active repair.
            if v53 && ui::RGB.load(Relaxed) == 9 && visible {
                let t = Instant::now().as_millis() as u32;
                let rev = lighting::REACTIVE_REVISION.load(Relaxed);
                if self.ripple.is_none_or(|(old, at)| {
                    let dt = t.wrapping_sub(at);
                    (old != rev && dt >= 30) || (dt >= 180 && lighting::reactive_active(t.into()))
                }) {
                    self.ripple = Some((rev, t));
                    self.ripple_seq = self.ripple_seq.wrapping_add(1).max(1);
                    return SplitMessage::Ripple53(lighting::ripple_packet(t, self.ripple_seq));
                }
            } else {
                self.ripple = None;
            }
            // One fresh image per poll, after pending settings, palette and stats.
            if self.matrix_poll {
                self.matrix_poll = false;
                if modern_live && live {
                    let eco = crate::panda_link::power(
                        ui::usb_powered(),
                        crate::panda_system::POWER.load(Relaxed),
                    ) == 1;
                    if let Some(data) = self.matrix.snapshot(
                        Instant::now().as_millis(),
                        crate::panda_stats::live_matrix(),
                        crate::panda_history::live_frame_ms(eco),
                    ) {
                        return SplitMessage::Live49(data);
                    }
                } else if let Some((epoch, samples)) = self.matrix.sample(
                    Instant::now().as_millis() as u32,
                    live.then(crate::panda_stats::live_matrix),
                ) {
                    return SplitMessage::LinkHistory {
                        part: 2,
                        epoch,
                        samples,
                        average: 0,
                        period: 0,
                    };
                }
            }
            if !wants_live || !modern_live {
                crate::panda_history::clear_hits();
            }
            for next in &mut self.history {
                if let Some(frame) = next.take() {
                    return frame;
                }
            }
            let activity = crate::panda_system::LAST_ACTIVITY.load(Relaxed);
            let delay = super::panda_sync::poll_period_ms(
                Instant::now().as_millis() as u32,
                activity,
                !self.modern || !self.tx.confirmed() || self.blink || ui::PAGE.load(Relaxed) != 0,
            );
            // The Live deadline may fall between regular 20 ms housekeeping polls.
            // Wake only the matrix on that boundary, without advancing housekeeping.
            if live && modern_live && delay <= 20 {
                let t = Instant::now();
                let eco = crate::panda_link::power(
                    ui::usb_powered(),
                    crate::panda_system::POWER.load(Relaxed),
                ) == 1;
                let remain = self.matrix.until_due(
                    t.as_millis() as u32,
                    crate::panda_history::live_frame_ms(eco),
                );
                let deadline =
                    t + Duration::from_millis(super::panda_sync::live_delay(delay, remain));
                if remain > 0
                    && deadline < self.poll_at
                    && deadline < t + Duration::from_millis(delay)
                {
                    Timer::at(deadline).await;
                    self.matrix_poll = true;
                    continue;
                }
            }
            if delay > 20 {
                select(Timer::at(self.poll_at), lighting::SPLIT_WAKE.wait()).await;
            } else {
                Timer::at(self.poll_at.min(Instant::now() + Duration::from_millis(20))).await;
            }
            let now = Instant::now();
            self.poll_at = now + Duration::from_millis(delay);
            self.matrix_poll = true;
            if self.hello_attempts < 3 && now >= self.hello_at {
                self.hello_attempts += 1;
                self.hello_at = now + Duration::from_secs(1);
                return SplitMessage::PandaHello {
                    version: crate::panda_system::VERSION,
                    capabilities: super::panda_sync::CAPABILITIES,
                };
            }
            let refresh = now >= self.refresh_at;
            if refresh {
                self.refresh_at = now
                    + Duration::from_secs(
                        if self.modern && crate::DIAGNOSTIC_SPLIT.load(Relaxed) {
                            10
                        } else {
                            1
                        },
                    );
            }
            let settings = (
                [
                    ui::RGB.load(Relaxed),
                    ui::BRIGHT.load(Relaxed),
                    ui::LAYER.load(Relaxed),
                    ui::MODS.load(Relaxed),
                    ui::LEDS.load(Relaxed),
                    lighting::HUE.load(Relaxed),
                    lighting::SAT.load(Relaxed),
                    lighting::SPEED.load(Relaxed),
                ],
                ui::WPM.load(Relaxed),
            );
            let ([mode, brightness, layer, mods, leds, hue, sat, speed], wpm) = settings;
            if refresh
                || self.settings != Some(settings)
                || (v53
                    && (self.initial.due(now.as_millis())
                        || crate::panda_link::metrics_requested()))
            {
                if self.settings.is_none_or(|old| old.0[0] != mode) {
                    self.palette_active = false;
                }
                self.settings = Some(settings);
                self.pending_settings = Some(SplitMessage::PandaUiSettings {
                    mode: if mode >= 10 && crate::panda_system::RIGHT_VERSION.load(Relaxed) < 0x0926
                    {
                        5
                    } else if mode == 9 && !self.lighting_peer {
                        8
                    } else {
                        mode
                    },
                    brightness,
                    layer,
                    mods,
                    leds,
                    wpm,
                    hue,
                    sat,
                    speed,
                });
            }
            if mode == 8 || (mode == 9 && !v53) {
                let revision = crate::panda_colors::REVISION.load(Relaxed);
                if self
                    .palette_key
                    .is_none_or(|key| key.0 != revision || key.2 != layer)
                {
                    self.blink_flags = (36..72).any(|led| {
                        crate::panda_colors::FLAGS[layer.min(7) as usize * 72 + led].load(Relaxed)
                            & 8
                            != 0
                    });
                }
                self.blink = visible && self.blink_flags;
                let key = (
                    revision,
                    if mode == 9 && visible {
                        lighting::REACTIVE_REVISION.load(Relaxed)
                    } else {
                        0
                    },
                    layer,
                    leds,
                    if mode == 9 {
                        if visible && lighting::reactive_active(now.as_millis()) {
                            now.as_millis() / 30
                        } else {
                            0
                        }
                    } else if self.blink {
                        u64::from(now.as_millis() as u32) / 800
                    } else {
                        0
                    },
                    mode,
                    hue,
                    sat,
                    u8::from(visible),
                );
                if self.palette_key != Some(key) || (!self.modern && refresh) {
                    self.palette_key = Some(key);
                    let mut palette = [0; PALETTE_BYTES];
                    for (index, rgb) in palette.chunks_exact_mut(3).enumerate() {
                        rgb.copy_from_slice(&lighting::raw_color(
                            mode,
                            layer,
                            u64::from(now.as_millis() as u32),
                            36 + index,
                        ));
                    }
                    if self.palette != Some(palette) || (!self.modern && refresh) {
                        self.palette = Some(palette);
                        if !self.modern {
                            self.part = 0;
                        }
                    }
                }
            } else {
                self.palette = None;
                self.palette_key = None;
                self.offered_origin = None;
                self.blink = false;
                self.tx.clear();
            }
            if self.modern {
                if let Some(palette) = self.palette {
                    if self.tx.confirmed() {
                        let origin = self.palette_key.map(|k| (k.0, k.2, k.5));
                        // Compare against the last offered generation, not a
                        // newer desired frame still waiting on its predecessor.
                        let immediate = mode == 8
                            && origin == self.offered_origin
                            && crate::panda_system::RIGHT_VERSION.load(Relaxed) >= 0x0925;
                        self.tx.offer_frame(palette, immediate);
                        self.offered_origin = origin;
                    }
                    crate::panda_colors::set_sync(
                        self.tx.confirmed() && self.tx.matches(&palette),
                        self.palette_key.map(|key| (key.0, key.2, key.5)),
                    );
                    if !self.tx.confirmed() {
                        self.poll_at = self.poll_at.min(now + Duration::from_millis(20));
                    }
                }
            }
            if self.modern {
                if self.newest {
                    let flags = crate::panda_prefs::right_flags();
                    if refresh || self.right_preferences != Some(flags) {
                        self.right_preferences = Some(flags);
                        self.pending_right = Some(SplitMessage::PandaRightPreferences { flags });
                    }
                }
                use crate::panda_system as system;
                let flags = u8::from(system::DISPLAY.load(Relaxed))
                    | (u8::from(system::TEST.load(Relaxed)) << 1)
                    | (u8::from(crate::panda_stats::page_requested(now.as_millis() as u32)) << 2)
                    | (system::RGB_TIMEOUT.load(Relaxed).min(3) << 4)
                    | (system::DEBOUNCE.load(Relaxed).min(3) << 6);
                let values = [
                    system::POWER.load(Relaxed),
                    system::TIMEOUT.load(Relaxed),
                    system::MENU_TIMEOUT.load(Relaxed),
                    system::CONTRAST.load(Relaxed),
                    flags,
                    system::ANIMATION.load(Relaxed),
                ];
                let activity = system::LAST_ACTIVITY.load(Relaxed);
                // Wake immediately on a new typing burst, then coalesce key
                // presses/releases into the 1 Hz clock/activity heartbeat.
                let wake = activity != self.last_activity
                    && activity.wrapping_sub(self.last_activity) > 2000;
                self.last_activity = activity;
                let heartbeat = now >= self.system_refresh;
                if heartbeat || wake || self.system != Some(values) {
                    self.system = Some(values);
                    self.system_refresh = now
                        + Duration::from_millis(super::panda_sync::metadata_period_ms(
                            now.as_millis() as u32,
                            activity,
                            crate::panda_ui::PAGE.load(Relaxed) != 0,
                        ) as u64);
                    let [power, timeout, menu_timeout, contrast, flags, animation] = values;
                    self.pending_system = Some(SplitMessage::PandaSystemSettings {
                        clock: now.as_millis() as u32,
                        activity,
                        power,
                        timeout,
                        menu_timeout,
                        contrast,
                        flags,
                        animation,
                    });
                }
                if flags & 2 != 0 {
                    let values = [
                        system::TEST_COUNT.load(Relaxed),
                        system::TEST_ROW.load(Relaxed),
                        system::TEST_COL.load(Relaxed),
                        system::TEST_ENCODER.load(Relaxed),
                    ];
                    if heartbeat || self.test != Some(values) {
                        self.test = Some(values);
                        let [count, row, col, encoder] = values;
                        self.pending_test = Some(SplitMessage::PandaTestState {
                            count,
                            row,
                            col,
                            encoder,
                        });
                    }
                } else {
                    self.test = None;
                    self.pending_test = None;
                }
                if self.lighting_peer {
                    let values = [
                        lighting::ZONE.load(Relaxed),
                        u8::from(lighting::CAPS_INDICATOR.load(Relaxed))
                            | (u8::from(lighting::LOW_BATTERY.load(Relaxed)) << 1),
                    ];
                    if heartbeat || self.lighting_settings != Some(values) {
                        self.lighting_settings = Some(values);
                        self.pending_lighting = Some(SplitMessage::PandaLightingSettings {
                            zone: values[0],
                            flags: values[1],
                        });
                    }
                }
                if self.stats_peer
                    && (now >= self.stats_due
                        || self
                            .stats_key
                            .as_ref()
                            .is_some_and(|k| k[0] != u32::from(crate::panda_stats::current_page())))
                {
                    self.stats_due = now
                        + Duration::from_millis(super::panda_sync::stats_period(
                            crate::panda_stats::current_page(),
                            live,
                            (now.as_millis() as u32).wrapping_sub(activity) < 5000,
                        ));
                    let snapshot = crate::panda_stats::snapshot(now.as_millis() as u32);
                    let key = super::panda_sync::stats_visible_key(
                        snapshot.page,
                        snapshot.award,
                        snapshot.award_value,
                        [
                            snapshot.session,
                            snapshot.session_physical,
                            snapshot.active_secs,
                            snapshot.total,
                            snapshot.physical,
                            snapshot.lifetime_secs,
                            snapshot.best as u32,
                            snapshot.session_best as u32,
                            0,
                            snapshot.left_keys,
                            snapshot.right_keys,
                            snapshot.combo,
                            snapshot.combo_best,
                            snapshot.achievements,
                        ],
                        snapshot.fingers,
                    );
                    if self.stats_key != Some(key) || now >= self.stats_refresh {
                        self.stats_key = Some(key);
                        self.stats_refresh = now
                            + Duration::from_millis(
                                super::panda_sync::metadata_period_ms(
                                    now.as_millis() as u32,
                                    crate::panda_system::LAST_ACTIVITY.load(Relaxed),
                                    crate::panda_ui::PAGE.load(Relaxed) != 0,
                                )
                                .min(3000) as u64,
                            );
                        self.stats_epoch = self.stats_epoch.wrapping_add(1);
                        let epoch = self.stats_epoch;
                        self.pending_stats_core = Some(SplitMessage::PandaStatsCore {
                            epoch,
                            total: snapshot.total,
                            session: snapshot.session,
                            active_secs: snapshot.active_secs,
                            lifetime_secs: snapshot.lifetime_secs,
                            best: snapshot.best,
                            achievements: snapshot.achievements as u16,
                            page: if self.newest {
                                snapshot.page
                            } else if self.extended {
                                snapshot.page.min(6)
                            } else {
                                snapshot.page.min(3)
                            },
                        });
                        if self.extended && matches!(snapshot.page, 1 | 4 | 5) {
                            self.pending_extra = Some(SplitMessage::PandaStatsExtra {
                                epoch,
                                left_keys: snapshot.left_keys,
                                right_keys: snapshot.right_keys,
                                combo: snapshot.combo,
                                combo_best: snapshot.combo_best,
                                session_best: snapshot.session_best,
                            });
                        }
                        if self.newest && snapshot.page == 7 {
                            for part in 0..2usize {
                                self.pending_fingers[part] =
                                    Some(SplitMessage::PandaStatsFingers {
                                        epoch,
                                        part: part as u8,
                                        counts: snapshot.fingers[part * 5..part * 5 + 5]
                                            .try_into()
                                            .unwrap(),
                                    });
                            }
                        }
                        self.pending_stats_live = Some(SplitMessage::PandaStatsLive {
                            epoch,
                            physical: snapshot.physical,
                            session_physical: snapshot.session_physical,
                            award: snapshot.award,
                            award_value: snapshot.award_value,
                            award_ms: snapshot.award_ms,
                        });
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(crate) enum SplitDriverError {
    SerialError,
    EmptyMessage,
    DeserializeError,
    SerializeError,
    BleError(u8),
    Disconnected,
}

/// Split message reader from other split devices
pub(crate) trait SplitReader {
    async fn read(&mut self) -> Result<SplitMessage, SplitDriverError>;
}

/// Split message writer to other split devices
pub(crate) trait SplitWriter {
    async fn write(&mut self, message: &SplitMessage) -> Result<usize, SplitDriverError>;
}

/// Live per-peripheral status. Latched here in the transport-agnostic split
/// layer so host services can read a current snapshot at any time, even when
/// no host session was active when the change happened. Wired peripherals
/// never report a battery, so theirs stays `Unavailable`.
#[derive(Copy, Clone, PartialEq, Eq)]
struct PeripheralSlot {
    connected: bool,
    battery: BatteryStatus,
}

static PERIPHERAL_SLOTS: BlockingMutex<
    crate::RawMutex,
    Cell<[PeripheralSlot; crate::SPLIT_PERIPHERALS_NUM]>,
> = BlockingMutex::new(Cell::new(
    [PeripheralSlot {
        connected: false,
        battery: BatteryStatus::Unavailable,
    }; crate::SPLIT_PERIPHERALS_NUM],
));
static HELD_ENCODERS: BlockingMutex<
    crate::RawMutex,
    Cell<[super::panda_sync::EncoderHolds; crate::SPLIT_PERIPHERALS_NUM]>,
> = BlockingMutex::new(Cell::new(
    [super::panda_sync::EncoderHolds::new(); crate::SPLIT_PERIPHERALS_NUM],
));

/// Connection cleanup must release rotary actions as well as matrix keys.
pub(crate) async fn release_peripheral_encoders(id: usize) {
    let mut held = HELD_ENCODERS.lock(|state| {
        let mut all = state.get();
        let Some(slot) = all.get_mut(id) else {
            return super::panda_sync::EncoderHolds::new();
        };
        let held = *slot;
        *slot = super::panda_sync::EncoderHolds::new();
        state.set(all);
        held
    });
    while let Some((id, clockwise)) = held.take_release() {
        use crate::input_device::rotary_encoder::Direction;
        publish_event_async(KeyboardEvent::rotary_encoder(
            id,
            if clockwise {
                Direction::Clockwise
            } else {
                Direction::CounterClockwise
            },
            false,
        ))
        .await;
    }
}

/// Read-modify-write peripheral `id`'s slot. Returns `false` when `id` is out
/// of range or the slot didn't change, so callers skip publishing.
fn update_slot(id: usize, f: impl FnOnce(&mut PeripheralSlot)) -> bool {
    PERIPHERAL_SLOTS.lock(|slots| {
        let mut all = slots.get();
        let Some(slot) = all.get_mut(id) else {
            return false;
        };
        let prev = *slot;
        f(slot);
        if *slot == prev {
            return false;
        }
        slots.set(all);
        true
    })
}

/// Latch peripheral `id`'s connected state and broadcast the change.
pub(crate) fn set_peripheral_connected(id: usize, connected: bool) {
    crate::DIAGNOSTIC_SPLIT.store(connected, core::sync::atomic::Ordering::Relaxed);
    if id == 0 && connected {
        crate::panda_link::reset_ui_metrics();
        crate::panda_colors::set_sync(false, None);
    }
    if id == 0 && !connected {
        #[cfg(feature = "_ble")]
        let wire = super::hybrid::wired_active();
        #[cfg(not(feature = "_ble"))]
        let wire = false;
        if !wire {
            crate::panda_stats::right_disconnected();
        }
        crate::panda_colors::set_sync(false, None);
        if !wire {
            crate::panda_system::RIGHT_VERSION.store(0, Relaxed);
            crate::panda_system::RIGHT_BATTERY.store(255, Relaxed);
            crate::panda_link::forget_peer();
        }
    }
    if update_slot(id, |s| s.connected = connected) {
        crate::panda_lighting::OLED_WAKE.signal(());
        publish_event(PeripheralConnectedEvent { id, connected });
    }
}

/// Latch peripheral `id`'s battery status and broadcast the change.
#[cfg(feature = "_ble")]
pub(crate) fn set_peripheral_battery(id: usize, battery: BatteryStatus) {
    if id == 0 {
        match battery {
            BatteryStatus::Available {
                level: Some(level), ..
            } => crate::panda_system::RIGHT_BATTERY.store(level.min(100), Relaxed),
            BatteryStatus::Unavailable => crate::panda_system::RIGHT_BATTERY.store(255, Relaxed),
            _ => {}
        }
    }
    if update_slot(id, |s| s.battery = battery) {
        publish_event(PeripheralBatteryEvent {
            id,
            state: BatteryStatusEvent(battery),
        });
    }
}

/// Latest battery status reported by peripheral `id`.
#[cfg(feature = "_ble")]
pub(crate) fn current_peripheral_battery_status(id: usize) -> Option<BatteryStatus> {
    PERIPHERAL_SLOTS.lock(|slots| slots.get().get(id).map(|slot| slot.battery))
}

/// Latest snapshot for peripheral `id`, or `None` when `id` is out of range.
#[cfg(feature = "rynk")]
pub(crate) fn current_peripheral_status(id: usize) -> Option<PeripheralStatus> {
    PERIPHERAL_SLOTS.lock(|slots| {
        slots.get().get(id).map(|s| PeripheralStatus {
            connected: s.connected,
            battery: s.battery,
        })
    })
}

#[cfg(all(test, feature = "_ble"))]
mod tests {
    use rmk_types::battery::ChargeState;

    use super::{current_peripheral_battery_status, set_peripheral_battery};

    #[test]
    fn caches_latest_peripheral_battery_status() {
        let status = rmk_types::battery::BatteryStatus::Available {
            charge_state: ChargeState::Discharging,
            level: Some(73),
        };

        set_peripheral_battery(0, status);

        assert_eq!(current_peripheral_battery_status(0), Some(status));
        assert_eq!(
            current_peripheral_battery_status(crate::SPLIT_PERIPHERALS_NUM),
            None
        );
    }
}

/// PeripheralManager runs in central.
/// It reads split message from peripheral and updates key matrix cache of the peripheral.
///
/// When the central scans the matrix, the scanning thread sends sync signal and gets key state cache back.
///
pub(crate) struct PeripheralManager<T: SplitReader + SplitWriter> {
    /// Receiver
    transceiver: T,
    /// Peripheral id
    id: usize,
    /// This peripheral's matrix size and placement in the central's keymap
    matrix_config: PeripheralMatrixConfig,
    #[cfg(feature = "dfu_split")]
    passthrough_crc: crate::crc32::Crc32,
    /// Whether to skip hash comparison and always flash firmware.
    #[cfg(feature = "dfu_split")]
    policy: UpdatePolicy,
}

/// Defines how the central decides whether to flash a peripheral.
#[cfg(feature = "dfu_split")]
#[derive(Clone, Copy)]
pub enum UpdatePolicy {
    /// Compare the firmware hash — only flash when it differs.
    MatchHash,
    /// Always flash the firmware regardless of the current version.
    Force,
}

impl<T: SplitReader + SplitWriter> PeripheralManager<T> {
    pub(crate) fn new(
        transceiver: T,
        id: usize,
        matrix_config: PeripheralMatrixConfig,
        #[cfg(feature = "dfu_split")] policy: UpdatePolicy,
    ) -> Self {
        Self {
            transceiver,
            matrix_config,
            id,
            #[cfg(feature = "dfu_split")]
            passthrough_crc: crate::crc32::Crc32::new(),
            #[cfg(feature = "dfu_split")]
            policy,
        }
    }

    /// Send a message to the peripheral, returning Err on disconnect.
    async fn send(&mut self, msg: &SplitMessage) -> Result<(), ()> {
        debug!("Sending message to peripheral {}: {:?}", self.id, msg);
        for attempt in 0..3 {
            match self.transceiver.write(msg).await {
                Ok(_) => return Ok(()),
                Err(SplitDriverError::Disconnected) => return Err(()),
                Err(e) => {
                    // A fresher snapshot supersedes these. Never sleep while
                    // the very same task owns incoming RIGHT transitions.
                    if matches!(
                        msg,
                        SplitMessage::Live49(_)
                            | SplitMessage::LivePing(_)
                            | SplitMessage::LiveAck(_)
                            | SplitMessage::UiAck53(..)
                            | SplitMessage::Ripple53(_)
                            | SplitMessage::LivePrefs(..)
                            | SplitMessage::LinkHistory { .. }
                    ) {
                        return Ok(());
                    }
                    error!("SplitDriver write error: {:?}", e);
                    if attempt < 2 {
                        Timer::after_millis(10u64 << attempt).await;
                    }
                }
            }
        }
        Err(())
    }

    /// Run the manager.
    ///
    /// The manager receives from the peripheral and publishes input events.
    /// It also syncs the central's `ConnectionStatus` to the peripheral on every
    /// change as an informational signal
    pub(crate) async fn run(
        mut self,
        #[cfg(all(feature = "_ble", feature = "host_lock"))]
        pressed: &mut crate::matrix::MatrixState,
    ) {
        use crate::event::EventSubscriber;

        #[cfg(feature = "_ble")]
        let mut hybrid = false;
        let mut indicator_sub = crate::event::LedIndicatorEvent::subscriber();
        let mut layer_sub = crate::event::LayerChangeEvent::subscriber();
        // Subscribe before the initial send so any change racing past the
        // snapshot is still delivered to us.
        let mut connection_sub = crate::event::ConnectionStatusChangeEvent::subscriber();
        #[cfg(feature = "_ble")]
        let mut clear_peer_sub = crate::event::ClearPeerEvent::subscriber();
        #[cfg(feature = "display")]
        let mut wpm_sub = crate::event::WpmUpdateEvent::subscriber();
        #[cfg(feature = "display")]
        let mut modifier_sub = crate::event::ModifierEvent::subscriber();
        let mut sleep_sub = crate::event::SleepStateEvent::subscriber();

        // Send the current state once on startup so the peripheral matches us
        // even when no transition has happened since the central booted.
        if self
            .send(&SplitMessage::ConnectionStatus(
                crate::state::current_connection_status(),
            ))
            .await
            .is_err()
        {
            return;
        }

        #[cfg(feature = "dfu_split")]
        self.check_firmware_update().await;

        let mut panda_sync = PandaSync::new();
        let mut allow_wake = false;
        let mut wake_seen = false;
        loop {
            #[cfg(feature = "dfu_split")]
            if crate::dfu::passthrough_pending(self.id) {
                self.handle_passthrough().await;
                continue;
            }

            // Use select_biased_with_feature to handle feature-gated subscriber arms
            let modern = panda_sync.modern;
            let next_event_to_peri = async {
                loop {
                    let message = crate::select_biased_with_feature! {
                        e = indicator_sub.next_event().fuse() => SplitMessage::KeyboardIndicator(e.0.into_bits()),
                        e = layer_sub.next_event().fuse() => SplitMessage::Layer(e.0),
                        e = connection_sub.next_event().fuse() => SplitMessage::ConnectionStatus(e.0),
                        with_feature("_ble"): _ = clear_peer_sub.next_event().fuse() => {
                            #[cfg(feature = "storage")]
                            {
                                use {crate::channel::FLASH_CHANNEL, crate::split::ble::PeerAddress, crate::storage::FlashOperationMessage};
                                FLASH_CHANNEL
                                    .send(FlashOperationMessage::PeerAddress(PeerAddress::new(self.id as u8, false, [0; 6])))
                                    .await;
                            }
                            SplitMessage::ClearPeer
                        },
                        msg = async {
                            // A negotiated BLE peer must first provide its input baseline.
                            // Until then the standalone task still owns control traffic.
                            #[cfg(feature = "_ble")]
                            if panda_sync.link && !hybrid {
                                core::future::pending::<()>().await;
                            }
                            panda_sync.next().await
                        }.fuse() => msg,
                        e = sleep_sub.next_event().fuse() => SplitMessage::SleepState(e.0),
                        with_feature("display"): e = wpm_sub.next_event().fuse() => SplitMessage::Wpm(e.0),
                        with_feature("display"): e = modifier_sub.next_event().fuse() => SplitMessage::Modifier(e.modifier.into_bits()),
                    };
                    if modern
                        && matches!(
                            message,
                            SplitMessage::KeyboardIndicator(_) | SplitMessage::Layer(_)
                        )
                    {
                        continue;
                    }
                    #[cfg(feature = "display")]
                    if modern && matches!(message, SplitMessage::Wpm(_) | SplitMessage::Modifier(_))
                    {
                        continue;
                    }
                    return message;
                }
            };

            #[cfg(feature = "dfu_split")]
            let event_or_signal = select(next_event_to_peri, crate::dfu::PASSTHROUGH_SIGNAL.wait());
            #[cfg(not(feature = "dfu_split"))]
            let event_or_signal = next_event_to_peri;

            match select(self.transceiver.read(), event_or_signal).await {
                Either::First(read_result) => match read_result {
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::UiAck53(token, fps, age)) if self.id == 0 && hybrid => {
                        panda_sync.ui_ack(token, fps, age, true);
                    }
                    Ok(SplitMessage::LiveAck(stamp)) if self.id == 0 && hybrid => {
                        crate::panda_link::ble_echo(stamp);
                    }
                    #[cfg(feature = "dfu_split")]
                    Ok(SplitMessage::FirmwareHashResponse(hash)) => {
                        self.handle_proactive_hash(hash).await;
                    }
                    Ok(SplitMessage::PandaHello {
                        version,
                        capabilities,
                    }) => {
                        if self.id == 0 {
                            crate::panda_system::RIGHT_VERSION.store(version, Relaxed);
                        }
                        #[cfg(feature = "_ble")]
                        if self.id == 0 && version < 0x0914 {
                            super::hybrid::set_legacy(true);
                            set_peripheral_connected(self.id, true);
                        }
                        allow_wake = capabilities & super::panda_sync::WAKE_CAPABILITY != 0;
                        panda_sync.hello(capabilities, version);
                    }
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::LinkStart { cookie, frame })
                        if self.id == 0
                            && cookie != 0
                            && super::hybrid_model::valid(u32::from_le_bytes([
                                frame[2], frame[3], frame[4], frame[5],
                            ]))
                            && self.matrix_config.rows == 5
                            && self.matrix_config.cols == 6
                            && self.matrix_config.row_offset == 5
                            && self.matrix_config.col_offset == 0 =>
                    {
                        hybrid = true;
                        super::hybrid::set_legacy(false);
                        set_peripheral_connected(self.id, true);
                        wake_seen |=
                            super::hybrid::left_begin(cookie, frame, panda_sync.extended_link);
                    }
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::LinkFrame { frame, history }) => {
                        if !hybrid {
                            return;
                        }
                        wake_seen = true;
                        // Older peers have only three edges. Their gap recovery
                        // falls back to the full snapshot for a wider gap.
                        let mut hist = [255; 8];
                        hist[..3].copy_from_slice(&history);
                        super::hybrid::left_frame(frame, Some(hist), false);
                    }
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::LinkFrame8 { frame, history }) => {
                        if !hybrid || !panda_sync.extended_link {
                            return;
                        }
                        wake_seen = true;
                        super::hybrid::left_frame(frame, Some(history), false);
                    }
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::LinkTimed53 { frame, history }) => {
                        if !hybrid
                            || !panda_sync.extended_link
                            || crate::panda_system::RIGHT_VERSION.load(Relaxed) < 0x0935
                        {
                            return;
                        }
                        wake_seen = true;
                        super::hybrid::left_frame(frame, Some(history), true);
                    }
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::LinkReport(data)) => crate::panda_link::receive_report(data),
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::PandaHybridStart { cookie, frame })
                        if self.id == 0
                            && cookie != 0
                            && frame[5] & 0xc0 == 0
                            && self.matrix_config.rows == 5
                            && self.matrix_config.cols == 6
                            && self.matrix_config.row_offset == 5
                            && self.matrix_config.col_offset == 0 =>
                    {
                        hybrid = true;
                        wake_seen |= super::hybrid::left_begin(cookie, frame, false);
                    }
                    #[cfg(feature = "_ble")]
                    Ok(SplitMessage::PandaHybridFrame(frame)) => {
                        // Notifications are ordered. A missing Start (e.g. a
                        // listener overflow) means the session baseline is
                        // unknown. Restart the link to reacquire a complete
                        // snapshot instead of silently ignoring every key.
                        if !hybrid {
                            return;
                        }
                        wake_seen = true;
                        super::hybrid::left_frame(frame, None, false);
                    }
                    Ok(SplitMessage::PandaResyncHold { id }) if panda_sync.newest => {
                        if id < 30 {
                            let row = id / 6;
                            let col = id % 6;
                            #[cfg(all(feature = "_ble", feature = "host_lock"))]
                            if pressed.read(row, col) {
                                continue;
                            }
                            let mut event = KeyboardEvent::key(
                                row + self.matrix_config.row_offset,
                                col + self.matrix_config.col_offset,
                                true,
                            );
                            event.set_resync(true);
                            publish_event_async(event).await;
                            #[cfg(all(feature = "_ble", feature = "host_lock"))]
                            pressed.update(&KeyboardEvent::key(row, col, true));
                        }
                    }
                    Ok(SplitMessage::PandaWakeTap { id }) => {
                        // Never combine a replay with a held modifier, layer or menu.
                        use crate::panda_ui as ui;
                        let first = !wake_seen;
                        wake_seen = true;
                        if first
                            && allow_wake
                            && super::panda_sync::allow_wake_tap(
                                id,
                                crate::panda_stats::snapshot(Instant::now().as_millis() as u32)
                                    .held_paws,
                                ui::MODS.load(Relaxed),
                                ui::LAYER.load(Relaxed),
                                ui::PAGE.load(Relaxed),
                            )
                        {
                            if id / 6 < self.matrix_config.rows && id % 6 < self.matrix_config.cols
                            {
                                let mut event = KeyboardEvent::key(
                                    id / 6 + self.matrix_config.row_offset,
                                    id % 6 + self.matrix_config.col_offset,
                                    true,
                                );
                                // One marker in the normal FIFO. The keyboard rechecks
                                // modifiers after processing every earlier local event.
                                #[cfg(feature = "_ble")]
                                if !super::hybrid::reserve_wake() {
                                    continue;
                                }
                                event.set_wake_tap(true);
                                publish_event_async(event).await;
                            }
                        }
                    }
                    Ok(SplitMessage::PandaPaletteAck {
                        generation,
                        checksum,
                    }) => {
                        panda_sync.tx.acknowledge(generation, checksum);
                    }
                    Ok(split_message) => {
                        if matches!(split_message, SplitMessage::Key(_)) {
                            wake_seen = true;
                        }
                        self.process_peripheral_message(
                            split_message,
                            #[cfg(all(feature = "_ble", feature = "host_lock"))]
                            pressed,
                        )
                        .await
                    }
                    Err(SplitDriverError::Disconnected) => return,
                    Err(e) => error!("Peripheral message read error: {:?}", e),
                },
                #[cfg(feature = "dfu_split")]
                Either::Second(result) => match result {
                    Either::First(msg) => {
                        if self.send(&msg).await.is_err() {
                            return;
                        }
                    }
                    Either::Second(_) => {}
                },
                #[cfg(not(feature = "dfu_split"))]
                Either::Second(msg) => {
                    if self.send(&msg).await.is_err() {
                        return;
                    }
                }
            }
        }
    }

    /// Process a single message from the peripheral.
    async fn process_peripheral_message(
        &self,
        split_message: SplitMessage,
        #[cfg(all(feature = "_ble", feature = "host_lock"))]
        pressed: &mut crate::matrix::MatrixState,
    ) {
        trace!("Got message from peripheral: {:?}", split_message);
        match split_message {
            SplitMessage::Key(e) => match e.pos {
                KeyboardEventPos::Key(key_pos) => {
                    // Verify the row/col
                    if key_pos.row >= self.matrix_config.rows
                        || key_pos.col >= self.matrix_config.cols
                    {
                        error!(
                            "Invalid peripheral row/col: {} {}",
                            key_pos.row, key_pos.col
                        );
                        return;
                    }
                    #[cfg(all(feature = "_ble", feature = "host_lock"))]
                    if pressed.read(key_pos.row, key_pos.col) == e.pressed {
                        return;
                    }
                    publish_event_async(KeyboardEvent::key(
                        key_pos.row + self.matrix_config.row_offset,
                        key_pos.col + self.matrix_config.col_offset,
                        e.pressed,
                    ))
                    .await;
                    #[cfg(all(feature = "_ble", feature = "host_lock"))]
                    pressed.update(&e);
                }
                KeyboardEventPos::RotaryEncoder(position) => {
                    use crate::input_device::rotary_encoder::Direction;
                    publish_event_async(e).await;
                    if position.direction != Direction::None {
                        HELD_ENCODERS.lock(|state| {
                            let mut all = state.get();
                            if let Some(held) = all.get_mut(self.id) {
                                held.update(
                                    position.id,
                                    position.direction == Direction::Clockwise,
                                    e.pressed,
                                );
                                state.set(all);
                            }
                        });
                    }
                }
            },
            // Non-key events are drop-on-full to keep the split read loop responsive.
            SplitMessage::Pointing(e) => publish_event(e),
            #[cfg(feature = "_ble")]
            SplitMessage::BatteryStatus(state) => set_peripheral_battery(self.id, state.0),
            #[cfg(feature = "dfu_split")]
            SplitMessage::FirmwareHashResponse(hash) => {
                info!("dfu_split: stale hash response ({:#x}) in event loop", hash);
            }
            #[cfg(feature = "dfu_split")]
            SplitMessage::FirmwareChunkAck { offset, crc: _ } => {
                info!(
                    "dfu_split: stale chunk ack (offset {}) in event loop, ignoring",
                    offset
                );
            }
            #[cfg(feature = "dfu_split")]
            SplitMessage::FirmwareUpdateConfirm => {
                info!("dfu_split: stale update confirm in event loop, ignoring");
            }
            _ => warn!("{:?} should not come from peripheral", split_message),
        }
    }

    /// Handle a proactive `FirmwareHashResponse` received in the main event
    /// loop (after the initial `check_firmware_update` may have timed out
    /// because the peripheral was not yet booted).
    #[cfg(feature = "dfu_split")]
    async fn handle_proactive_hash(&mut self, hash: u32) {
        let (firmware, expected_hash) = match crate::dfu::get_firmware_update_data(self.id) {
            Some(d) => d,
            None => {
                info!(
                    "dfu_split: no firmware data set for peripheral {}, skipping proactive hash",
                    self.id
                );
                return;
            }
        };
        info!(
            "dfu_split: proactive hash from peripheral ({:#x}), checking...",
            hash
        );
        if hash == expected_hash {
            info!("dfu_split: hash matches ({:#x}), no update needed", hash);
            return;
        }
        info!(
            "dfu_split: hash mismatch, starting update ({} bytes)",
            firmware.len()
        );
        self.send_firmware_update(firmware, expected_hash).await;
    }

    /// Process passthrough DFU chunks (fire-and-forget with per-chunk ack).
    ///
    /// Called from the event loop when [`passthrough_pending`] returns
    /// `true`.  Drains the entire `PASSTHROUGH_CMD` queue, forwarding
    /// each chunk over the split link and waiting for a
    /// `FirmwareChunkAck` before proceeding to the next.
    ///
    /// On `Finish`, triggers end-to-end CRC verification: the peripheral
    /// reads back its DFU partition, sends the CRC-32, the central
    /// compares, and sends `FirmwareCrcOk` / `FirmwareCrcFail`.
    #[cfg(feature = "dfu_split")]
    async fn handle_passthrough(&mut self) {
        use embassy_time::{Duration, Instant, Timer};

        while let Some(cmd) = crate::dfu::passthrough_take_command() {
            match cmd {
                crate::dfu::PassthroughCommand::Chunk(chunk) => {
                    debug!(
                        "dfu_split/passthrough: sending chunk @ offset {} ({} bytes)",
                        chunk.offset, chunk.len
                    );
                    self.passthrough_crc
                        .update(&chunk.data[..chunk.len as usize]);
                    let msg = SplitMessage::FirmwareChunk {
                        offset: chunk.offset,
                        len: chunk.len,
                        data: super::FirmwareChunkData(chunk.data),
                    };
                    if self.send(&msg).await.is_err() {
                        error!("dfu_split/passthrough: disconnected during chunk send");
                        crate::dfu::passthrough_done_if_empty();
                        return;
                    }

                    // Wait for the peripheral to acknowledge this chunk
                    let deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match select(self.transceiver.read(), Timer::at(deadline)).await {
                            Either::First(Ok(SplitMessage::FirmwareChunkAck {
                                offset, ..
                            })) if offset == chunk.offset => {
                                break;
                            }
                            Either::First(Ok(_)) => {}
                            Either::First(Err(e)) => {
                                error!("dfu_split/passthrough: read error: {:?}", e);
                                break;
                            }
                            Either::Second(_) => {
                                error!("dfu_split/passthrough: timeout waiting for chunk ack");
                                break;
                            }
                        }
                    }

                    crate::dfu::passthrough_done_if_empty();
                }
                crate::dfu::PassthroughCommand::Finish => {
                    info!(
                        "dfu_split/passthrough: DFU download complete, starting end-to-end verification"
                    );

                    if self
                        .send(&SplitMessage::FirmwareUpdateComplete)
                        .await
                        .is_err()
                    {
                        error!("dfu_split/passthrough: disconnected during finish");
                        crate::dfu::passthrough_done_if_empty();
                        return;
                    }

                    let deadline = Instant::now() + Duration::from_secs(5);
                    let crc = loop {
                        match select(self.transceiver.read(), Timer::at(deadline)).await {
                            Either::First(Ok(SplitMessage::FirmwareCrcReport(crc))) => {
                                break Some(crc);
                            }
                            Either::First(Ok(_)) => {}
                            Either::First(Err(e)) => {
                                error!("dfu_split/passthrough: read error: {:?}", e);
                                break None;
                            }
                            Either::Second(_) => {
                                error!("dfu_split/passthrough: timeout waiting for CRC");
                                break None;
                            }
                        }
                    };

                    let Some(peripheral_crc) = crc else {
                        error!("dfu_split/passthrough: CRC verification failed");
                        self.send(&SplitMessage::FirmwareCrcFail).await.ok();
                        crate::dfu::passthrough_done_if_empty();
                        return;
                    };

                    let central_crc = self.passthrough_crc.finalize();
                    self.passthrough_crc = crate::crc32::Crc32::new();

                    if central_crc != peripheral_crc {
                        error!(
                            "dfu_split/passthrough: CRC mismatch (central={:#010x}, peripheral={:#010x})",
                            central_crc, peripheral_crc
                        );
                        self.send(&SplitMessage::FirmwareCrcFail).await.ok();
                        crate::dfu::passthrough_done_if_empty();
                        return;
                    }

                    info!("dfu_split/passthrough: CRC OK, confirming update");
                    if self.send(&SplitMessage::FirmwareCrcOk).await.is_err() {
                        error!("dfu_split/passthrough: disconnected during CRC OK");
                        crate::dfu::passthrough_done_if_empty();
                        return;
                    }

                    let deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match select(self.transceiver.read(), Timer::at(deadline)).await {
                            Either::First(Ok(SplitMessage::FirmwareUpdateConfirm)) => {
                                info!(
                                    "dfu_split/passthrough: peripheral confirmed, update complete"
                                );
                                break;
                            }
                            Either::First(Ok(_)) => {}
                            Either::First(Err(e)) => {
                                error!("dfu_split: FirmwareUpdateConfirm error {:?}", e);
                                break;
                            }
                            Either::Second(_) => {
                                info!("dfu_split: FirmwareUpdateConfirm timeout on confirm");
                                break;
                            }
                        }
                    }

                    crate::dfu::passthrough_done_if_empty();
                }
            }
        }
    }

    /// Check if the peripheral's firmware is up to date and update if needed.
    ///
    /// Called once at connection start.  Depending on [`UpdatePolicy`]:
    ///
    /// * `MatchHash` — sends a `FirmwareHashQuery`, compares the
    ///   peripheral's response against the expected CRC-32, and only
    ///   flashes when they differ.
    /// * `Force` — skips the hash query entirely and always flashes.
    #[cfg(feature = "dfu_split")]
    async fn check_firmware_update(&mut self) {
        use embassy_time::{Duration, Instant, Timer};

        let (firmware, expected_hash) = match crate::dfu::get_firmware_update_data(self.id) {
            Some(d) => d,
            None => {
                info!("dfu_split: no firmware data for peripheral {}", self.id);
                return;
            }
        };

        match self.policy {
            UpdatePolicy::Force => {
                info!(
                    "dfu_split: force update enabled, sending {} bytes",
                    firmware.len()
                );
                self.send_firmware_update(firmware, expected_hash).await;
                return;
            }
            UpdatePolicy::MatchHash => {}
        }

        info!("dfu_split: checking peripheral firmware...");
        if self.send(&SplitMessage::FirmwareHashQuery).await.is_err() {
            error!("dfu_split: disconnected during hash query");
            return;
        }

        let deadline = Instant::now() + Duration::from_secs(2);
        let hash = loop {
            match select(self.transceiver.read(), Timer::at(deadline)).await {
                Either::First(Ok(SplitMessage::FirmwareHashResponse(h))) => break Some(h),
                Either::First(Ok(_)) => {}
                Either::First(Err(e)) => {
                    error!("read error: {:?}", e);
                    break None;
                }
                Either::Second(_) => break None,
            }
        };

        let peripheral_hash = match hash {
            Some(h) => h,
            None => {
                info!("dfu_split: no hash, starting update");
                self.send_firmware_update(firmware, expected_hash).await;
                return;
            }
        };

        if peripheral_hash == expected_hash {
            info!("dfu_split: hash matches, no update needed");
            return;
        }

        info!(
            "dfu_split: hash mismatch, starting update ({} bytes)",
            firmware.len()
        );
        self.send_firmware_update(firmware, expected_hash).await;
    }

    /// Send the full firmware binary to the peripheral in 256-byte chunks.
    ///
    /// Each chunk is checked with per-chunk CRC-32 verification.  If a
    /// chunk fails (CRC mismatch or timeout) it is retried up to 3 times.
    /// The entire transfer is retried up to 3 attempts on failure.
    ///
    /// On success, the peripheral confirms and resets into the new
    /// firmware.
    #[cfg(feature = "dfu_split")]
    async fn send_firmware_update(&mut self, firmware: &[u8], expected_hash: u32) {
        use embassy_time::{Duration, Instant, Timer};
        const MAX_RETRIES: u32 = 3;
        const MAX_ATTEMPTS: u32 = 3;

        for attempt in 1..=MAX_ATTEMPTS {
            info!("dfu_split: update attempt {}/{}", attempt, MAX_ATTEMPTS);
            publish_event(crate::event::DfuStatusEvent::new(
                rmk_types::dfu::DfuStatus::Started,
            ));

            let mut central_crc = crate::crc32::Crc32::new();
            let mut all_acked = true;

            for (offset, chunk) in firmware.chunks(256).enumerate() {
                let offset_bytes = (offset * 256) as u32;
                let mut data = [0u8; 256];
                data[..chunk.len()].copy_from_slice(chunk);
                let chunk_crc = crate::crc32::crc32(&data[..chunk.len()]);
                central_crc.update(&data[..chunk.len()]);

                let mut retries = 0;
                let mut acked = false;

                while !acked && retries < MAX_RETRIES {
                    if retries > 0 {
                        info!(
                            "dfu_split: retry {}/{} for chunk at offset {}",
                            retries + 1,
                            MAX_RETRIES,
                            offset_bytes
                        );
                    }

                    if self
                        .send(&SplitMessage::FirmwareChunk {
                            offset: offset_bytes,
                            len: chunk.len() as u16,
                            data: super::FirmwareChunkData(data),
                        })
                        .await
                        .is_err()
                    {
                        error!("dfu_split: disconnected during chunk send");
                        return;
                    }
                    publish_event(crate::event::DfuStatusEvent::new(
                        rmk_types::dfu::DfuStatus::Downloading,
                    ));

                    let deadline = Instant::now() + Duration::from_secs(2);
                    let got = loop {
                        match select(self.transceiver.read(), Timer::at(deadline)).await {
                            Either::First(Ok(SplitMessage::FirmwareChunkAck {
                                offset: ack_offset,
                                crc: ack_crc,
                            })) => {
                                if ack_offset == offset_bytes {
                                    if ack_crc == chunk_crc {
                                        break true;
                                    }
                                    warn!(
                                        "dfu_split: per-chunk CRC mismatch at offset {} (peripheral={:#010x}, central={:#010x})",
                                        offset_bytes, ack_crc, chunk_crc
                                    );
                                    break false;
                                }
                                info!(
                                    "dfu_split: got ack for offset {}, waiting for {}",
                                    ack_offset, offset_bytes
                                );
                            }
                            Either::First(Ok(other)) => {
                                warn!("dfu_split: unexpected message: {:?}", other)
                            }
                            Either::First(Err(e)) => {
                                error!("dfu_split: FirmwareChunkAck error {:?}", e);
                                break false;
                            }
                            Either::Second(_) => break false,
                        }
                    };
                    acked = got;
                    retries += 1;
                }

                if !acked {
                    error!(
                        "dfu_split: chunk at offset {} failed after {} retries",
                        offset_bytes, MAX_RETRIES
                    );
                    all_acked = false;
                    break;
                }
            }

            if !all_acked {
                continue;
            }

            let local_crc = central_crc.finalize();
            if local_crc != expected_hash {
                error!("dfu_split: central CRC mismatch — aborting");
                return;
            }

            if self
                .send(&SplitMessage::FirmwareUpdateComplete)
                .await
                .is_err()
            {
                return;
            }

            let deadline = Instant::now() + Duration::from_secs(5);
            let peripheral_crc = loop {
                match select(self.transceiver.read(), Timer::at(deadline)).await {
                    Either::First(Ok(SplitMessage::FirmwareCrcReport(crc))) => break Some(crc),
                    Either::First(Ok(_)) => {}
                    Either::First(Err(e)) => {
                        error!("dfu_split: FirmwareCrcReport error {:?}", e);
                        break None;
                    }
                    Either::Second(_) => break None,
                }
            };

            let Some(dfu_crc) = peripheral_crc else {
                continue;
            };

            if dfu_crc == expected_hash {
                info!("dfu_split: end-to-end CRC matches, confirming");
                self.send(&SplitMessage::FirmwareCrcOk).await.ok();
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    match select(self.transceiver.read(), Timer::at(deadline)).await {
                        Either::First(Ok(SplitMessage::FirmwareUpdateConfirm)) => {
                            info!("dfu_split: peripheral confirmed CRC, complete");
                            publish_event(crate::event::DfuStatusEvent::new(
                                rmk_types::dfu::DfuStatus::Finished,
                            ));
                            return;
                        }
                        Either::First(Ok(_)) => {}
                        Either::First(Err(e)) => {
                            error!("dfu_split: FirmwareCrcOk error {:?}", e);
                            return;
                        }
                        Either::Second(_) => {
                            error!("dfu_split: FirmwareCrcOk timeout");
                            return;
                        }
                    }
                }
            } else {
                warn!("dfu_split: end-to-end CRC mismatch, retrying");
                self.send(&SplitMessage::FirmwareCrcFail).await.ok();
                Timer::after(Duration::from_millis(100)).await;
            }
        }

        error!("dfu_split: all {} update attempts failed", MAX_ATTEMPTS);
    }
}

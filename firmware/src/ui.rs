// SPDX-License-Identifier: MIT
// Copyright (c) Exnuz and contributors
//! Physical OLED/RGB adapter for the approved PandaKB interface.
#[path = "display_update.rs"]
mod display_update;
#[path = "pixel_font.rs"]
mod pixel_font;
#[path = "render.rs"]
mod render;
#[path = "transition.rs"]
mod transition;
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
use embassy_nrf::{
    Peri, bind_interrupts,
    gpio::{Level, Output, OutputDrive},
    peripherals::*,
    spim, twim,
};
use embassy_time::{Duration, Instant, Timer};
use rmk::panda_link as link_config;
use rmk::panda_system as system;
use rmk::panda_ui as state;
use rmk::split::hybrid;
use rmk::types::{self, battery::BatteryStatus};
pub static PHASE: AtomicU8 = AtomicU8::new(1);
// Last applied brightness after per-half adjustment, sleep, mode and safety cap.
// A lit LED can still be dark in a black palette or during a layer fade.
use rmk::panda_link::APPLIED_RGB;
const IS_LEFT: bool = env!("CARGO_BIN_NAME").as_bytes()[0] == b'l';
fn battery_percent(left: bool) -> Option<u8> {
    match link_config::battery_level(left) {
        v @ 0..=100 => Some(v),
        _ => None,
    }
}
bind_interrupts!(struct UiIrqs{TWISPI0=>twim::InterruptHandler<TWISPI0>;SPIM3=>spim::InterruptHandler<SPI3>;});
impl display_update::PanelBus for twim::Twim<'static> {
    async fn transfer(&mut self, prefix: u8, bytes: &[u8]) -> bool {
        let mut b = [0u8; 32];
        b[0] = prefix;
        b[1..bytes.len() + 1].copy_from_slice(bytes);
        embassy_time::with_timeout(
            Duration::from_millis(15),
            self.write(0x3c, &b[..bytes.len() + 1]),
        )
        .await
        .is_ok_and(|r| r.is_ok())
    }
}
fn led_frame(mode: u8, bright: u8, layer: u8, tick: u64, status_tick: u64) -> [[u8; 3]; 36] {
    core::array::from_fn(|i| {
        if (mode == 8 || (mode == 9 && !rmk::panda_lighting::remote_ripple())) && !IS_LEFT {
            let raw = core::array::from_fn(|c| rmk::panda_colors::REMOTE[i * 3 + c].load(Relaxed));
            rmk::panda_lighting::overlays(raw, i, status_tick)
                .map(|v| (v as u32 * bright.min(100) as u32 * 48 / (255 * 100)) as u8)
        } else {
            let id = if mode >= 9 && !IS_LEFT { i + 36 } else { i };
            rmk::panda_lighting::color_with_overlay_tick(mode, bright, layer, tick, id, status_tick)
        }
    })
}
async fn write_leds(spi: &mut spim::Spim<'static>, frame: &[[u8; 3]; 36]) -> bool {
    let mut b = [0u8; 36 * 24 + 64];
    for (i, rgb) in frame.iter().enumerate() {
        let grb = [rgb[1], rgb[0], rgb[2]];
        for c in 0..3 {
            for bit in 0..8 {
                b[i * 24 + c * 8 + bit] = if grb[c] & (0x80 >> bit) != 0 {
                    0x70
                } else {
                    0x40
                };
            }
        }
    }
    spi.write(&b).await.is_ok()
}
fn power_settings(left: bool) -> (display_update::PowerSettings, bool) {
    let usb = if !left && link_config::shared() && hybrid::control_ready() {
        link_config::left_usb()
    } else {
        state::usb_powered()
    };
    (
        display_update::PowerSettings {
            mode: link_config::power(usb, system::POWER.load(Relaxed)),
            timeout: system::TIMEOUT.load(Relaxed),
            contrast: system::CONTRAST.load(Relaxed),
            display: system::DISPLAY.load(Relaxed),
            animation: system::ANIMATION.load(Relaxed),
        },
        usb,
    )
}
fn phase_tick(now: u32, left: bool) -> u32 {
    if left {
        now
    } else {
        now.wrapping_add(system::PHASE_OFFSET.load(Relaxed))
    }
}
fn system_model(
    page: u8,
    eco: bool,
    now: u32,
    avg: u16,
    split_connected: bool,
    wired: bool,
    key_route: u8,
    control_available: bool,
    graph_ready: bool,
    live_requested: bool,
    meter: &mut display_update::WireMeter,
) -> render::SystemModel {
    let v = rmk::panda_stats::snapshot(now);
    let opts = rmk::panda_prefs::extra();
    let duration = [3500u32, 1500, 6000, 0][opts[1] as usize];
    let award = if v.award_ms as u32 >= duration {
        0
    } else {
        v.award
    };
    let age = (v.award_ms as u32 * 3500 / duration.max(1)).min(3500) as u16;
    let left = IS_LEFT;
    let dashboard = if left && page == 0 {
        let requested = link_config::dashboard();
        if cfg!(feature = "no-pet") {
            requested.max(1)
        } else {
            requested
        }
    } else {
        0
    };
    let mut diagnostics = render::Diagnostics {
        screen: dashboard,
        ..Default::default()
    };
    if dashboard == 2 || page == 7 {
        diagnostics.usb = [link_config::usb(true), link_config::usb(false)];
        diagnostics.shared = link_config::shared();
        diagnostics.mv = [link_config::mv(true), link_config::mv(false)].map(|mv| mv / 10 * 10);
        if left && !split_connected && !wired {
            diagnostics.usb[1] = false;
            diagnostics.mv[1] = 0;
        }
        diagnostics.mode = link_config::mode();
        if dashboard == 2 {
            (diagnostics.quality, diagnostics.rtt_tenth_ms) = meter.read(
                now,
                wired && diagnostics.mode != 1,
                link_config::quality(),
                link_config::rtt_us(),
                link_config::policy() == 2,
            );
            diagnostics.errors = link_config::errors();
            diagnostics.fault = if diagnostics.mode == 1 {
                0
            } else {
                link_config::fault()
            };
            diagnostics.wire_presses = hybrid::wired_presses();
            diagnostics.ble_presses = link_config::radio_presses();
        }
    }
    let ready = !left && control_available && rmk::panda_stats::telemetry_ready();
    if !left && (page != 0 || !live_requested || ready && v.page != 0) {
        rmk::panda_history::discard_hits();
    }
    let live = if ready && live_requested && v.page == 0 {
        rmk::panda_history::live_image(Instant::now().as_millis())
    } else {
        None
    };
    let (stats_page, waiting) = if left {
        (v.page, false)
    } else {
        display_update::right_page(v.page, ready, live_requested, live.is_some(), graph_ready)
    };
    let (held, live_peak, recent) = live.unwrap_or_default();
    render::SystemModel {
        russian: left && system::RUSSIAN.load(Relaxed),
        light_notice: None,
        live_keys: held | recent,
        live_held: Some(held.count_ones() as u8),
        live_peak,
        live_flags: if left {
            0
        } else {
            rmk::panda_history::live_flags()
        },
        waiting,
        diagnostics,
        route_progress: 0,
        key_route,
        control_ready: !left && control_available,
        stats: render::Stats {
            link_ms: 0,
            event: 0,
            event_ms: u16::MAX,
            fingers: v.fingers,
            graph_period: opts[2],
            autoscale: opts[3] != 0,
            marker: opts[4] != 0,
            compare: opts[5] != 0,
            session_best: v.session_best,
            left_keys: v.left_keys,
            right_keys: v.right_keys,
            combo: v.combo,
            combo_best: v.combo_best,
            achievements: v.achievements as u16,
            gesture_rate: system::GESTURE_RATE.load(Relaxed),
            charging: false,
            charge_ms: u32::MAX,
            lost_ms: u32::MAX,
            record_ms: if award == 3 {
                v.award_ms as u32
            } else {
                u32::MAX
            },
            avg,
            physical: v.physical,
            session_physical: v.session_physical,
            total: v.total,
            session: v.session,
            active_secs: v.active_secs,
            lifetime_secs: v.lifetime_secs,
            best: v.best,
            paws: v.paws,
            action: v.action,
            action_ms: v.action_ms,
            idle_ms: v.idle_ms,
            award,
            award_ms: age,
            award_value: v.award_value,
            page: stats_page,
            gear: system::GEAR.load(Relaxed),
        },
        journal: if page == 29 {
            [
                rmk::panda_stats::WRITES.load(Relaxed),
                rmk::panda_stats::ERRORS.load(Relaxed),
            ]
        } else {
            [0; 2]
        },
        version: system::VERSION,
        right_version: system::RIGHT_VERSION.load(Relaxed),
        receiver_version: system::RECEIVER_VERSION.load(Relaxed),
        right_battery: if left && (split_connected || wired) && page == 7 {
            battery_percent(false)
        } else {
            None
        },
        power: system::POWER.load(Relaxed),
        timeout: system::TIMEOUT.load(Relaxed),
        menu_timeout: system::MENU_TIMEOUT.load(Relaxed),
        contrast: system::CONTRAST.load(Relaxed),
        display: system::DISPLAY.load(Relaxed),
        animation: system::ANIMATION.load(Relaxed),
        eco,
        test_count: system::TEST_COUNT.load(Relaxed),
        test_row: system::TEST_ROW.load(Relaxed),
        test_col: system::TEST_COL.load(Relaxed),
        test_encoder: system::TEST_ENCODER.load(Relaxed),
        split_connected,
        wired_active: wired,
        current: state::menu_current_mask(page),
        dirty: system::DIRTY.load(Relaxed),
        saved: system::SAVED.load(Relaxed),
        title: system::menu_title(page),
        lines: if matches!(page, 0 | 2) {
            [""; 13]
        } else {
            core::array::from_fn(|index| state::menu_line(page, index as u8))
        },
    }
}
pub async fn start(
    spawner: embassy_executor::Spawner,
    bus: Peri<'static, TWISPI0>,
    spi: Peri<'static, SPI3>,
    sda: Peri<'static, P0_17>,
    scl: Peri<'static, P0_20>,
    mosi: Peri<'static, P0_06>,
    power: Peri<'static, P0_13>,
) {
    let power = Output::new(power, Level::High, OutputDrive::Standard);
    Timer::after_millis(50).await;
    let mut cfg = twim::Config::default();
    cfg.frequency = twim::Frequency::K400;
    let i2c = twim::Twim::new(bus, UiIrqs, sda, scl, cfg, &mut []);
    let mut cfg = spim::Config::default();
    cfg.frequency = spim::Frequency::M4;
    let spi = spim::Spim::new_txonly_nosck(spi, UiIrqs, mosi, cfg);
    rmk::panda_stats::set_primary(IS_LEFT);
    spawner.spawn(ui_task(i2c, power).unwrap());
    spawner.spawn(rgb_task(spi).unwrap());
    Timer::after_millis(400).await;
}
#[embassy_executor::task]
async fn rgb_task(mut spi: spim::Spim<'static>) {
    let left = IS_LEFT;
    let mut previous = None;
    let mut previous_key = None;
    let mut blend = transition::LayerBlend::new();
    let mut fade = display_update::LinkFade::new();
    let mut next_frame = Instant::now();
    loop {
        let started = Instant::now();
        let now = started.as_millis() as u32;
        // Retire effects even when RGB is off. A later timer wrap must
        // never bring back a tap from an earlier session.
        rmk::panda_lighting::expire_ripples(Instant::now().as_millis() as u32);
        rmk::panda_lighting::set_battery(battery_percent(left));
        let connected = left || hybrid::control_ready();
        let testing = system::TEST.load(Relaxed) && connected;
        let page = if testing {
            10
        } else if left {
            state::PAGE.load(Relaxed)
        } else {
            0
        };
        let (settings, timer_usb) = power_settings(left);
        let activity = system::activity_at(started.as_millis());
        let requested = if testing {
            20
        } else {
            link_config::brightness(left, state::BRIGHT.load(Relaxed))
        };
        let mut plan =
            display_update::power_plan(settings, now, activity, timer_usb, page, requested);
        if !testing {
            plan.brightness = transition::rgb_brightness(
                plan.brightness,
                requested,
                settings.mode,
                plan.eco,
                system::RGB_TIMEOUT.load(Relaxed),
                now.wrapping_sub(activity),
                page != 0,
            );
        }
        let local_usb = state::usb_powered();
        plan.brightness = display_update::capped_brightness(
            plan.brightness,
            link_config::power(local_usb, system::POWER.load(Relaxed)),
            local_usb,
        );
        plan.brightness = (plan.brightness as u16 * fade.factor(now, connected) as u16 / 100) as u8;
        let mode = if testing { 3 } else { state::RGB.load(Relaxed) };
        if !left {
            link_config::set_visible(connected && plan.brightness != 0 && mode != 4);
        }
        let layer = state::LAYER.load(Relaxed);
        let rgb_anim = rmk::panda_prefs::extra()[0];
        let status_tick = phase_tick(now, left) as u64;
        let tick = if mode == 6 && rgb_anim == 2 {
            255 * 4 * (80 - rmk::panda_lighting::SPEED.load(Relaxed) as u64 * 75 / 255)
        } else if mode == 9 {
            now as u64
        } else if mode == 8 {
            phase_tick(now, left) as u64
        } else {
            display_update::animation_tick(phase_tick(now, left), rgb_anim, plan.eco)
        };
        if (mode == 4 || plan.brightness == 0)
            && previous.as_ref() == Some(&[[0; 3]; 36])
            && !testing
        {
            previous_key = None;
            APPLIED_RGB.store(0, Relaxed);
            let _ = embassy_time::with_deadline(
                started + Duration::from_millis(250),
                rmk::panda_lighting::RGB_WAKE.wait(),
            )
            .await;
            continue;
        }
        let revision = rmk::panda_colors::REVISION.load(Relaxed);
        let key = display_update::RgbKey::new(
            mode,
            plan.brightness,
            layer,
            state::LEDS.load(Relaxed),
            rmk::panda_lighting::HUE.load(Relaxed),
            rmk::panda_lighting::SAT.load(Relaxed),
            rmk::panda_lighting::SPEED.load(Relaxed),
            revision,
            tick,
            !left,
        );
        let animate = plan.brightness != 0 && rgb_anim != 2;
        let blend_step = if mode == 8 && animate {
            let ready = !left
                || system::RIGHT_VERSION.load(Relaxed) == 0
                || rmk::panda_colors::palette_ready(revision, layer, mode);
            blend.palette_step(
                now,
                left.then_some(layer),
                if left {
                    revision
                } else {
                    rmk::panda_colors::REMOTE_BLEND.load(Relaxed)
                },
                ready,
                previous.as_ref(),
                link_config::transition_ms(),
            )
        } else {
            blend.step(
                now,
                layer,
                mode == 1 && animate,
                previous.as_ref(),
                link_config::transition_ms(),
            )
        };
        let ripple = if mode == 9 && plan.brightness > 0 {
            if left || rmk::panda_lighting::remote_ripple() {
                (
                    rmk::panda_lighting::REACTIVE_REVISION.load(Relaxed),
                    rmk::panda_lighting::reactive_active(tick).then_some(now / 25),
                )
            } else {
                (rmk::panda_colors::REVISION.load(Relaxed), None)
            }
        } else {
            (0, None)
        };
        let key = (
            key,
            ripple,
            rmk::panda_lighting::visual_key(status_tick),
            testing,
            blend_step,
        );
        if previous_key != Some(key) {
            let mut frame = if plan.brightness == 0 || mode == 4 {
                [[0; 3]; 36]
            } else if testing {
                [[(plan.brightness as u16 * 48 / 100) as u8; 3]; 36]
            } else {
                led_frame(mode, plan.brightness, layer, tick, status_tick)
            };
            blend.apply(&mut frame, blend_step, plan.brightness);
            if blend_step < 100 {
                rmk::panda_lighting::mask_zone(&mut frame);
            }
            if previous.as_ref() == Some(&frame) || write_leds(&mut spi, &frame).await {
                APPLIED_RGB.store(if mode == 4 { 0 } else { plan.brightness }, Relaxed);
                previous = Some(frame);
                previous_key = Some(key);
            }
        }
        // Events refresh static frames immediately; bounded polling also covers
        // external state writers and sleep/battery deadlines.
        let interval = transition::rgb_interval_ms(
            mode,
            plan.brightness,
            rgb_anim,
            plan.eco,
            now.wrapping_sub(activity),
            testing
                || blend_step < 100
                || (!connected && plan.brightness > 0)
                || ripple.1.is_some(),
        );
        let interval = if matches!(mode, 0 | 1 | 3 | 5 | 10)
            && interval == 100
            && now.wrapping_sub(activity) > 5000
            && !rmk::panda_lighting::LOW_BATTERY.load(Relaxed)
        {
            250
        } else {
            interval
        };
        // Preserve the frame clock across input wakeups. A late task skips
        // missed frames instead of sending a burst to the LEDs.
        if (11..=16).contains(&mode) && rgb_anim != 2 && plan.brightness > 0 {
            let period = Duration::from_micros(if plan.eco { 50_000 } else { 33_333 });
            if next_frame <= started {
                next_frame = next_frame + period;
            }
            if next_frame <= started || next_frame > started + period {
                next_frame = started + period;
            }
            embassy_time::Timer::at(next_frame).await;
            rmk::panda_lighting::RGB_WAKE.reset();
            continue;
        }
        let _ = embassy_time::with_deadline(
            started + Duration::from_millis(interval),
            rmk::panda_lighting::RGB_WAKE.wait(),
        )
        .await;
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum UiKey {
    Boot(u8),
    Live(render::FrameKey),
}
#[embassy_executor::task]
async fn ui_task(mut i2c: twim::Twim<'static>, _power: Output<'static>) {
    let left = IS_LEFT;
    let mut panel = display_update::Panel::default();
    let mut previous = [0xFFu8; 512];
    let mut history = display_update::History::new();
    let mut notice = display_update::RouteNotice::default();
    let mut last_history = None;
    let mut speed_epoch = None;
    let mut event = 0;
    let mut event_at = 0u32;
    let mut last = None;
    let mut previous_page = 0;
    let mut page_at = 0u32;
    let mut was_asleep = false;
    let mut smooth = display_update::SmoothWpm::new();
    let mut previous_key = None;
    let mut light_notice = display_update::LightNotice::default();
    let mut layer_fill = display_update::LayerFill::default();
    let mut boot_start = Some(Instant::now().as_millis());
    let mut connected = false;
    let mut lost_at = None;
    let mut power_at = None;
    let mut wave = transition::Greeting::default();
    let mut retry = display_update::PanelRetry::default();
    let mut meter = display_update::WireMeter::default();
    loop {
        let started = Instant::now();
        let uptime = started.as_millis();
        let now = uptime as u32;
        let tick = phase_tick(now, left) as u64;
        if left {
            state::timeout();
        }
        // Use the same control-link snapshot throughout this frame.
        let control_available = left || hybrid::control_ready();
        let split_connected = rmk::DIAGNOSTIC_SPLIT.load(Relaxed) && control_available;
        let (settings, timer_usb) = power_settings(left);
        let mode = link_config::mode();
        let wired = mode != 1 && hybrid::wired_active();
        let key_route = display_update::route(split_connected, wired, mode, hybrid::last_route());
        let (route_event, route_progress) = notice.update(
            now,
            key_route == 1,
            key_route == 2,
            link_config::notification_ms(),
            settings.animation == 2,
        );
        let testing = system::TEST.load(Relaxed) && control_available;
        let page = if testing {
            10
        } else if left {
            state::PAGE.load(Relaxed)
        } else {
            0
        };
        let activity = system::activity_at(uptime);
        let plan = display_update::power_plan(
            settings,
            now,
            rmk::panda_stats::panel_activity(now, activity),
            timer_usb,
            page,
            state::BRIGHT.load(Relaxed),
        );
        if page != 0 || !plan.awake {
            boot_start = None;
        }
        let rows = boot_start.and_then(|start| display_update::boot_rows(uptime.saturating_sub(start)));
        let splash = rows.is_some();
        let (mode, link) = render::connection_badge(state::connection(), control_available);
        let epoch = rmk::panda_stats::reset_epoch();
        let wpm = display_update::speed_source(control_available, &state::WPM);
        let period = rmk::panda_prefs::extra()[2];
        let live_requested =
            !left && control_available && page == 0 && rmk::panda_history::live_requested();
        let (shown, live_history, avg, graph_ready) = if left {
            let (graph, mean) = history.update_left(epoch, uptime, wpm, period);
            let image = (uptime / 1000, period, epoch);
            if last_history != Some(image) {
                rmk::panda_history::publish(graph, mean, period);
                last_history = Some(image);
            }
            if speed_epoch.replace(epoch) != Some(epoch) {
                smooth.snap(wpm, uptime);
            }
            (smooth.update(wpm, uptime), graph, mean, true)
        } else if control_available
            && !live_requested
            && let Some((mut graph, mean)) = rmk::panda_history::read(uptime, period)
        {
            if speed_epoch.replace(epoch) != Some(epoch) {
                smooth.snap(wpm, uptime);
            }
            let shown = smooth.update(wpm, uptime);
            graph[29] = graph[29].max(wpm.min(255) as u8);
            (shown, graph, mean, true)
        } else {
            speed_epoch = None;
            (0, [0; 30], 0, false)
        };
        let battery = battery_percent(left);
        let model = render::Model {
            wpm: shown,
            layer: state::LAYER.load(Relaxed),
            mods: state::MODS.load(Relaxed),
            leds: state::LEDS.load(Relaxed),
            battery,
            usb: state::usb_powered(),
            mode,
            link,
            page,
            selection: state::SELECTION.load(Relaxed),
            brightness: match page {
                0 => APPLIED_RGB.load(Relaxed),
                2 | 22 => state::RGB.load(Relaxed),
                32 => rmk::panda_lighting::HUE.load(Relaxed),
                33 => rmk::panda_lighting::SAT.load(Relaxed),
                34 => rmk::panda_lighting::SPEED.load(Relaxed),
                _ => state::BRIGHT.load(Relaxed),
            },
            history: &live_history,
        };
        if !left && !plan.awake && !was_asleep {
            // A cached pre-sleep matrix must never consume the wake tap.
            rmk::panda_history::clear_matrix();
        }
        if left {
            system::LEFT_BATTERY.store(battery.unwrap_or(255), Relaxed);
            let current = (
                model.leds & 2,
                model.layer,
                APPLIED_RGB.load(Relaxed),
                system::VOLUME_EVENT.load(Relaxed),
            );
            if let Some((caps, layer, bright, vol)) = last {
                let next = if was_asleep && plan.awake {
                    6
                } else if current.3 != vol {
                    if current.3 & 1 != 0 { 4 } else { 5 }
                } else if current.0 != caps {
                    1
                } else if current.1 != layer {
                    2
                } else if current.2 != bright {
                    3
                } else {
                    0
                };
                if next != 0 {
                    event = next;
                    event_at = now;
                }
            }
            last = Some(current);
            let p = rmk::panda_stats::current_page();
            if previous_page != p {
                previous_page = p;
                page_at = now;
            }
            let limit = [0, 10000, 30000, 60000][rmk::panda_prefs::extra()[6] as usize];
            if p != 0 && limit != 0 && now.wrapping_sub(page_at) >= limit {
                rmk::panda_stats::auto_page(0);
            }
        }
        was_asleep = !plan.awake;
        let link_ms = wave.age(now, left && !splash && link == 2);
        if connected && link != 2 {
            lost_at = Some(now);
        }
        connected = link == 2;
        if connected {
            lost_at = None;
        }
        let charging = matches!(
            state::battery(),
            BatteryStatus::Available {
                charge_state: types::battery::ChargeState::Charging,
                ..
            }
        );
        if charging {
            power_at.get_or_insert(uptime);
        } else {
            power_at = None;
        }
        if event != 0 && now.wrapping_sub(event_at) >= 2000 {
            event = 0;
        }
        let panel_ready = retry.ready(now);
        // Request fresh telemetry before the first I²C transfer, not one
        // periodic LinkReport later. Failed displays back off with the bus.
        if !left {
            link_config::set_oled_visible(plan.awake && panel_ready);
        }
        let toast = if left {
            light_notice.update(now, [
                state::RGB.load(Relaxed), state::BRIGHT.load(Relaxed),
                rmk::panda_lighting::HUE.load(Relaxed), rmk::panda_lighting::SAT.load(Relaxed),
                rmk::panda_lighting::SPEED.load(Relaxed),
            ], plan.awake && panel_ready && page == 0 && !splash)
        } else { None };
        let mut live_interval = None;
        let fill = layer_fill.update(
            (left && page == 0 && !splash && plan.awake && panel_ready).then_some(model.layer),
            uptime,
        );
        let animating = panel_ready && (splash || fill < 7 ||
            (page == 0 && graph_ready && shown != wpm && !live_requested));
        let mut pulse_visible = false;
        if panel_ready && !plan.awake {
            let ok = panel.sleep(&mut i2c).await;
            retry.finish(now, ok);
        } else if panel_ready {
            let mut system = system_model(
                page,
                plan.eco,
                Instant::now().as_millis() as u32,
                avg,
                split_connected,
                wired,
                key_route,
                control_available,
                graph_ready,
                live_requested,
                &mut meter,
            );
            if live_requested
                && !splash
                && !system.waiting
                && system.stats.page == 8
                && system.stats.award == 0
            {
                live_interval = Some(u64::from(rmk::panda_history::live_frame_ms(plan.eco)));
                pulse_visible = display_update::pulse_visible(system.live_keys, system.live_held);
            }
            system.light_notice = toast;
            system.stats.link_ms = link_ms;
            if event != 0 {
                system.stats.event = event;
                system.stats.event_ms = now.wrapping_sub(event_at) as u16;
            }
            if page == 0 {
                system.route_progress = route_progress;
                if route_event != 0 && left {
                    system.stats.event = route_event;
                    system.stats.event_ms = u16::from(16 - route_progress) * 100;
                }
            }
            system.stats.charging = charging;
            system.stats.charge_ms = power_at.map_or(u32::MAX, |at| {
                uptime.saturating_sub(at).min(u64::from(u32::MAX)) as u32
            });
            system.stats.lost_ms = lost_at.map_or(u32::MAX, |at| now.wrapping_sub(at));
            if system.stats.lost_ms > 3000 {
                lost_at = None;
            }
            let key = if let Some(rows) = rows {
                UiKey::Boot(rows)
            } else {
                let mut frame = render::frame_key(left, &model, &system, tick);
                frame.layer_fill = fill;
                UiKey::Live(frame)
            };
            if previous_key != Some(key) || panel != display_update::Panel::On(plan.contrast) {
                let frame = match &key {
                    UiKey::Live(cached) => render::Frame::draw_keyed(&model, &system, tick, cached).hardware(),
                    UiKey::Boot(rows) => render::Frame::startup(*rows).hardware(),
                };
                let wrote_pixels =
                    !matches!(panel, display_update::Panel::On(_)) || frame != previous;
                let ok = panel
                    .present(&mut i2c, plan.contrast, &frame, &previous)
                    .await;
                retry.finish(now, ok);
                if ok {
                    if !IS_LEFT && live_interval.is_some() && wrote_pixels {
                        rmk::panda_history::presented();
                    }
                    previous = frame;
                    previous_key = Some(key);
                }
            }
        }
        if !left && panel == display_update::Panel::Unknown {
            link_config::set_oled_visible(false);
        }
        let idle = now.wrapping_sub(activity);
        let active = idle < 5000;
        // Coalesce bursts (matrix scans, encoder events and palette parts).
        // A latched signal during I²C output still gets the very next frame.
        let earliest = started
            + Duration::from_millis(live_interval.unwrap_or(if plan.eco { 25 } else { 16 }));
        let _ = embassy_time::with_deadline(
            started
                + Duration::from_millis(if !plan.awake {
                    250
                } else if animating {
                    if plan.eco { 33 } else { 20 }
                } else if let Some(frame_ms) = live_interval
                    && (active || pulse_visible)
                {
                    frame_ms
                } else if !active
                    && page == 0
                    && idle >= 60000
                    && event == 0
                    && link != 1
                {
                    200
                } else if link_config::policy() == 2 && page == 0 {
                    if active { 100 } else { 200 }
                } else if plan.eco && !active {
                    100
                } else if link_config::policy() == 1 && active && state::usb_powered() {
                    33
                } else {
                    50
                }),
            rmk::panda_lighting::OLED_WAKE.wait(),
        )
        .await;
        if Instant::now() < earliest {
            Timer::at(earliest).await;
        }
    }
}

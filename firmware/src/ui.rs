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
fn battery_percent(left: bool) -> Option<u8> {
    match link_config::battery_level(left) {
        v @ 0..=100 => Some(v),
        _ => None,
    }
}
bind_interrupts!(struct UiIrqs{TWISPI0=>twim::InterruptHandler<TWISPI0>;SPIM3=>spim::InterruptHandler<SPI3>;});
async fn command(i2c: &mut twim::Twim<'static>, bytes: &[u8]) -> bool {
    let mut b = [0u8; 32];
    b[1..bytes.len() + 1].copy_from_slice(bytes);
    embassy_time::with_timeout(
        Duration::from_millis(15),
        i2c.write(0x3c, &b[..bytes.len() + 1]),
    )
    .await
    .is_ok_and(|r| r.is_ok())
}
async fn display(
    i2c: &mut twim::Twim<'static>,
    frame: &[u8; 512],
    previous: &[u8; 512],
    initialized: &mut bool,
    contrast: u8,
) -> bool {
    let force = !*initialized;
    if !*initialized {
        if !command(
            i2c,
            &[
                0xAE, 0xD5, 0x80, 0xA8, 31, 0xD3, 0, 0x40, 0x8D, 0x14, 0x20, 0, 0xA1, 0xC8, 0xDA,
                2, 0x81, contrast, 0xD9, 0xF1, 0xDB, 0x40, 0xA4, 0xA6, 0xAF,
            ],
        )
        .await
        {
            return false;
        }
        *initialized = true;
    }
    for page in 0..4 {
        let base = page * 128;
        let plan = display_update::dirty_spans(
            &previous[base..base + 128],
            &frame[base..base + 128],
            force,
        );
        for span in plan.spans() {
            if !command(i2c, &span.page_command(page as u8)).await {
                *initialized = false;
                return false;
            }
            for bytes in frame[base + span.start as usize..base + span.end as usize]
                .chunks(display_update::DATA_CHUNK_BYTES)
            {
                let mut b = [0x40; display_update::DATA_CHUNK_BYTES + 1];
                b[1..1 + bytes.len()].copy_from_slice(bytes);
                if !embassy_time::with_timeout(
                    Duration::from_millis(15),
                    i2c.write(0x3c, &b[..bytes.len() + 1]),
                )
                .await
                .is_ok_and(|r| r.is_ok())
                {
                    *initialized = false;
                    return false;
                }
            }
        }
    }
    true
}
fn led_frame(mode: u8, bright: u8, layer: u8, tick: u64, status_tick: u64) -> [[u8; 3]; 36] {
    core::array::from_fn(|i| {
        if matches!(mode, 8 | 9) && env!("CARGO_BIN_NAME") == "right" {
            let raw = core::array::from_fn(|c| rmk::panda_colors::REMOTE[i * 3 + c].load(Relaxed));
            rmk::panda_lighting::overlays(raw, i, status_tick)
                .map(|v| (v as u32 * bright.min(100) as u32 * 48 / (255 * 100)) as u8)
        } else {
            let id = if mode >= 10 && env!("CARGO_BIN_NAME") == "right" {
                i + 36
            } else {
                i
            };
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
    let left = env!("CARGO_BIN_NAME") == "left";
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
    let wired = hybrid::wired_active();
    let mut diagnostics = render::Diagnostics {
        screen: dashboard,
        ..Default::default()
    };
    if dashboard != 0 || page == 7 {
        diagnostics.usb = [link_config::usb(true), link_config::usb(false)];
        diagnostics.shared = link_config::shared();
        diagnostics.mv = [link_config::mv(true), link_config::mv(false)].map(|mv| mv / 10 * 10);
        if left && !split_connected && !wired {
            diagnostics.usb[1] = false;
            diagnostics.mv[1] = 0;
        }
        diagnostics.mode = link_config::mode();
        if left && dashboard == 1 && (split_connected || wired) {
            diagnostics.right_rgb = link_config::right_rgb();
        }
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
    let live = if !left && page == 0 && v.page == 0 && hybrid::control_ready()
        && link_config::settings()[1] == 1
    {
        rmk::panda_history::live_matrix(now)
    } else {
        None
    };
    let (live_keys, live_peak) = live.unwrap_or_default();
    render::SystemModel {
        live_keys,
        live_peak,
        diagnostics,
        route_progress: 0,
        key_route: hybrid::last_route(),
        control_ready: !left && hybrid::control_ready(),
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
            page: if live.is_some() { 8 } else { v.page },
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
        right_battery: if left && (split_connected || wired) && (dashboard == 1 || page == 7) {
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
        lines: if page == 0 {
            [""; 16]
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
    rmk::panda_stats::set_primary(env!("CARGO_BIN_NAME") == "left");
    spawner.spawn(ui_task(i2c, power).unwrap());
    spawner.spawn(rgb_task(spi).unwrap());
    Timer::after_millis(400).await;
}
#[embassy_executor::task]
async fn rgb_task(mut spi: spim::Spim<'static>) {
    let left = env!("CARGO_BIN_NAME") == "left";
    let mut previous = None;
    let mut previous_key = None;
    let mut blend = transition::LayerBlend::new();
    let mut fade = display_update::LinkFade::new();
    let mut next_frame = Instant::now();
    loop {
        let started = Instant::now();
        let now = started.as_millis() as u32;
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
        let activity = system::LAST_ACTIVITY.load(Relaxed);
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
        } else if matches!(mode, 8 | 9) {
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
            if left {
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
    Boot(bool),
    Live(render::FrameKey),
}
#[embassy_executor::task]
async fn ui_task(mut i2c: twim::Twim<'static>, _power: Output<'static>) {
    let left = env!("CARGO_BIN_NAME") == "left";
    let mut initialized = false;
    let mut previous = [0xFFu8; 512];
    let mut history = display_update::History::new();
    let mut left_history = display_update::History::new();
    let mut notice = display_update::RouteNotice::default();
    let mut last_history = None;
    let mut had_control = false;
    let mut event = 0;
    let mut event_at = 0u32;
    let mut last = None;
    let mut previous_page = 0;
    let mut page_at = 0u32;
    let mut was_asleep = false;
    let mut smooth = display_update::SmoothWpm::new();
    let mut previous_key = None;
    let mut connected = false;
    let mut lost_at = None;
    let mut power_at = None;
    let mut wave = transition::Greeting::default();
    let mut panel_on = false;
    let mut panel_contrast = None;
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
        let (route_event, route_progress) = notice.update(
            now,
            split_connected,
            hybrid::wired_active(),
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
        let plan = display_update::power_plan(
            settings,
            now,
            rmk::panda_stats::panel_activity(now, system::LAST_ACTIVITY.load(Relaxed)),
            timer_usb,
            page,
            state::BRIGHT.load(Relaxed),
        );
        let splash = uptime < 2500 && page == 0;
        let (mode, link) = render::connection_badge(state::connection(), control_available);
        let wpm = if control_available {
            state::WPM.load(Relaxed)
        } else {
            0
        };
        let period = rmk::panda_prefs::extra()[2];
        if control_available {
            history.update_period(uptime, wpm, period);
        }
        // No invented zero samples or artificial smoothing ramp after a disconnect.
        if control_available && !had_control {
            smooth.snap(wpm, uptime);
        }
        had_control = control_available;
        let shown = if left {
            wpm
        } else {
            smooth.update(wpm, uptime)
        };
        let mut live_history = history.live(shown);
        let mut avg = history.average();
        if left {
            if last_history != Some((uptime / 1000, period)) {
                rmk::panda_history::publish(live_history, avg, period);
                last_history = Some((uptime / 1000, period));
            }
        } else if control_available
            && let Some((remote, mean)) = rmk::panda_history::read(now, period)
        {
            live_history = remote;
            live_history[29] = live_history[29].max(shown.min(255) as u8);
            avg = mean;
        }
        let shown = if left {
            let speed = rmk::panda_wpm::LEFT_WPM.load(Relaxed);
            left_history.update(uptime, speed);
            if page == 0 && link_config::dashboard() == 1 {
                live_history = left_history.live(speed);
                speed
            } else {
                shown
            }
        } else {
            shown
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
            brightness: if page == 0 {
                APPLIED_RGB.load(Relaxed)
            } else {
                state::BRIGHT.load(Relaxed)
            },
            history: &live_history,
        };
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
            was_asleep = !plan.awake;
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
            power_at.get_or_insert(now);
        } else {
            power_at = None;
        }
        if event != 0 && now.wrapping_sub(event_at) >= 2000 {
            event = 0;
        }
        let panel_ready = retry.ready(now);
        if panel_ready && !plan.awake {
            if panel_on {
                let ok = command(&mut i2c, &[0xAE]).await;
                retry.finish(now, ok);
                if ok {
                    panel_on = false;
                } else {
                    initialized = false;
                }
            }
        } else if panel_ready {
            let was_initialized = initialized;
            if initialized && !panel_on {
                if command(&mut i2c, &[0xAF]).await {
                    panel_on = true;
                } else {
                    initialized = false;
                }
            }
            if initialized && panel_contrast != Some(plan.contrast) {
                if command(&mut i2c, &[0x81, plan.contrast]).await {
                    panel_contrast = Some(plan.contrast);
                } else {
                    initialized = false;
                }
            }
            // Do not immediately launch another I²C transaction if wake or
            // contrast just failed. Back off and reinitialize next time.
            if was_initialized && !initialized {
                retry.finish(now, false);
            } else {
                let mut system = system_model(
                    page,
                    plan.eco,
                    Instant::now().as_millis() as u32,
                    avg,
                    split_connected,
                    &mut meter,
                );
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
                system.stats.charge_ms = power_at.map_or(u32::MAX, |at| now.wrapping_sub(at));
                system.stats.lost_ms = lost_at.map_or(u32::MAX, |at| now.wrapping_sub(at));
                if system.stats.lost_ms > 3000 {
                    lost_at = None;
                }
                let key = if splash {
                    UiKey::Boot(left)
                } else {
                    UiKey::Live(render::frame_key(left, &model, &system, tick))
                };
                if previous_key != Some(key) || !initialized {
                    let frame = if let UiKey::Live(ref cached) = key {
                        render::Frame::draw_keyed(&model, &system, tick, cached).hardware()
                    } else {
                        let mut f = render::Frame::new();
                        f.center("RC9.43", 36, 1);
                        f.center(if left { "LEFT" } else { "RIGHT" }, 52, 1);
                        f.hardware()
                    };
                    let ok = frame == previous && initialized
                        || display(&mut i2c, &frame, &previous, &mut initialized, plan.contrast)
                            .await;
                    retry.finish(now, ok);
                    if ok {
                        previous = frame;
                        previous_key = Some(key);
                        panel_on = true;
                        panel_contrast = Some(plan.contrast);
                    }
                }
            }
        }
        if !left {
            link_config::set_oled_visible(initialized && panel_on && plan.awake);
        }
        let active = now.wrapping_sub(system::LAST_ACTIVITY.load(Relaxed)) < 5000;
        // Coalesce bursts (matrix scans, encoder events and palette parts).
        // A latched signal during I²C output still gets the very next frame.
        let earliest = started + Duration::from_millis(if plan.eco { 25 } else { 16 });
        let _ = embassy_time::with_deadline(
            started
                + Duration::from_millis(if !plan.awake {
                    250
                } else if !active
                    && page == 0
                    && now.wrapping_sub(system::LAST_ACTIVITY.load(Relaxed)) >= 60000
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

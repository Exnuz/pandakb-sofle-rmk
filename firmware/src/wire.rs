// SPDX-License-Identifier: MIT
//! RC9.26 experimental one-wire matrix link. Requires verified P0.08 wiring,
//! a common ground and compatible logic levels. Cannot isolate power rails.
//! UARTE1 alternates directions only while disabled. P0.08 either samples
//! with a pull-up or drives low (S0D1). No busy waits or extra IRQ handlers.
#[path = "wire_codec.rs"]
mod codec;

use codec::{CONTROL, Cadence, EMPTY, LONG_QUERY, LONG_REPLY, QUERY, REPLY, TURN_US};
use core::sync::atomic::{Ordering, compiler_fence};
use embassy_nrf::{
    Peri,
    gpio::{Flex, OutputDrive, Pull},
    pac::{
        UARTE1 as UART,
        shared::regs::Psel,
        uarte::vals::{Baudrate, Enable},
    },
    peripherals::{P0_08, UARTE1},
};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use nrf_mpsl::{Hfclk, MultiprotocolServiceLayer};
use rmk::{panda_link as policy, split::hybrid};
use static_cell::StaticCell;

const PIN: Psel = Psel(8);
const NC: Psel = Psel(1 << 31);
const STOP_US: u64 = 1200;
const DISCOVERY_MS: u64 = 500;

// EasyDMA uses one static RAM allocation throughout the task. A STOP or
// FLUSHRX failure retires the allocation and the link until the next reset.
static DMA: StaticCell<[u8; LONG_REPLY]> = StaticCell::new();
struct Link {
    _uart: Peri<'static, UARTE1>,
    mpsl: &'static MultiprotocolServiceLayer<'static>,
    pin: Flex<'static>,
    mem: &'static mut [u8; LONG_REPLY],
}

async fn wait(us: u64, event: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_micros(us);
    loop {
        if event() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        Timer::after_micros(110).await;
    }
}

/// A delayed STOP is recoverable only after hardware confirms DMA has ended.
/// Keep the original static buffer alive and never blindly restart a busy DMA.
async fn stop_confirmed(event: impl Fn() -> bool) -> bool {
    wait(STOP_US, &event).await || wait(8_000, event).await
}

impl Link {
    // The UARTE requires crystal accuracy. Ask MPSL for a lease rather than
    // programming CLOCK directly while the radio also owns the oscillator.
    async fn clock(&self) -> Option<Hfclk> {
        let guard = self.mpsl.request_hfclk().await.ok()?;
        with_timeout(Duration::from_millis(3), Hfclk::wait())
            .await
            .ok()?
            .ok()?;
        Some(guard)
    }

    fn release(&mut self) {
        UART.enable().write(|w| w.set_enable(Enable::Disabled));
        UART.psel().txd().write_value(NC);
        UART.psel().rxd().write_value(NC);
        self.pin.set_as_input(Pull::Up);
    }
    fn open_drain(&mut self) {
        self.pin.set_high();
        self.pin
            .set_as_input_output(Pull::Up, OutputDrive::Standard0Disconnect1);
    }
    fn enable(&self) {
        UART.baudrate().write(|w| {
            w.set_baudrate(if codec::BAUD == 115_200 {
                Baudrate::Baud115200
            } else {
                Baudrate::Baud57600
            })
        });
        UART.config().write(|w| w.0 = 0);
        UART.psel().rts().write_value(NC);
        UART.psel().cts().write_value(NC);
        UART.shorts().write(|w| w.0 = 0);
        UART.intenclr().write(|w| w.0 = u32::MAX);
        UART.enable().write(|w| w.set_enable(Enable::Enabled));
    }
    // Ok(false) means the exchange failed. Err(()) indicates lost DMA
    // ownership and permanently disables this task without touching memory.
    async fn transmit(&mut self, data: &[u8], deadline: Option<Instant>) -> Result<bool, ()> {
        if self.pin.is_low() {
            return Ok(false);
        }
        self.mem[..data.len()].copy_from_slice(data);
        self.open_drain();
        UART.psel().txd().write_value(PIN);
        self.enable();
        let tx = UART.dma().tx();
        tx.ptr().write_value(self.mem.as_ptr() as u32);
        tx.maxcnt().write(|w| w.set_maxcnt(data.len() as _));
        UART.events_dma().tx().end().write_value(0);
        UART.events_txstopped().write_value(0);
        if deadline.is_some_and(|at| Instant::now() >= at) || self.pin.is_low() {
            self.release();
            return Ok(false);
        }
        compiler_fence(Ordering::SeqCst);
        UART.tasks_dma().tx().start().write_value(1);
        Timer::after_micros(codec::duration(data.len())).await;
        let done = wait(STOP_US, || UART.events_dma().tx().end().read() != 0).await;
        UART.tasks_dma().tx().stop().write_value(1);
        if !stop_confirmed(|| UART.events_txstopped().read() != 0).await {
            return Err(());
        }
        compiler_fence(Ordering::SeqCst);
        let sent = done && tx.amount().read().amount() as usize == data.len();
        self.release();
        Ok(sent)
    }

    async fn receive<const N: usize>(&mut self) -> Result<[u8; N], u8> {
        const {
            assert!(N <= LONG_REPLY);
        }
        UART.psel().rxd().write_value(PIN);
        self.enable();
        let rx = UART.dma().rx();
        rx.ptr().write_value(self.mem.as_mut_ptr() as u32);
        rx.maxcnt().write(|w| w.set_maxcnt(N as _));
        UART.events_dma().rx().end().write_value(0);
        UART.events_error().write_value(0);
        UART.errorsrc().write(|w| w.0 = 15);
        UART.events_rxto().write_value(0);
        compiler_fence(Ordering::SeqCst);
        UART.tasks_dma().rx().start().write_value(1);
        Timer::after_micros(codec::duration(N) + TURN_US / 2).await;
        let done = wait(codec::RX_MARGIN_US, || {
            UART.events_dma().rx().end().read() != 0 || UART.events_error().read() != 0
        })
        .await;
        UART.tasks_dma().rx().stop().write_value(1);
        if !stop_confirmed(|| UART.events_rxto().read() != 0).await {
            return Err(3);
        }
        compiler_fence(Ordering::SeqCst);
        let result =
            if done && UART.events_error().read() == 0 && rx.amount().read().amount() as usize == N
            {
                let mut out = [0; N];
                out.copy_from_slice(&self.mem[..N]);
                Some(out)
            } else {
                None
            };
        // STOPRX can leave bytes in the UART FIFO. Drain them into the same
        // buffer before changing the peripheral direction.
        rx.ptr().write_value(self.mem.as_mut_ptr() as u32);
        rx.maxcnt().write(|w| w.set_maxcnt(LONG_REPLY as _));
        UART.events_dma().rx().end().write_value(0);
        compiler_fence(Ordering::SeqCst);
        UART.tasks_flushrx().write_value(1);
        if !stop_confirmed(|| UART.events_dma().rx().end().read() != 0).await {
            return Err(3);
        }
        compiler_fence(Ordering::SeqCst);
        let empty = rx.amount().read().amount() == 0;
        self.release();
        if !empty {
            return Err(7);
        }
        result.ok_or(if done { 7 } else { 1 })
    }

    async fn poll(
        &mut self,
        id: u16,
        cookie: u16,
        ack: bool,
        long: bool,
        timed: bool,
        gap: bool,
    ) -> Result<(codec::Snapshot, [u8; CONTROL]), u8> {
        if self.pin.is_low() {
            return Err(4);
        }
        let _clock = self.clock().await.ok_or(5u8)?;
        let pulse = if long {
            codec::LONG_PULSE
        } else {
            codec::SHORT_PULSE
        };
        if self.pin.is_low() {
            return Err(4);
        }
        self.open_drain();
        self.pin.set_low();
        Timer::after_micros(pulse).await;
        self.pin.set_high();
        self.pin.set_as_input(Pull::Up);
        let rise = Instant::now();
        Timer::after_micros(TURN_US).await;
        let deadline = Some(rise + Duration::from_micros(2_000));
        let (snap, payload) = if long {
            let frame = codec::request_gap(codec::long_query(id, cookie, ack, hybrid::left_payload()), timed, gap);
            if !self.transmit(&frame, deadline).await.map_err(|_| 3u8)? {
                return Err(7);
            }
            let reply = self.receive::<LONG_REPLY>().await?;
            let snap = codec::read_gap(&reply, id, cookie, timed, gap).ok_or(2u8)?;
            (snap, reply[19..19 + CONTROL].try_into().unwrap())
        } else {
            if !self
                .transmit(&codec::request_gap(codec::query(id, cookie, ack), timed, gap), deadline)
                .await
                .map_err(|_| 3u8)?
            {
                return Err(7);
            }
            let reply = self.receive::<REPLY>().await?;
            (codec::read_gap(&reply, id, cookie, timed, gap).ok_or(2u8)?, EMPTY)
        };
        // A stall while awaiting DMA must not refresh an obsolete sample.
        let bytes = if long {
            LONG_QUERY + LONG_REPLY
        } else {
            QUERY + REPLY
        };
        if rise.elapsed().as_micros() > codec::duration(bytes) + 10_000 {
            return Err(6);
        }
        Ok((snap, payload))
    }

    async fn left(&mut self) -> Result<(), ()> {
        let mut cadence = Cadence::default();
        let mut id = 0u16;
        let mut state = codec::WireState::default();
        let mut previous_long = false;
        let mut last_control = Instant::now();
        loop {
            let mode = policy::mode();
            if mode == 1 || !hybrid::allow_wire() {
                cadence = Cadence::default();
                state = codec::WireState::default();
                policy::wire_event(5);
                Timer::after_millis(250).await;
                continue;
            }
            // Discovery is an unacknowledged compact poll. The merger validates
            // the returned peer against BLE if present and requires two frames.
            let cookie = if hybrid::wired_active() {
                hybrid::left_cookie()
            } else {
                0
            };
            id = id.wrapping_add(1);
            let start = Instant::now();
            let long = codec::control_slot(
                cookie,
                rmk::DIAGNOSTIC_SPLIT.load(Ordering::Relaxed),
                hybrid::pending_control(),
                previous_long,
                last_control.elapsed().as_millis(),
                policy::policy(),
            );
            if long {
                last_control = start;
            }
            previous_long = long;
            let version = rmk::panda_system::RIGHT_VERSION.load(Ordering::Relaxed);
            let timed = cookie != 0 && version >= 0x0935;
            let gap = timed && version >= 0x0939;
            let result = self.poll(id, cookie, cadence.ack(cookie), long, timed, gap).await;
            let elapsed = start.elapsed().as_micros().min(u32::MAX as u64) as u32;
            let mut accepted = 0;
            let mut pending = false;
            let fault = match result {
                Ok(((seq, keys, remote, history), payload))
                    if policy::mode() != 1 && (cookie == 0 || cookie == hybrid::left_cookie()) =>
                {
                    let outcome = hybrid::left_receive(seq, keys, remote, history, timed, gap);
                    pending = outcome == hybrid::WireOutcome::Qualifying;
                    policy::wire_reply(
                        outcome.accepted(),
                        outcome == hybrid::WireOutcome::Duplicate,
                        pending,
                    );
                    if outcome.accepted() {
                        accepted = remote;
                        if cookie != 0 && payload != EMPTY {
                            hybrid::left_control(payload);
                        }
                    }
                    if outcome == hybrid::WireOutcome::Rejected {
                        2
                    } else {
                        0
                    }
                }
                Ok(_) => {
                    policy::wire_reply(false, false, false);
                    6
                }
                Err(code) => code,
            };
            let idle = policy::idle();
            let delay = codec::delay_ms(
                cadence.finish(fault == 0, accepted, idle),
                idle,
                policy::policy(),
            );
            policy::wire_event(state.status(Instant::now().as_millis(), fault, accepted != 0));
            if !pending {
                policy::sample(
                    fault == 0,
                    elapsed,
                    if fault != 3 && cadence.degraded() {
                        8
                    } else {
                        fault
                    },
                );
            }
            if fault == 3 {
                return Err(());
            }
            if delay > 100 && fault != 0 && state.known() {
                // A failed retry burst can be shorter than the 100 ms lease.
                // Publish loss at expiry, not at the next multi-second probe.
                Timer::after_millis(100).await;
                if policy::mode() != 1 {
                    policy::wire_event(state.status(Instant::now().as_millis(), 1, false));
                }
                Timer::after_millis(delay - 100).await;
            } else {
                Timer::after_millis(delay).await;
            }
        }
    }

    async fn right(&mut self) -> Result<(), ()> {
        let mut last_sent = None;
        let mut last_seq = 0;
        let mut sent_at = Instant::now();
        hybrid::begin_right();
        loop {
            if !hybrid::allow_wire() || self.pin.is_low() {
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            }
            self.pin.wait_for_low().await;
            let wake = Instant::now();
            if !hybrid::allow_wire() {
                continue;
            }
            let Some(_clock) = self.clock().await else {
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            };
            if with_timeout(Duration::from_millis(4), self.pin.wait_for_high())
                .await
                .is_err()
            {
                drop(_clock);
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            }
            // The pulse selects the expected DMA width. A wrong guess due to
            // preemption cannot pass the size tag and CRC checks.
            let rise = Instant::now();
            let long = codec::is_long(wake.elapsed().as_micros());
            let cookie = hybrid::right_snapshot().2;
            let received = if long {
                self.receive::<LONG_QUERY>().await.map(|frame| {
                    codec::read_query(&frame, cookie)
                        .map(|(id, ack)| (id, ack, frame[1] & 4 != 0, frame[1] & 8 != 0, frame[6..6 + CONTROL].try_into().unwrap()))
                })
            } else {
                self.receive::<QUERY>().await.map(|frame| {
                    codec::read_query(&frame, cookie).map(|(id, ack)| (id, ack, frame[1] & 4 != 0, frame[1] & 8 != 0, EMPTY))
                })
            };
            let (id, ack, timed, gap, payload) = match received {
                Ok(Some(v)) => v,
                Err(3) => return Err(()),
                _ => {
                    drop(_clock);
                    Timer::after_millis(16).await;
                    continue;
                }
            };
            Timer::after_micros(TURN_US).await;
            let n = if long { LONG_QUERY } else { QUERY };
            let deadline = rise + Duration::from_micros(codec::duration(n) + codec::TX_WINDOW_US);
            let snap = hybrid::right_image(timed, gap);
            if !codec::can_answer(n, rise.elapsed().as_micros())
                || cookie != snap.2
                || !hybrid::allow_wire()
            {
                last_sent = None;
                continue;
            }
            if ack && codec::confirms(last_sent, id, cookie, sent_at.elapsed().as_micros()) {
                hybrid::right_ack(last_seq);
            }
            sent_at = Instant::now();
            let sent = if long {
                let response = codec::mark_gap(codec::long_reply(id, snap, hybrid::right_payload()), timed, gap);
                self.transmit(&response, Some(deadline)).await?
            } else {
                self.transmit(&codec::mark_gap(codec::reply(id, snap), timed, gap), Some(deadline))
                    .await?
            };
            last_sent = sent.then_some((id, cookie));
            last_seq = snap.0;
            if sent && payload != EMPTY && hybrid::allow_wire() {
                hybrid::right_control(payload);
            }
        }
    }
}

#[embassy_executor::task]
pub async fn run(
    uart: Peri<'static, UARTE1>,
    data: Peri<'static, P0_08>,
    mpsl: &'static MultiprotocolServiceLayer<'static>,
) {
    let mut link = Link {
        _uart: uart,
        mpsl,
        pin: Flex::new(data),
        mem: DMA.init([0; LONG_REPLY]),
    };
    link.release();
    let result = if env!("CARGO_BIN_NAME").as_bytes()[0] == b'l' {
        link.left().await
    } else {
        link.right().await
    };
    if result.is_err() {
        policy::wire_event(6);
    }
    link.release();
}

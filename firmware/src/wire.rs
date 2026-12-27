// SPDX-License-Identifier: MIT
//! RC9.14 experimental one-wire matrix link. Requires verified P0.08 wiring,
//! a common ground and compatible logic levels. Cannot isolate power rails.
//! UARTE1 alternates directions only while disabled. P0.08 either samples
//! with a pull-up or drives low (S0D1). No busy waits or extra IRQ handlers.
#[path = "wire_codec.rs"]
mod codec;

use codec::{Cadence, QUERY, REPLY};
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
use rmk::split::hybrid;
use static_cell::StaticCell;

const PIN: Psel = Psel(8);
const NC: Psel = Psel(1 << 31);
const STOP_US: u64 = 1200;
const TURN_US: u64 = 900;
const DISCOVERY_MS: u64 = 500;
const BAUD: u64 = 57_600;

// EasyDMA uses one static RAM allocation throughout the task. A STOP or
// FLUSHRX failure retires the allocation and the link until the next reset.
static DMA: StaticCell<[u8; REPLY]> = StaticCell::new();
struct Link {
    _uart: Peri<'static, UARTE1>,
    mpsl: &'static MultiprotocolServiceLayer<'static>,
    pin: Flex<'static>,
    mem: &'static mut [u8; REPLY],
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
        UART.baudrate()
            .write(|w| w.set_baudrate(Baudrate::Baud57600));
        UART.config().write(|w| w.0 = 0);
        UART.psel().rts().write_value(NC);
        UART.psel().cts().write_value(NC);
        UART.shorts().write(|w| w.0 = 0);
        UART.intenclr().write(|w| w.0 = u32::MAX);
        UART.enable().write(|w| w.set_enable(Enable::Enabled));
    }
    // Ok(false) means the exchange failed. Err(()) indicates lost DMA
    // ownership and permanently disables this task without touching memory.
    async fn transmit(&mut self, data: &[u8]) -> Result<bool, ()> {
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
        compiler_fence(Ordering::SeqCst);
        UART.tasks_dma().tx().start().write_value(1);
        Timer::after_micros(data.len() as u64 * 10_000_000 / BAUD).await;
        let done = wait(STOP_US, || UART.events_dma().tx().end().read() != 0).await;
        UART.tasks_dma().tx().stop().write_value(1);
        if !wait(STOP_US, || UART.events_txstopped().read() != 0).await {
            return Err(());
        }
        compiler_fence(Ordering::SeqCst);
        let sent = done && tx.amount().read().amount() as usize == data.len();
        self.release();
        Ok(sent)
    }

    async fn receive<const N: usize>(&mut self) -> Result<Option<[u8; N]>, ()> {
        const {
            assert!(N <= REPLY);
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
        Timer::after_micros(N as u64 * 10_000_000 / BAUD + TURN_US / 2).await;
        let done = wait(3000, || {
            UART.events_dma().rx().end().read() != 0 || UART.events_error().read() != 0
        })
        .await;
        UART.tasks_dma().rx().stop().write_value(1);
        if !wait(STOP_US, || UART.events_rxto().read() != 0).await {
            return Err(());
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
        rx.maxcnt().write(|w| w.set_maxcnt(REPLY as _));
        UART.events_dma().rx().end().write_value(0);
        compiler_fence(Ordering::SeqCst);
        UART.tasks_flushrx().write_value(1);
        if !wait(STOP_US, || UART.events_dma().rx().end().read() != 0).await {
            return Err(());
        }
        compiler_fence(Ordering::SeqCst);
        let empty = rx.amount().read().amount() == 0;
        self.release();
        Ok(if empty { result } else { None })
    }

    async fn poll(
        &mut self,
        id: u16,
        cookie: u16,
        ack: bool,
    ) -> Result<Option<codec::Snapshot>, ()> {
        if self.pin.is_low() {
            return Ok(None);
        }
        let Some(_clock) = self.clock().await else {
            return Ok(None);
        };
        // Wake RIGHT via low-power GPIO SENSE. Release before arming RX.
        self.open_drain();
        self.pin.set_low();
        Timer::after_micros(460).await;
        self.pin.set_high();
        self.pin.set_as_input(Pull::Up);
        Timer::after_micros(TURN_US).await;
        if !self.transmit(&codec::query(id, cookie, ack)).await? {
            return Ok(None);
        }
        Ok(self
            .receive::<REPLY>()
            .await?
            .and_then(|frame| codec::read_reply(&frame, id, cookie)))
    }

    async fn left(&mut self) -> Result<(), ()> {
        let mut cadence = Cadence::default();
        let mut id = 0u16;
        loop {
            let cookie = hybrid::left_cookie();
            if cookie == 0 {
                cadence = Cadence::default();
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            }
            id = id.wrapping_add(1);
            let started = Instant::now();
            let result = self
                .poll(id, cookie, cadence.ack(cookie))
                .await?
                .filter(|_| {
                    started.elapsed().as_micros() <= 20_000 && hybrid::left_cookie() == cookie
                });
            let accepted = result.is_some_and(|(seq, keys, cookie, history)| {
                hybrid::left_receive(seq, keys, cookie, history)
            });
            let delay = cadence.finish(result.is_some(), if accepted { cookie } else { 0 });
            Timer::after_millis(delay).await;
        }
    }

    async fn right(&mut self) -> Result<(), ()> {
        let mut last_sent = None;
        let mut sent_at = Instant::now();
        loop {
            if hybrid::right_snapshot().2 == 0 || self.pin.is_low() {
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            }
            self.pin.wait_for_low().await;
            let started = Instant::now();
            // Start the crystal during the wake pulse. The line can already
            // be released by the time wait_for_high is armed.
            let Some(_clock) = self.clock().await else {
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            };
            if with_timeout(Duration::from_millis(3), self.pin.wait_for_high())
                .await
                .is_err()
            {
                drop(_clock);
                Timer::after_millis(DISCOVERY_MS).await;
                continue;
            }
            if let Some(frame) = self.receive::<QUERY>().await? {
                let cookie = hybrid::right_snapshot().2;
                if let Some((id, ack)) = codec::read_query(&frame, cookie) {
                    Timer::after_micros(TURN_US).await;
                    let snapshot = hybrid::right_snapshot();
                    if started.elapsed().as_micros() > 10_000 || cookie != snapshot.2 {
                        last_sent = None;
                        continue;
                    }
                    if ack && codec::confirms(last_sent, id, cookie, sent_at.elapsed().as_micros())
                    {
                        hybrid::right_ack();
                    }
                    sent_at = Instant::now();
                    last_sent = self
                        .transmit(&codec::reply(id, snapshot))
                        .await?
                        .then_some((id, cookie));
                    continue;
                }
            }
            // Ignore noise, cut the cost of a miswired or floating input.
            drop(_clock);
            Timer::after_millis(16).await;
        }
    }
}

#[embassy_executor::task]
pub async fn run(
    uart: Peri<'static, UARTE1>,
    data: Peri<'static, P0_08>,
    left: bool,
    mpsl: &'static MultiprotocolServiceLayer<'static>,
) {
    let mut link = Link {
        _uart: uart,
        mpsl,
        pin: Flex::new(data),
        mem: DMA.init([0; REPLY]),
    };
    link.release();
    let _ = if left {
        link.left().await
    } else {
        link.right().await
    };
    link.release();
}

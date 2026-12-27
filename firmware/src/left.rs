#![no_std]
#![no_main]
mod wire;
#[embassy_executor::task]
async fn split_router() {
    rmk::split::hybrid::start_left().await;
}

fn start_link(
    spawner: embassy_executor::Spawner,
    uart: embassy_nrf::Peri<'static, embassy_nrf::peripherals::UARTE1>,
    data: embassy_nrf::Peri<'static, embassy_nrf::peripherals::P0_08>,
    mpsl: &'static nrf_mpsl::MultiprotocolServiceLayer<'static>,
) {
    spawner.spawn(split_router().unwrap());
    spawner.spawn(wire::run(uart, data, true, mpsl).unwrap());
}

#[path = "ui.rs"]
mod diagnostics;
use rmk::macros::rmk_central;
#[rmk_central]
mod keyboard {}

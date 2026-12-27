#![no_std]
#![no_main]
mod wire;
fn start_link(
    spawner: embassy_executor::Spawner,
    uart: embassy_nrf::Peri<'static, embassy_nrf::peripherals::UARTE1>,
    data: embassy_nrf::Peri<'static, embassy_nrf::peripherals::P0_08>,
    mpsl: &'static nrf_mpsl::MultiprotocolServiceLayer<'static>,
) {
    spawner.spawn(wire::run(uart, data, false, mpsl).unwrap());
}

#[path = "ui.rs"]
mod diagnostics;
use rmk::macros::rmk_peripheral;
#[rmk_peripheral(id = 0)]
mod keyboard {}

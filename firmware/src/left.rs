#![no_std]
#![no_main]
mod stack_watch;
mod wire;
#[embassy_executor::task]
async fn control_link() {
    rmk::split::hybrid::control_left().await;
}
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
    rmk::panda_link::set_role(true);
    spawner.spawn(control_link().unwrap());
    spawner.spawn(stack_watch::monitor().unwrap());
    spawner.spawn(wire::run(uart, data, true, mpsl).unwrap());
}

#[path = "ui.rs"]
mod diagnostics;
use rmk::macros::rmk_central;
#[rmk_central]
mod keyboard {}

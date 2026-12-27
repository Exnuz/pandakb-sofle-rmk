#![no_std]
#![no_main]
mod stack_watch;
mod wire;
#[embassy_executor::task]
async fn control_link() {
    rmk::split::hybrid::control_right().await;
}
fn start_link(
    spawner: embassy_executor::Spawner,
    uart: embassy_nrf::Peri<'static, embassy_nrf::peripherals::UARTE1>,
    data: embassy_nrf::Peri<'static, embassy_nrf::peripherals::P0_08>,
    mpsl: &'static nrf_mpsl::MultiprotocolServiceLayer<'static>,
) {
    rmk::panda_link::set_role(false);
    spawner.spawn(control_link().unwrap());
    spawner.spawn(stack_watch::monitor().unwrap());
    spawner.spawn(wire::run(uart, data, false, mpsl).unwrap());
}

#[path = "ui.rs"]
mod diagnostics;
use rmk::macros::rmk_peripheral;
#[rmk_peripheral(id = 0)]
mod keyboard {}

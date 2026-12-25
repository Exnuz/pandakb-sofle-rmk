//! Runs the real dongle router with host-side asynchronous I/O, without hardware.
#![allow(dead_code)]
extern crate self as embassy_time;
type RawMutex = embassy_sync::blocking_mutex::raw::NoopRawMutex;
// Only the bootloader command uses a timer. No timing is mocked in relay tests.
pub struct Timer;
impl Timer { pub async fn after_millis(_: u64) {} }
mod boot { pub fn jump_to_bootloader() -> ! { panic!("bootloader requested in host test") } }
mod test_support {
    pub fn test_block_on<F: core::future::Future>(future: F) -> F::Output {
        let mut future = core::pin::pin!(future);
        let mut context = core::task::Context::from_waker(std::task::Waker::noop());
        for _ in 0..10_000 {
            if let core::task::Poll::Ready(result) = future.as_mut().poll(&mut context) { return result; }
        }
        panic!("router future did not complete");
    }
}
#[path="../../rmk-ui-core/rmk/src/panda_reply.rs"] mod panda_reply;
#[path="../../rmk-ui-core/rmk/src/panda_maintenance.rs"] mod panda_maintenance;
#[path="../../rmk-ui-core/rmk/src/dongle/vial_router.rs"] mod vial_router;

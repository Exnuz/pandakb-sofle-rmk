//! Runs the real dongle router with host-side asynchronous I/O, without hardware.
#![allow(dead_code)]
extern crate self as embassy_time;
type RawMutex = embassy_sync::blocking_mutex::raw::NoopRawMutex;
thread_local! {static CLOCK:core::cell::Cell<u64>=const{core::cell::Cell::new(0)};}
pub struct Instant(u64);
impl Instant {
    pub fn now() -> Self {
        Self(CLOCK.with(|time| time.get()))
    }
    pub fn as_millis(&self) -> u64 {
        self.0
    }
}
// Virtual clock drives the actual watchdog without sleeping on the host.
pub struct Timer;
impl Timer {
    pub async fn after_millis(ms: u64) {
        let deadline = Instant::now().as_millis() + ms;
        core::future::poll_fn(|context| {
            if Instant::now().as_millis() >= deadline {
                core::task::Poll::Ready(())
            } else {
                context.waker().wake_by_ref();
                core::task::Poll::Pending
            }
        })
        .await
    }
}
mod panda_link { pub fn stack_units()->u16{100} }
mod panda_system {
    pub const VERSION: u16 = 0x0808;
    pub static RECEIVER_VERSION: core::sync::atomic::AtomicU16 =
        core::sync::atomic::AtomicU16::new(0);
}
mod boot {
    pub fn jump_to_bootloader() -> ! {
        panic!("bootloader requested in host test")
    }
}
mod test_support {
    pub fn test_block_on<F: core::future::Future>(future: F) -> F::Output {
        let mut future = core::pin::pin!(future);
        let mut context = core::task::Context::from_waker(std::task::Waker::noop());
        for _ in 0..10_000 {
            if let core::task::Poll::Ready(result) = future.as_mut().poll(&mut context) {
                return result;
            }
            super::CLOCK.with(|time| time.set(time.get() + 10));
        }
        panic!("router future did not complete");
    }
}
#[path = "../../rmk-ui-core/rmk/src/panda_maintenance.rs"]
mod panda_maintenance;
#[path = "../../rmk-ui-core/rmk/src/panda_reply.rs"]
mod panda_reply;
#[path = "../../rmk-ui-core/rmk/src/dongle/vial_router.rs"]
mod vial_router;

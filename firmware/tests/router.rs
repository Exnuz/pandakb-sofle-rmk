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
mod panda_link {
    pub fn stack_units() -> u16 {
        100
    }
}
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

extern crate self as usbd_hid;
mod descriptor {
    #[derive(Debug, Default, Clone)]
    pub struct MouseReport {
        pub buttons: u8,
        pub x: i8,
        pub y: i8,
        pub wheel: i8,
        pub pan: i8,
    }
    #[derive(Debug, Clone)]
    pub struct MediaKeyboardReport {
        pub usage_id: u16,
    }
    #[derive(Debug, Clone)]
    pub struct SystemControlReport {
        pub usage_id: u8,
    }
}
mod hid {
    use crate::descriptor::*;
    pub(crate) use crate::recovery;
    #[derive(Default, Debug, Clone)]
    pub struct KeyboardReport {
        pub modifier: u8,
        pub keycodes: [u8; 6],
        pub leds: u8,
    }
    #[derive(Debug, Clone)]
    pub enum Report {
        KeyboardReport(KeyboardReport),
        MouseReport(MouseReport),
        MediaKeyboardReport(MediaKeyboardReport),
        SystemControlReport(SystemControlReport),
    }
    pub trait HidWriterTrait {
        type ReportType;
        async fn write_report(&mut self, r: &Self::ReportType) -> Result<usize, ()>;
    }
}
mod state {
    use core::cell::Cell;
    use rmk_types::connection::UsbState;
    thread_local! {
        pub static ROUTE:Cell<u32>=const{Cell::new(1)};
        pub static STATUS:Cell<UsbState>=const{Cell::new(UsbState::Configured)};
    }
    pub fn route_generation() -> u32 {
        ROUTE.get()
    }
    pub fn current_usb_state() -> UsbState {
        STATUS.get()
    }
}
#[path = "../../rmk-ui-core/rmk/src/hid_recovery.rs"]
pub(crate) mod recovery;
#[path = "../../rmk-ui-core/rmk/src/usb/writer.rs"]
mod writer;
use descriptor::*;
use embassy_sync::{channel::Channel, signal::Signal};
use hid::{HidWriterTrait, KeyboardReport, Report};
use recovery::{Held, Relay};
use rmk_types::connection::UsbState;

fn key(modifier: u8, code: u8) -> Report {
    Report::KeyboardReport(KeyboardReport {
        modifier,
        keycodes: [code, 0, 0, 0, 0, 0],
        ..Default::default()
    })
}
fn motion(buttons: u8) -> Report {
    Report::MouseReport(MouseReport {
        buttons,
        x: 15,
        y: 2,
        wheel: -1,
        pan: 1,
    })
}

#[derive(Default)]
struct Endpoint {
    mode: core::cell::Cell<u8>,
    writes: core::cell::RefCell<Vec<Report>>,
}
impl HidWriterTrait for &Endpoint {
    type ReportType = Report;
    async fn write_report(&mut self, r: &Report) -> Result<usize, ()> {
        match self.mode.get() {
            1 => return Err(()),
            2 => core::future::pending::<()>().await,
            _ => {}
        }
        self.writes.borrow_mut().push(r.clone());
        Ok(8)
    }
}
#[test]
fn usb_suspend_keeps_actual_holds_and_release_without_scroll_or_power_replay() {
    let queue = Channel::<RawMutex, Report, 8>::new();
    let changed = Signal::new();
    let wake = Signal::new();
    let endpoint = Endpoint::default();
    let mut sink = &endpoint;
    let mut task = core::pin::pin!(writer::run(&mut sink, &queue, &changed, &wake));
    let mut poll = || {
        assert!(
            task.as_mut()
                .poll(&mut core::task::Context::from_waker(
                    std::task::Waker::noop()
                ))
                .is_pending()
        )
    };
    queue.try_send(key(2, 0)).unwrap();
    poll();
    state::STATUS.set(UsbState::Suspended);
    changed.signal(false);
    queue.try_send(key(0, 0)).unwrap();
    queue.try_send(motion(1)).unwrap();
    queue
        .try_send(Report::SystemControlReport(SystemControlReport {
            usage_id: 1,
        }))
        .unwrap();
    queue
        .try_send(Report::MediaKeyboardReport(MediaKeyboardReport {
            usage_id: 0x42,
        }))
        .unwrap();
    poll();
    assert!(wake.signaled());
    assert_eq!(endpoint.writes.borrow().len(), 1);
    state::STATUS.set(UsbState::Configured);
    changed.signal(true);
    poll();
    let reports = endpoint.writes.borrow();
    assert_eq!(reports.len(), 5);
    assert!(matches!(&reports[1],Report::KeyboardReport(r) if r.modifier==0));
    assert!(
        matches!(&reports[2],Report::MouseReport(r) if (r.buttons,r.x,r.y,r.wheel,r.pan)==(1,0,0,0,0))
    );
    assert!(matches!(&reports[3],Report::MediaKeyboardReport(r) if r.usage_id==0));
    assert!(matches!(&reports[4],Report::SystemControlReport(r) if r.usage_id==0));
}
#[test]
fn usb_retry_and_inflight_write_cannot_outlive_a_host_change() {
    for mode in [1, 2] {
        let queue = Channel::<RawMutex, Report, 8>::new();
        let changed = Signal::new();
        let wake = Signal::new();
        let endpoint = Endpoint::default();
        endpoint.mode.set(mode);
        let mut sink = &endpoint;
        let mut task = core::pin::pin!(writer::run(&mut sink, &queue, &changed, &wake));
        let mut poll = || {
            assert!(
                task.as_mut()
                    .poll(&mut core::task::Context::from_waker(
                        std::task::Waker::noop()
                    ))
                    .is_pending()
            )
        };
        queue.try_send(key(0, 0x28)).unwrap();
        poll();
        state::ROUTE.set(state::ROUTE.get() + 2);
        changed.signal(false);
        queue.try_send(key(0, 0)).unwrap();
        endpoint.mode.set(0);
        CLOCK.set(CLOCK.get() + 500);
        poll();
        let reports = endpoint.writes.borrow();
        assert_eq!(reports.len(), 1);
        assert!(matches!(&reports[0],Report::KeyboardReport(r) if r.keycodes==[0;6]));
    }
}
#[test]
fn live_receiver_under_usb_backpressure_repairs_lost_ctrl_up_without_replaying_motion() {
    for lost in [false, true] {
        let queue = Channel::<RawMutex, Report, 8>::new();
        let mut relay = Relay::default();
        let mut left = Held::default();
        left.record(&key(1, 0));
        relay.forward(&queue, 1, key(1, 0));
        let mut usb = Held::default();
        usb.record(&queue.try_receive().unwrap());
        left.record(&key(0, 0));
        if !lost {
            relay.forward(&queue, 1, key(0, 0));
        }
        let mut overflows = 0;
        for _ in 0..100 {
            left.record(&motion(1));
            overflows += relay.forward(&queue, 1, motion(1)) as usize;
        }
        assert!(overflows > 0);
        let packet = left.snapshot();
        assert_eq!(Held::decode(&packet[..12]), None);
        relay.repair(&queue, 1, Held::decode(&packet).unwrap());
        while let Ok(r) = queue.try_receive() {
            usb.record(&r);
        }
        assert_eq!(usb, left);
        for _ in 0..100 {
            assert!(!relay.repair(&queue, 1, left));
        }
        assert!(queue.is_empty());
        relay.repair(&queue, 2, left);
        assert!(queue.is_empty());
    }
}

#[test]
fn rapid_suspend_resume_drops_completed_tap_and_relative_movement() {
    let queue = Channel::<RawMutex, Report, 8>::new();
    let changed = Signal::new();
    let wake = Signal::new();
    let endpoint = Endpoint::default();
    let mut sink = &endpoint;
    let mut task = core::pin::pin!(writer::run(&mut sink, &queue, &changed, &wake));
    let mut poll = || {
        assert!(
            task.as_mut()
                .poll(&mut core::task::Context::from_waker(
                    std::task::Waker::noop()
                ))
                .is_pending()
        )
    };
    poll();
    state::STATUS.set(UsbState::Suspended);
    changed.signal(false);
    queue.try_send(key(2, 0x28)).unwrap();
    queue.try_send(motion(1)).unwrap();
    queue.try_send(key(2, 0)).unwrap();
    state::STATUS.set(UsbState::Configured);
    changed.signal(true);
    poll();
    let reports = endpoint.writes.borrow();
    assert_eq!(reports.len(), 4);
    assert!(matches!(&reports[0],Report::KeyboardReport(r) if r.modifier==2 && r.keycodes==[0;6]));
    assert!(
        matches!(&reports[1],Report::MouseReport(r) if (r.buttons,r.x,r.y,r.wheel,r.pan)==(1,0,0,0,0))
    );
}

#[test]
fn repair_only_releases_previous_owners_after_new_host_and_mouse_motion() {
    let queue = Channel::<RawMutex, Report, 8>::new();
    let mut relay = Relay::default();
    let mut old = Held::default();
    old.record(&key(1, 0x28));
    relay.forward(&queue, 1, key(1, 0x28));
    queue.clear();
    relay.forward(&queue, 3, motion(0));
    queue.try_receive().unwrap();
    relay.repair(&queue, 3, old);
    assert!(queue.is_empty());
    relay.forward(&queue, 3, key(3, 0x20));
    queue.try_receive().unwrap();
    relay.repair(&queue, 3, old);
    let r = queue.try_receive().unwrap();
    assert!(matches!(&r,Report::KeyboardReport(r) if r.modifier==1 && r.keycodes==[0;6]));
    assert!(queue.is_empty());
}

#[path = "../../rmk-ui-core/rmk/src/ble/direct_repair.rs"]
mod direct_repair;

#[test]
fn failed_nonzero_cannot_replace_failed_ble_release() {
    use test_support::test_block_on as run;
    for media in [false, true] {
        let endpoint = Endpoint::default();
        let mut writer = &endpoint;
        let mut pending = direct_repair::Pending::default();
        state::ROUTE.set(42);
        endpoint.mode.set(1);
        for id in [0, 1, 2] {
            let r = if media {
                Report::MediaKeyboardReport(MediaKeyboardReport { usage_id: id })
            } else {
                Report::SystemControlReport(SystemControlReport { usage_id: id as u8 })
            };
            run(pending.failed(&mut writer, r, 42));
            assert!(pending.pending());
        }
        endpoint.mode.set(0);
        run(pending.repair(&mut writer));
        assert!(!pending.pending());
        let writes = endpoint.writes.borrow();
        assert_eq!(writes.len(), 1);
        assert!(match &writes[0] {
            Report::MediaKeyboardReport(r) => media && r.usage_id == 0,
            Report::SystemControlReport(r) => !media && r.usage_id == 0,
            _ => false,
        });
    }
}

#[test]
fn direct_ble_retries_levels_only_within_the_original_host() {
    struct Fault(Vec<Report>);
    impl HidWriterTrait for Fault {
        type ReportType = Report;
        async fn write_report(&mut self, r: &Report) -> Result<usize, ()> {
            self.0.push(r.clone());
            Err(())
        }
    }
    let mut f = Fault(vec![]);
    state::ROUTE.set(8);
    for r in [key(0, 0), motion(1), Report::MediaKeyboardReport(MediaKeyboardReport { usage_id: 0 }),
              Report::SystemControlReport(SystemControlReport { usage_id: 0 })] {
        test_support::test_block_on(direct_repair::retry(&mut f, r, 8));
    }
    assert_eq!(f.0.len(), 8);
    assert!(matches!(&f.0[0], Report::KeyboardReport(r) if r.modifier == 0 && r.keycodes == [0; 6]));
    assert!(matches!(&f.0[2], Report::MouseReport(r) if (r.buttons,r.x,r.y,r.wheel,r.pan) == (1,0,0,0,0)));
    for r in [Report::MediaKeyboardReport(MediaKeyboardReport { usage_id: 1 }),
              Report::SystemControlReport(SystemControlReport { usage_id: 1 })] {
        test_support::test_block_on(direct_repair::retry(&mut f, r, 8));
    }
    for generation in [9, 10] {
        state::ROUTE.set(generation);
        test_support::test_block_on(direct_repair::retry(&mut f, key(1, 4), 8));
    }
    assert_eq!(f.0.len(), 8);
}

#[path = "../../rmk-ui-core/rmk/src/host_leds.rs"]
mod host_leds;

#[test]
fn locks_follow_live_host_not_transport_history() {
    use rmk_types::{ble::BleState, connection::{ConnectionStatus, ConnectionType::*}};
    let mut leds = host_leds::HostLeds::default();
    let mut s = ConnectionStatus::new();
    s.usb = UsbState::Configured;
    s.ble.state = BleState::Connected;
    assert_eq!(leds.update(s, Usb, 2), Some(2));
    assert_eq!(leds.update(s, Ble, 5), None);
    let usb = s;
    s.preferred = Ble;
    assert_eq!(leds.transition(usb, s), 5);
    assert_eq!(leds.update(s, Usb, 1), None);
    let mut resume = usb;
    resume.usb = UsbState::Suspended;
    assert_eq!(leds.transition(s, resume), 1);
    assert_eq!(leds.transition(resume, usb), 1);
    let mut next = s;
    next.ble.profile = 2;
    assert_eq!(leds.transition(usb, next), 0);
    assert_eq!(leds.update(next, Ble, 3), Some(3));
    let mut offline = next;
    offline.ble.state = BleState::Inactive;
    offline.usb = UsbState::Disabled;
    assert_eq!(leds.transition(next, offline), 0);
    assert_eq!(leds.update(offline, Ble, 7), None);
    assert_eq!(leds.transition(offline, next), 0);
    assert_eq!(leds.transition(next, usb), 0);
}

#[test]
fn direct_ble_releases_survive_long_fault_but_never_supersession_or_new_session() {
    use test_support::test_block_on as run;
    let endpoint = Endpoint::default();
    let mut writer = &endpoint;
    let mut pending = direct_repair::Pending::default();
    state::ROUTE.set(20);
    endpoint.mode.set(1);
    for r in [key(0, 0), motion(0), Report::MediaKeyboardReport(MediaKeyboardReport { usage_id: 0 }),
              Report::SystemControlReport(SystemControlReport { usage_id: 0 })] {
        let slot = pending.supersede(&r, 20);
        pending.retain(slot, run(direct_repair::retry(&mut writer, r, 20)));
    }
    for _ in 0..40 {
        run(pending.repair(&mut writer));
        assert!(pending.pending());
    }
    endpoint.mode.set(0);
    pending.supersede(&key(1, 4), 20);
    for _ in 0..5 { run(pending.repair(&mut writer)); }
    assert!(!pending.pending());
    let writes = endpoint.writes.borrow();
    assert_eq!(writes.len(), 3);
    assert!(matches!(&writes[0], Report::MouseReport(r) if (r.x,r.y,r.wheel,r.pan,r.buttons)==(0,0,0,0,0)));
    drop(writes);
    for g in [20, 21] {
        let slot = pending.supersede(&key(0,0), g);
        pending.retain(slot, Some(key(0,0)));
        state::ROUTE.set(g + 1);
        run(pending.repair(&mut writer));
        assert!(!pending.pending());
    }
    assert_eq!(endpoint.writes.borrow().len(), 3);
    // A held modifier must survive the other key's release. No forced all-up.
    endpoint.mode.set(1);
    let release = key(2, 0);
    let slot = pending.supersede(&release, 22);
    pending.retain(slot, run(direct_repair::retry(&mut writer, release, 22)));
    for _ in 0..10 { run(pending.repair(&mut writer)); }
    endpoint.mode.set(0);
    run(pending.repair(&mut writer));
    assert!(!pending.pending());
    assert!(matches!(&endpoint.writes.borrow()[3], Report::KeyboardReport(r) if r.modifier == 2 && r.keycodes == [0; 6]));
}

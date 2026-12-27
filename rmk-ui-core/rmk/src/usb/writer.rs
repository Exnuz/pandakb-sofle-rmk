//! A state transition cancels both a blocked endpoint and a pending retry.
//! Suspend keeps the owner, route changes retire it even on a quick reconnect.
use crate::hid::{HidWriterTrait, Report, recovery::Held};
use crate::state::{current_usb_state, route_generation};
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::RawMutex, channel::Channel, signal::Signal};
use rmk_types::connection::UsbState;

pub(super) async fn run<M: RawMutex, const N: usize>(
    writer: &mut impl HidWriterTrait<ReportType = Report>,
    queue: &Channel<M, Report, N>,
    changed: &Signal<M, bool>,
    wakeup: &Signal<M, ()>,
) -> ! {
    let mut generation = route_generation();
    let mut held = Held::default();
    let mut restore = false;
    loop {
        if generation != route_generation() {
            generation = route_generation();
            held = Held::default();
            restore = false;
        }
        let status = current_usb_state();
        if status != UsbState::Configured {
            restore = status == UsbState::Suspended;
            if let Either::Second(report) = select(changed.wait(), queue.receive()).await
                && restore
            {
                held.record(&report);
                wakeup.signal(());
            }
            continue;
        }
        if restore {
            // Collapse reports queued before resume (including a complete tap).
            while let Ok(r) = queue.try_receive() {
                held.record(&r);
            }
            restore = false;
            for r in held.recovery() {
                if !send(writer, &r, changed).await {
                    restore = true;
                    break;
                }
            }
        } else {
            match select(changed.wait(), queue.receive()).await {
                Either::First(resume) => restore = resume,
                Either::Second(report) => {
                    held.record(&report);
                    restore = !send(writer, &report, changed).await;
                }
            }
        }
    }
}

async fn send<M: RawMutex>(
    writer: &mut impl HidWriterTrait<ReportType = Report>,
    report: &Report,
    changed: &Signal<M, bool>,
) -> bool {
    match select(changed.wait(), writer.write_report(report)).await {
        Either::First(_) => false,
        Either::Second(Ok(_)) => true,
        Either::Second(Err(_)) => {
            // Retry only the latest absolute state. Wait interruptibly so a
            // suspend, disconnect or new owner cannot resume the old write.
            select(changed.wait(), embassy_time::Timer::after_millis(20)).await;
            false
        }
    }
}

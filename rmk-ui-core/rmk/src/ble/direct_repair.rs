//! A failed direct BLE notification has no dongle snapshot to repair it.
//! One writer preserves order. Only retry absolute state in the original route.
use crate::hid::{HidWriterTrait, Report};
use embassy_time::Timer;

pub(crate) async fn retry(
    writer: &mut impl HidWriterTrait<ReportType = Report>,
    mut report: Report,
    generation: u32,
) {
    match &mut report {
        Report::KeyboardReport(_) => {}
        Report::MouseReport(m) => {
            m.x = 0;
            m.y = 0;
            m.wheel = 0;
            m.pan = 0;
        }
        Report::MediaKeyboardReport(r) if r.usage_id == 0 => {}
        Report::SystemControlReport(r) if r.usage_id == 0 => {}
        _ => return,
    }
    for delay in [4, 12] {
        Timer::after_millis(delay).await;
        if generation != crate::state::route_generation() || writer.write_report(&report).await.is_ok() {
            break;
        }
    }
}

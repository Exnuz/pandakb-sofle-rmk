//! A failed direct BLE notification has no dongle snapshot to repair it.
//! One writer preserves order. Only retry absolute state in the original route.
use crate::hid::{HidWriterTrait, Report};
use embassy_time::Timer;

pub(crate) async fn retry(
    writer: &mut impl HidWriterTrait<ReportType = Report>,
    mut report: Report,
    generation: u32,
) -> Option<Report> {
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
        _ => return None,
    }
    for delay in [4, 12] {
        Timer::after_millis(delay).await;
        if generation != crate::state::route_generation()
            || writer.write_report(&report).await.is_ok()
        {
            return None;
        }
    }
    Some(report)
}

// One coalescing slot per HID characteristic. A failed non-replayable
// press does not prove that the host received a pending release.
#[derive(Default)]
pub(crate) struct Pending {
    generation: u32,
    slots: [Option<Report>; 4],
    cursor: usize,
}
impl Pending {
    pub async fn failed(
        &mut self,
        writer: &mut impl HidWriterTrait<ReportType = Report>,
        report: Report,
        generation: u32,
    ) {
        if matches!(&report, Report::MediaKeyboardReport(r) if r.usage_id != 0)
            || matches!(&report, Report::SystemControlReport(r) if r.usage_id != 0)
        {
            return;
        }
        let slot = self.supersede(&report, generation);
        self.retain(slot, retry(writer, report, generation).await);
    }
    pub fn supersede(&mut self, r: &Report, generation: u32) -> usize {
        if self.generation != generation {
            self.slots.fill(None);
            self.generation = generation;
        }
        let i = match r {
            Report::KeyboardReport(_) => 0,
            Report::MouseReport(_) => 1,
            Report::MediaKeyboardReport(_) => 2,
            Report::SystemControlReport(_) => 3,
            #[allow(unreachable_patterns)]
            _ => return 4,
        };
        self.slots[i] = None;
        i
    }
    pub fn retain(&mut self, slot: usize, level: Option<Report>) {
        if let Some(s) = self.slots.get_mut(slot) {
            *s = level;
        }
    }
    pub fn pending(&self) -> bool {
        self.slots.iter().any(Option::is_some)
    }
    pub async fn repair(&mut self, writer: &mut impl HidWriterTrait<ReportType = Report>) {
        if self.generation != crate::state::route_generation() {
            self.slots.fill(None);
            return;
        }
        for _ in 0..4 {
            let i = self.cursor;
            self.cursor = (i + 1) % 4;
            if let Some(r) = &self.slots[i] {
                if writer.write_report(r).await.is_ok() {
                    self.slots[i] = None;
                }
                break;
            }
        }
    }
}

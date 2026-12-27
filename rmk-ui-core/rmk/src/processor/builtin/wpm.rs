//! WPM (Words Per Minute) processor for RMK
use core::sync::atomic::{AtomicU16, Ordering};

use crate::core_traits::Runnable;

use crate::event::{WpmUpdateEvent, publish_event};

/// Latest WPM, written alongside every `WpmUpdateEvent` publish so host
/// services can read the current value synchronously without subscribing.
static CURRENT_WPM: AtomicU16 = AtomicU16::new(0);

/// Current typing speed in words per minute. Returns `0` when no
/// `WpmProcessor` is running.
pub(crate) fn current_wpm() -> u16 {
    CURRENT_WPM.load(Ordering::Relaxed)
}

/// Processor to estimate typing speed in words per minute (WPM)
pub struct WpmProcessor {
    wpm: u16,
    epoch: u32,
}

impl Default for WpmProcessor {
    fn default() -> Self {
        Self::new()
    }
}

impl WpmProcessor {
    pub fn new() -> Self {
        Self {
            wpm: 0,
            epoch: 0,
        }
    }

    fn poll(&mut self) {
        let now = embassy_time::Instant::now().as_millis();
        crate::panda_stats::tick(now as u32);
        let epoch = crate::panda_stats::reset_epoch();
        let avg_wpm = crate::panda_wpm::sample_ui(now, epoch, crate::panda_prefs::typing().0, &crate::panda_ui::WPM);
        if avg_wpm != self.wpm || self.epoch != epoch {
            self.epoch = epoch;
            self.wpm = avg_wpm;
            CURRENT_WPM.store(self.wpm, Ordering::Relaxed);
            publish_event(WpmUpdateEvent(self.wpm));
        }
    }
}

// Registration already captures text keys. No second subscription to every
// switch transition is necessary, only a clock for the rolling window.
impl Runnable for WpmProcessor {
    async fn run(&mut self) -> ! {
        use crate::panda_wpm::PERIOD;
        use embassy_time::{Instant, Timer};
        loop {
            // Registration owns timestamps. Skip missed ticks after a stall.
            let next = (Instant::now().as_millis() / PERIOD + 1) * PERIOD;
            Timer::at(Instant::from_millis(next)).await;
            self.poll();
        }
    }
}

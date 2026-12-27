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
    estimator: crate::panda_wpm::Estimator,
    left_estimator: crate::panda_wpm::Estimator,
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
            estimator: crate::panda_wpm::Estimator::new(),
            left_estimator: crate::panda_wpm::Estimator::new(),
        }
    }

    fn poll(&mut self) {
        crate::panda_stats::tick(embassy_time::Instant::now().as_millis() as u32);
        let avg_wpm = self.estimator.sample(crate::panda_wpm::take());

        let left = self.left_estimator.sample(crate::panda_wpm::take_left());
        crate::panda_wpm::LEFT_WPM.store(left, Ordering::Relaxed);
        if avg_wpm != self.wpm {
            self.wpm = avg_wpm;
            CURRENT_WPM.store(self.wpm, Ordering::Relaxed);
            publish_event(WpmUpdateEvent::new(self.wpm));
        }
    }
}

// Registration already captures text keys. No second subscription to every
// switch transition is necessary, only a clock for the rolling window.
impl Runnable for WpmProcessor {
    async fn run(&mut self) -> ! {
        let mut clock = embassy_time::Ticker::every(embassy_time::Duration::from_millis(250));
        loop {
            clock.next().await;
            self.poll();
        }
    }
}

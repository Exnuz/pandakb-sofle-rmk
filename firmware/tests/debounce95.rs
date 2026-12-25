//! Run the production scan filter at simulated millisecond timestamps.
#![allow(dead_code)]
extern crate self as embassy_time;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
static CLOCK: AtomicU32 = AtomicU32::new(0);
const DEBOUNCE_THRESHOLD: u16 = 8;
pub struct Instant;
impl Instant {
    pub fn now() -> Self {
        Self
    }
    pub fn as_millis(&self) -> u64 {
        CLOCK.load(Relaxed) as u64
    }
}
mod matrix {
    pub struct KeyState {
        pub pressed: bool,
    }
}
enum DebounceState {
    Debounced,
    InProgress,
    Ignored,
}
trait DebouncerTrait<const R: usize, const C: usize> {
    fn detect_change_with_debounce(
        &mut self,
        r: usize,
        c: usize,
        active: bool,
        state: &matrix::KeyState,
    ) -> DebounceState;
}
mod panda_colors {
    pub static REVISION: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    pub fn invalidate() {
        REVISION.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
}
#[path = "../../rmk-ui-core/rmk/src/debounce/default_debouncer.rs"]
mod filter;
#[path = "../../rmk-ui-core/rmk/src/panda_system.rs"]
mod panda_system;
#[test]
fn filter_rejects_bounce_across_timer_wrap_on_both_edges() {
    use DebounceState::*;
    for (choice, ms) in [(0, 8), (1, 5), (2, 12), (3, 16)] {
        panda_system::DEBOUNCE.store(choice, Relaxed);
        for pressed in [false, true] {
            let state = matrix::KeyState { pressed };
            let mut d = filter::DefaultDebouncer::<5, 6>::new();
            let mut sample = |at, active| {
                CLOCK.store(at, Relaxed);
                d.detect_change_with_debounce(4, 5, active, &state)
            };
            assert!(matches!(sample(65520, !pressed), InProgress));
            assert!(matches!(sample(65522, pressed), Ignored));
            assert!(matches!(sample(65534, !pressed), InProgress));
            assert!(matches!(sample(65536, !pressed), InProgress));
            assert!(matches!(sample(65534 + ms - 1, !pressed), InProgress));
            assert!(matches!(sample(65534 + ms, !pressed), Debounced));
        }
    }
}

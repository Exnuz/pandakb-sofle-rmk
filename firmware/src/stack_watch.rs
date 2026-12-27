//! Approximate stack watermark. cortex-m-rt paints only the unused RAM gap
//! during Reset. Scan small chunks well below the live MSP, never write RAM.
#[embassy_executor::task]
pub async fn monitor() {
    unsafe extern "C" {
        static _stack_start: u32;
        static _stack_end: u32;
    }
    let top = core::ptr::addr_of!(_stack_start) as usize;
    let base = core::ptr::addr_of!(_stack_end) as usize;
    if base >= top || base % 4 != 0 || top % 4 != 0 {
        return;
    }
    let mut limit = top;
    // Only the first estimate is needed promptly. Space out later samples,
    // including on the receiver, where no OLED consumes them locally.
    embassy_time::Timer::after_secs(10).await;
    loop {
        let mut p = base;
        while p < limit {
            let sp = cortex_m::register::msp::read() as usize;
            if sp < base || sp > top {
                break;
            }
            if sp < limit {
                limit = sp;
            }
            if p.saturating_add(1024) >= sp {
                break;
            }
            let end = limit.min(p + 1024).min(sp - 1024);
            while p < end {
                // SAFETY: word-aligned, bounded by the two linker symbols,
                // no heap in this profile, no references to stack frames.
                if unsafe { core::ptr::read_volatile(p as *const u32) }
                    != cortex_m_rt::STACK_PAINT_VALUE
                {
                    limit = p;
                    break;
                }
                p += 4;
            }
            if p < limit {
                embassy_time::Timer::after_millis(2).await;
            }
        }
        rmk::panda_link::stack_used((top - limit) as u32);
        let seconds = if rmk::panda_link::policy() == 2 {
            180
        } else {
            60
        };
        embassy_time::Timer::after_secs(seconds).await;
    }
}

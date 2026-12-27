// SPDX-License-Identifier: MIT
//! Blend only layer colors, starting from the last successful SPI frame.
type Pixels = [[u8; 3]; 36];
pub struct LayerBlend {
    target: Option<u64>,
    start: Option<u32>,
    waiting: bool,
    duration: u16,
    from: Pixels,
    destination: Option<Pixels>,
    instant: u64,
}

impl LayerBlend {
    pub const fn new() -> Self {
        Self {
            target: None,
            start: None,
            waiting: false,
            duration: 0,
            from: [[0; 3]; 36],
            destination: None,
            instant: 0,
        }
    }

    pub fn step(
        &mut self,
        now: u32,
        layer: u8,
        enabled: bool,
        previous: Option<&Pixels>,
        duration_ms: u16,
    ) -> u8 {
        self.advance(now, u64::from(layer), enabled, previous, duration_ms, true)
    }

    /// RIGHT advances its revision only after the complete palette is published.
    /// The layer label can arrive before OR after those chunks. LEFT waits for
    /// its own revision/layer ACK, with a bound for a missing or slow peer.
    pub fn palette_step(
        &mut self,
        now: u32,
        local_layer: Option<u8>,
        revision: u32,
        ready: bool,
        previous: Option<&Pixels>,
        duration_ms: u16,
    ) -> u8 {
        let target = 1u64 << 40 | u64::from(revision) << 8 | u64::from(local_layer.unwrap_or(0));
        self.advance(now, target, true, previous, duration_ms, ready)
    }

    fn advance(
        &mut self,
        now: u32,
        target: u64,
        enabled: bool,
        previous: Option<&Pixels>,
        duration_ms: u16,
        ready: bool,
    ) -> u8 {
        if !enabled || duration_ms == 0 {
            self.target = None;
            self.start = None;
            self.waiting = false;
            return 100;
        }
        if self
            .target
            .replace(target)
            .is_some_and(|last| last != target)
            && let Some(previous) = previous
        {
            self.from = *previous;
            self.destination = None;
            self.instant = 0;
            self.start = Some(now);
            self.duration = duration_ms;
            self.waiting = !ready;
        }
        if self.waiting {
            if !ready && now.wrapping_sub(self.start.unwrap_or(now)) < 100 {
                return 0;
            }
            self.waiting = false;
            self.start = Some(now);
        }
        let duration = u32::from(self.duration);
        let elapsed = self.start.map_or(duration, |start| now.wrapping_sub(start));
        if elapsed >= duration {
            self.start = None;
            return 100;
        }
        (elapsed * 100 / duration) as u8
    }

    pub fn apply(&mut self, frame: &mut Pixels, progress: u8, brightness: u8) {
        if progress >= 100 {
            return;
        }
        let limit = (u16::from(brightness.min(100)) * 48 / 100) as u8;
        // Changed target pixels during one generation (blink or lock
        // gates) bypass the fade from this frame onward, on either half.
        let previous = self.destination.replace(*frame);
        for (index, (pixel, source)) in frame.iter_mut().zip(self.from.iter()).enumerate() {
            let bit = 1u64 << index;
            if previous.as_ref().is_some_and(|p| p[index] != *pixel) {
                self.instant |= bit;
            }
            if self.instant & bit != 0 {
                continue;
            }
            for (dest, &src) in pixel.iter_mut().zip(source) {
                *dest = ((u16::from(*dest) * progress as u16
                    + u16::from(src.min(limit)) * (100 - progress) as u16
                    + 50)
                    / 100) as u8;
            }
        }
    }
}

#[test]
fn palette_commit_ack_timeout_and_duration_are_stable() {
    let mut t = LayerBlend::new();
    let frame = Some(&[[42; 3]; 36]);
    assert_eq!(t.palette_step(0, Some(1), 0, true, frame, 100), 100);
    assert_eq!(t.palette_step(5, Some(2), 0, false, frame, 100), 0);
    assert_eq!(t.palette_step(25, Some(2), 0, false, frame, 100), 0);
    assert_eq!(t.palette_step(30, Some(2), 0, true, frame, 100), 0);
    assert_eq!(t.palette_step(120, Some(2), 0, true, frame, 300), 90);
    assert_eq!(t.palette_step(130, Some(2), 0, true, frame, 300), 100);
    assert_eq!(t.palette_step(140, Some(2), 1, false, frame, 100), 0);
    assert_eq!(t.palette_step(240, Some(2), 1, false, frame, 100), 0);
    assert_eq!(t.palette_step(290, Some(2), 1, false, frame, 100), 50);
    // On RIGHT a repeated complete revision cannot restart the transition.
    assert_eq!(t.palette_step(300, None, u32::MAX, true, frame, 100), 0);
    assert_eq!(t.palette_step(350, None, u32::MAX, true, frame, 100), 50);
    assert_eq!(t.palette_step(360, None, 0, true, frame, 100), 0);
    assert_eq!(t.palette_step(410, None, 0, true, frame, 0), 100);
}

#[test]
fn rapid_layer_changes_wrap_and_abort_when_lights_go_off() {
    let mut t = LayerBlend::new();
    let mut frame = [[40; 3]; 36];
    assert_eq!(t.step(0, 0, true, None, 100), 100);
    assert_eq!(t.step(u32::MAX - 49, 1, true, Some(&[[0; 3]; 36]), 100), 0);
    let half = t.step(0, 1, true, None, 100);
    t.apply(&mut frame, half, 100);
    assert_eq!(frame, [[20; 3]; 36]);
    assert_eq!(t.step(10, 2, true, Some(&frame), 100), 0);
    let mut next = [[10; 3]; 36];
    t.apply(&mut next, 50, 100);
    assert_eq!(next, [[15; 3]; 36]);
    assert_eq!(t.step(15, 2, false, Some(&next), 100), 100);
    assert_eq!(t.step(16, 3, true, Some(&next), 100), 100);
}

#[test]
fn eco_cap_applies_even_during_an_active_fade() {
    let mut t = LayerBlend::new();
    t.step(0, 0, true, None, 100);
    t.step(1, 1, true, Some(&[[48; 3]; 36]), 100);
    for progress in 0..100 {
        let mut frame = [[9; 3]; 36];
        t.apply(&mut frame, progress, 20);
        assert_eq!(frame, [[9; 3]; 36]);
    }
}

#[derive(Default)]
pub struct Greeting {
    connected: bool,
    start: Option<u32>,
}
impl Greeting {
    pub fn age(&mut self, now: u32, connected: bool) -> u16 {
        if connected && !self.connected {
            self.start = Some(now);
        }
        self.connected = connected;
        if let Some(start) = self.start {
            let age = now.wrapping_sub(start);
            if connected && age < 1800 {
                return age.max(1) as u16;
            }
            self.start = None;
        }
        0
    }
}
#[test]
fn greeting_only_on_connect() {
    let mut g = Greeting::default();
    assert_eq!(g.age(0, false), 0);
    assert_eq!(g.age(20, true), 1);
    assert_eq!(g.age(1820, true), 0);
    assert_eq!(g.age(2000, true), 0);
    assert_eq!(g.age(u32::MAX - 30, false), 0);
    assert_eq!(g.age(u32::MAX - 20, true), 1);
    assert_eq!(g.age(80, true), 101);
}

/// Explicit LED sleep choices override only the timeout, never a power ceiling.
pub fn rgb_brightness(
    auto: u8,
    requested: u8,
    power: u8,
    eco: bool,
    mode: u8,
    idle: u32,
    menu: bool,
) -> u8 {
    if mode == 0 {
        return auto;
    }
    let ceiling = if power == 1 {
        20
    } else if eco {
        50
    } else {
        100
    };
    if !menu && (mode == 1 && idle >= 20_000 || mode == 2 && idle >= 300_000) {
        0
    } else {
        requested.min(ceiling)
    }
}
#[test]
fn led_sleep_is_independent_and_preserves_power_limits() {
    assert_eq!(rgb_brightness(0, 100, 1, true, 3, u32::MAX, false), 20);
    assert_eq!(rgb_brightness(0, 100, 0, true, 2, 61_000, false), 50);
    assert_eq!(rgb_brightness(100, 100, 0, false, 2, 300_000, false), 0);
    assert_eq!(rgb_brightness(100, 100, 0, false, 1, 20_000, false), 0);
    assert_eq!(rgb_brightness(0, 98, 0, false, 1, 20_000, true), 98);
    assert_eq!(rgb_brightness(0, 98, 0, false, 0, 20_000, false), 0);
}

/// Static frames do not need a 40 Hz task. A 100 ms fallback bounds refresh
/// latency even for state writers without a wake signal; animations keep cadence.
pub fn rgb_interval_ms(
    mode: u8,
    brightness: u8,
    animation: u8,
    eco: bool,
    idle: u32,
    transient: bool,
) -> u64 {
    if (11..=16).contains(&mode) && brightness > 0 && animation != 2 {
        return if eco { 50 } else { 33 };
    }
    if transient || (brightness > 0 && animation != 2 && matches!(mode, 2 | 6 | 7)) || idle < 2000 {
        if eco { 50 } else { 25 }
    } else {
        100
    }
}
#[test]
fn static_rgb_sleeps_but_active_effects_and_transitions_remain_smooth() {
    for mode in 11..=16 {
        assert_eq!(rgb_interval_ms(mode, 50, 0, false, 30000, false), 33);
        assert_eq!(rgb_interval_ms(mode, 50, 0, true, 30000, false), 50);
        assert_eq!(rgb_interval_ms(mode, 50, 2, false, 30000, false), 100);
    }
    for mode in [1, 3, 4, 5, 8, 9, 10] {
        assert_eq!(rgb_interval_ms(mode, 20, 0, false, 30000, false), 100);
        assert_eq!(rgb_interval_ms(mode, 20, 0, false, 0, false), 25);
        assert_eq!(rgb_interval_ms(mode, 20, 0, false, 30000, true), 25);
    }
    for mode in [2, 6, 7] {
        assert_eq!(rgb_interval_ms(mode, 20, 0, false, 30000, false), 25);
        assert_eq!(rgb_interval_ms(mode, 20, 0, true, 30000, false), 50);
        assert_eq!(rgb_interval_ms(mode, 20, 2, false, 30000, false), 100);
    }
    assert_eq!(rgb_interval_ms(2, 0, 0, false, 30000, false), 100);
}

#[test]
fn palette_dynamic_edges_do_not_retrigger_or_leave_ghosts() {
    for layer in [Some(1), None] {
        let mut fade = LayerBlend::new();
        let mut prev = [[40; 3]; 36];
        fade.palette_step(599, layer, 1, true, Some(&prev), 300);
        for t in [600, 799, 800, 801, 849, 850, 851, 899, 900, 901] {
            let mut frame = [[10; 3]; 36];
            frame[0] = if t < 800 { [10; 3] } else { [20; 3] };
            frame[1] = if t < 850 { [10; 3] } else { [0; 3] };
            let progress = fade.palette_step(t, layer, 2, true, Some(&prev), 300);
            fade.apply(&mut frame, progress, 100);
            if t >= 800 {
                assert_eq!(frame[0], [20; 3]);
            }
            if t >= 850 {
                assert_eq!(frame[1], [0; 3]);
            }
            if t == 800 {
                assert_eq!(frame[2], [20; 3]);
            }
            if t >= 900 {
                assert_eq!(frame[2], [10; 3]);
            }
            prev = frame;
        }
    }
}

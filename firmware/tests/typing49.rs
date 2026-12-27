//! Exercise production split merge, HID ownership/counting, WPM publication,
//! history and OLED pixels. Synthetic edges and assigned usages replace the
//! hardware scan and keymap. Vial/Morse is covered by typing_dance49.rs.
use super::*;
use core::sync::atomic::AtomicU16;
use rmk_types::keycode::HidKeyCode;
#[path = "../src/wire_codec.rs"]
mod codec;
#[path = "../../rmk-ui-core/rmk/src/split/hybrid_model.rs"]
mod split;

#[test]
fn overview_shows_combined_typing_in_digits_and_chart() {
    use split::{Router, Source};
    let mut owners = [None; 6];
    let mut codes = [HidKeyCode::No; 6];
    let ui = AtomicU16::new(0);
    let mut history = display_update::History::new();
    let mut s = settings();
    s.diagnostics = sample_diagnostics(1);
    let mut right = Source::new();
    let mut merged = Router::new();
    merged.watch(true);
    merged.hello(41, right.frame, 0);
    let wire = |dst: &mut Router, src: &Source, now: u64| {
        let id = now as u16;
        let reply = codec::reply(id, (src.frame.seq, src.frame.held, 41, src.history));
        let (seq, held, tag, history) = codec::read_reply(&reply, id, 41).unwrap();
        dst.wire(now, tag, split::Frame { seq, held }, history)
    };
    assert!(!wire(&mut merged, &right, 1));
    assert!(wire(&mut merged, &right, 10));
    // Both RIGHT-only samples, mixed input, then LEFT only. BLE & TRRS
    // receive duplicate snapshots. The last tap loses the first radio image.
    for (i, key) in [44, 14, 44, 14, 44].into_iter().enumerate() {
        let at = 250 * i as u64 + 20;
        let (owner, usage) = if key == 44 {
            right.update_id(14, true);
            if i == 0 {
                assert!(wire(&mut merged, &right, at));
                merged.observe_radio(at + 1, right.frame, right.history);
            } else if i == 4 {
                right.update_id(14, false);
                merged.observe_radio(at + 10, right.frame, right.history);
            } else {
                merged.observe_radio(at, right.frame, right.history);
                merged.observe_radio(at + 1, right.frame, right.history);
            }
            let edge = merged.pop().unwrap();
            assert!(edge.down && !edge.resync);
            if i != 4 {
                right.update_id(14, false);
                merged.observe_radio(at + 10, right.frame, right.history);
            }
            let up = merged.pop().unwrap();
            assert!(!up.down && !up.resync && up.id == edge.id);
            assert!(merged.pop().is_none());
            (edge.id + 30, HidKeyCode::J)
        } else {
            (key, HidKeyCode::A)
        };
        let mut pending = None;
        let slot = panda_wpm::register(
            &mut owners,
            &mut codes,
            owner,
            usage,
            |id| id,
            true,
            &mut pending,
        )
        .unwrap();
        let raw = codes.map(|k| k as u8);
        assert_eq!(
            panda_wpm::record_report(&mut pending, &raw, 0, 0, false, at, 0),
            Some(usage as u8)
        );
        owners[slot] = None;
        codes[slot] = HidKeyCode::No;
        let tick = at - 20 + 250;
        panda_wpm::sample_ui(tick, 0, 2, &ui);
        let speed = display_update::speed_source(true, &ui);
        assert_eq!(speed, 6 * (i as u16 + 1));
        let (h, _) = history.update_left(0, tick, speed, 0);
        assert_eq!(u16::from(h[29]), speed);
        let mut m = model(&h);
        m.wpm = speed;
        let pixels = Frame::draw_with_system(true, &m, &s, tick).pixels;
        m.wpm = 0;
        assert_ne!(pixels, Frame::draw_with_system(true, &m, &s, tick).pixels);
        m.wpm = speed;
        m.history = &[0; 30];
        assert_ne!(pixels, Frame::draw_with_system(true, &m, &s, tick).pixels);
    }
    assert_eq!(display_update::speed_source(false, &ui), 0);
    panda_wpm::sample_ui(1500, 1, 2, &ui);
    let speed = display_update::speed_source(true, &ui);
    assert_eq!(speed, 0);
    assert_eq!(history.update_left(1, 1500, speed, 0), ([0; 30], 0));

    // In the same stream check duplicate physical DOWN, same HID across
    // owners, macro/resync, full slots and both release orders.
    for order in [[14, 44], [44, 14]] {
        let epoch = order[0] as u32;
        let mut pending = None;
        for (id, count, expected) in [
            (14, true, Some(4)),
            (14, true, None),
            (44, true, None),
            (60, false, None),
            (61, false, None),
        ] {
            let code = if id < 60 {
                HidKeyCode::A
            } else {
                HidKeyCode::J
            };
            panda_wpm::register(
                &mut owners,
                &mut codes,
                id,
                code,
                |p| p,
                count,
                &mut pending,
            )
            .unwrap();
            let raw = codes.map(|k| k as u8);
            assert_eq!(
                panda_wpm::record_report(&mut pending, &raw, 0, 0, false, 2000, epoch),
                expected
            );
        }
        for id in [62, 63] {
            panda_wpm::register(
                &mut owners,
                &mut codes,
                id,
                HidKeyCode::K,
                |p| p,
                false,
                &mut pending,
            )
            .unwrap();
        }
        assert!(
            panda_wpm::register(
                &mut owners,
                &mut codes,
                15,
                HidKeyCode::B,
                |p| p,
                true,
                &mut pending
            )
            .is_none()
        );
        assert_eq!(pending, None);
        for id in order.into_iter().chain([60, 61, 62, 63]) {
            let index = owners.iter().position(|&x| x == Some(id)).unwrap();
            owners[index] = None;
            codes[index] = HidKeyCode::No;
        }
        assert_eq!(panda_wpm::sample_ui(2250, epoch, 2, &ui), 6);
    }
    // A held keypad key must not gain a new count when the LED changes.
    for (epoch, leds, respect, expected) in
        [(70, 0, true, 0), (71, 1, true, 66), (72, 0, false, 66)]
    {
        for usage in 89..=99 {
            let hit = panda_wpm::record_report(
                &mut Some(0),
                &[usage, 0, 0, 0, 0, 0],
                0,
                leds,
                respect,
                2500,
                epoch,
            );
            assert_eq!(hit.is_some(), expected != 0);
        }
        assert_eq!(panda_wpm::sample_ui(2750, epoch, 2, &ui), expected);
    }
}

#[test]
fn late_polls_do_not_retime_keys_or_flush_fresh_input() {
    for base in [0, (u32::MAX as u64 / 250) * 250, u32::MAX as u64 * 250] {
        let mut w = panda_wpm::Estimator::new();
        w.record_at(4, 0, base + 249, 0);
        assert_eq!(w.sample_at(base + 249, 0, 2), 0);
        w.record_at(4, 0, base + 250, 0);
        assert_eq!(w.sample_at(base + 250, 0, 2), 6);
        w.record_at(4, 0, base + 251, 0);
        assert_eq!(w.sample_at(base + 251, 0, 2), 6);
        assert_eq!(w.sample_at(base + 500, 0, 2), 18);
        for t in [1999, 2000, 2001] {
            assert_eq!(w.sample_at(base + t, 0, 2), 18);
        }
        w.record_at(4, 0, base + 2249, 0);
        assert_eq!(w.sample_at(base + 2250, 0, 2), 18);
        assert_eq!(w.sample_at(base + 2500, 0, 2), 6);
        assert_eq!(w.sample_at(base + 60000, 0, 2), 0);
        w.record_at(4, 0, base + 62249, 0);
        for _ in 0..9 {
            assert_eq!(w.sample_at(base + 62250, 0, 2), 6);
        }
        assert_eq!(w.sample_at(base + 62250, 1, 2), 0);
        w.record_at(4, 0, base + 62251, 1);
        assert_eq!(w.sample_at(base + 62500, 1, 2), 6);
    }
}

#[test]
fn wpm_windows_share_buckets_and_saturate_without_overflow() {
    let mut w = panda_wpm::Estimator::new();
    for bucket in 0..20 {
        for _ in 0..300 {
            w.record_at(4, 0, bucket * 250, 0);
        }
    }
    for seconds in [1, 2, 3, 5] {
        assert_eq!(w.sample_at(5000, 0, seconds), 12 * 4 * 255);
    }
    for seconds in [1, 2, 3, 5] {
        assert_eq!(
            w.sample_at(6000, 0, seconds),
            12 * 4 * 255 * (seconds as u16 - 1) / seconds as u16
        );
    }
}

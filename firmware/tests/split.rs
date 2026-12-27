//! Actual no-heap split protocol state, exercised without a radio or clock.
#![allow(dead_code, unexpected_cfgs)]
#[path = "../../rmk-ui-core/rmk/src/panda_maintenance.rs"]
mod maintenance;
#[path = "../../rmk-ui-core/rmk/src/panda_record.rs"]
mod panda_record;
#[path = "../../rmk-ui-core/rmk/src/split/panda_sync.rs"]
mod sync;
mod panda_system {
    pub const VERSION: u16 = 0x0808;
    pub static RECEIVER_VERSION: core::sync::atomic::AtomicU16 =
        core::sync::atomic::AtomicU16::new(0);
}

#[test]
fn standalone_epoch_barrier_recovers_one_sided_restart_and_ack_loss() {
    let mut rx = sync::PaletteRx::new();
    let mut right = sync::WireEpoch::default();
    assert!(right.open(10));
    let mut old_tx = sync::PaletteTx::new();
    for generation in 1..=5 {
        old_tx.update(palette(generation));
        for (g, part, data) in parts(&mut old_tx, 0) {
            rx.receive(g, part, data);
        }
    }
    let mut left = sync::WireEpoch::start(11);
    assert!(!left.confirm(right.token()));
    assert!(right.open(left.token()));
    rx = sync::PaletteRx::new();
    assert!(!right.open(left.token()));
    assert!(left.confirm(right.token()));
    let mut tx = sync::PaletteTx::new();
    tx.update(palette(77));
    for (g, part, data) in parts(&mut tx, 0) {
        assert_eq!(g, 1);
        let result = rx.receive(g, part, data);
        if part == 3 {
            assert_eq!(result.apply, Some(palette(77)));
            let (gen_id, hash) = result.ack.unwrap();
            assert!(tx.acknowledge(gen_id, hash));
        }
    }
    assert!(left.ready());
    assert!(!left.confirm(sync::WireEpoch::default().token()));
    assert!(!left.ready());
}

fn palette(value: u8) -> [u8; 108] {
    core::array::from_fn(|i| value.wrapping_add(i as u8))
}
fn parts(tx: &mut sync::PaletteTx, now: u32) -> Vec<(u16, u8, [u8; 27])> {
    (0..4).map(|_| tx.next(now).unwrap()).collect()
}

#[test]
fn out_of_order_commit_is_atomic_and_duplicate_ack_does_not_reapply() {
    let data = palette(7);
    let mut tx = sync::PaletteTx::new();
    tx.update(data);
    let chunks = parts(&mut tx, 0);
    let mut rx = sync::PaletteRx::new();
    for &index in &[2, 0, 3] {
        let (g, p, d) = chunks[index];
        let result = rx.receive(g, p, d);
        assert!(result.apply.is_none() && result.ack.is_none());
    }
    let (g, p, d) = chunks[1];
    let result = rx.receive(g, p, d);
    assert_eq!(result.apply, Some(data));
    assert!(tx.acknowledge(result.ack.unwrap().0, sync::checksum(&data)));
    let (g, p, d) = chunks[0];
    let duplicate = rx.receive(g, p, d);
    assert!(duplicate.apply.is_none());
    assert_eq!(duplicate.ack, result.ack);
    assert!(tx.next(100000).is_none());
}
#[test]
fn lost_part_and_lost_ack_recover_with_bounded_retries() {
    let data = palette(17);
    let mut tx = sync::PaletteTx::new();
    tx.update(data);
    let chunks = parts(&mut tx, 100);
    let mut rx = sync::PaletteRx::new();
    for &index in &[0, 1, 3] {
        let (g, p, d) = chunks[index];
        assert!(rx.receive(g, p, d).apply.is_none());
    }
    assert!(tx.next(399).is_none());
    let retry = parts(&mut tx, 400);
    let mut applies = 0;
    let mut ack = None;
    for (g, p, d) in retry {
        let r = rx.receive(g, p, d);
        applies += usize::from(r.apply.is_some());
        ack = r.ack.or(ack);
    }
    assert_eq!(applies, 1);
    assert!(ack.is_some());
    assert!(tx.next(999).is_none());
    let retry = parts(&mut tx, 1000);
    for (g, p, d) in retry {
        let r = rx.receive(g, p, d);
        assert!(r.apply.is_none());
        if let Some((g, c)) = r.ack {
            assert!(tx.acknowledge(g, c));
        }
    }
    assert!(tx.next(u32::MAX).is_none());
}
#[test]
fn checksum_mismatch_restarts_a_fresh_generation() {
    let data = palette(23);
    let mut tx = sync::PaletteTx::new();
    tx.update(data);
    let chunks = parts(&mut tx, 0);
    let mut rx = sync::PaletteRx::new();
    let mut wrong_ack = None;
    for (g, p, mut d) in chunks {
        if p == 1 {
            d[0] ^= 1;
        }
        wrong_ack = rx.receive(g, p, d).ack.or(wrong_ack);
    }
    let (g, c) = wrong_ack.unwrap();
    assert!(!tx.acknowledge(g, c));
    assert!(!tx.confirmed());
    let chunks = parts(&mut tx, 1);
    assert_ne!(chunks[0].0, g);
    let mut correct = None;
    for (g, p, d) in chunks {
        let r = rx.receive(g, p, d);
        if let Some(palette) = r.apply {
            assert_eq!(palette, data);
        }
        correct = r.ack.or(correct);
    }
    let (g, c) = correct.unwrap();
    assert!(tx.acknowledge(g, c));
    assert!(tx.confirmed());
}
#[test]
fn superseded_generations_and_wrap_are_safe() {
    let mut rx = sync::PaletteRx::new();
    let old = palette(0);
    let new = palette(50);
    rx.receive(65535, 0, old[..27].try_into().unwrap());
    for part in 0..4 {
        let offset = part as usize * 27;
        let r = rx.receive(0, part, new[offset..offset + 27].try_into().unwrap());
        if part < 3 {
            assert!(r.apply.is_none());
        } else {
            assert_eq!(r.apply, Some(new));
        }
        assert!(
            rx.receive(65535, part, old[offset..offset + 27].try_into().unwrap())
                .apply
                .is_none()
        );
    }
    assert!(rx.receive(1, 4, [0; 27]).ack.is_none());
}
#[test]
fn same_palette_is_not_resent_but_new_generation_is() {
    let mut tx = sync::PaletteTx::new();
    let data = palette(1);
    tx.update(data);
    let old = parts(&mut tx, 0);
    assert!(tx.acknowledge(old[0].0, sync::checksum(&data)));
    tx.update(data);
    assert!(tx.next(5000).is_none());
    tx.update(palette(2));
    let first = tx.next(5000).unwrap();
    assert_eq!(first.0, old[0].0.wrapping_add(1));
    assert_eq!(first.1, 0);
    assert!(!tx.acknowledge(old[0].0, sync::checksum(&data)));
    tx.clear();
    assert!(tx.next(10000).is_none());
    tx.update(palette(2));
    assert!(tx.next(10000).is_some());
}
#[test]
fn retry_clock_wrap_does_not_stall_palette() {
    let mut tx = sync::PaletteTx::new();
    tx.update(palette(0));
    parts(&mut tx, u32::MAX - 100);
    assert!(tx.next(198).is_none());
    assert_eq!(tx.next(199).unwrap().1, 0);
}
#[test]
fn only_received_rotary_holds_are_released_once() {
    let mut held = sync::EncoderHolds::new();
    held.update(1, true, true);
    held.update(2, false, true);
    held.update(255, true, true);
    held.update(1, true, false);
    assert_eq!(held.take_release(), Some((255, true)));
    assert_eq!(held.take_release(), Some((2, false)));
    assert_eq!(held.take_release(), None);
    held.update(1, true, true);
    held.update(1, true, true);
    assert_eq!(held.take_release(), Some((1, true)));
    assert_eq!(held.take_release(), None);
}
#[test]
fn delayed_heartbeat_preserves_fresh_local_activity() {
    assert_eq!(sync::merge_activity(1000, 995, 5000, 4500), 995);
    assert_eq!(sync::merge_activity(1000, 500, 5000, 4990), 990);
    assert_eq!(sync::merge_activity(20, u32::MAX - 10, 5000, 4990), 10);
}
#[test]
fn reconnect_backoff_is_bounded_and_sleep_aware() {
    for attempt in 0..=255 {
        let normal = sync::retry_delay_ms(2, false, attempt);
        let eco = sync::retry_delay_ms(1, false, attempt);
        let asleep = sync::retry_delay_ms(0, true, attempt);
        assert!(normal <= eco && eco <= asleep && asleep <= 30000);
    }
    assert_eq!(sync::retry_delay_ms(0, false, 0), 100);
    assert_eq!(sync::retry_delay_ms(1, false, 255), 5000);
}
#[test]
fn version_announcement_is_distinct_from_host_commands() {
    let request = maintenance::receiver_announcement();
    let mut reply = [0; 32];
    assert_eq!(maintenance::packet(1, &request, &mut reply), Some(false));
    assert!(maintenance::receiver_announcement_reply(&reply));
    assert_eq!(
        panda_system::RECEIVER_VERSION.load(core::sync::atomic::Ordering::Relaxed),
        0x0808
    );
    assert_eq!(maintenance::packet(2, &request, &mut reply), Some(false));
    assert_eq!(reply[0], 255);
    assert!(!maintenance::receiver_announcement_reply(&reply));
    assert!(!maintenance::receiver_announcement_reply(&[0; 32]));
}

#[test]
fn moving_palette_waits_for_ack_then_offers_latest_without_starvation() {
    let mut tx = sync::PaletteTx::new();
    tx.offer(palette(1));
    let chunks = parts(&mut tx, 0);
    for n in 2..20 {
        tx.offer(palette(n));
        assert!(!tx.confirmed());
        assert!(tx.matches(&palette(1)));
    }
    assert!(tx.acknowledge(chunks[0].0, sync::checksum(&palette(1))));
    assert!(tx.ready_to_display());
    tx.offer(palette(19));
    assert!(tx.matches(&palette(19)));
    assert_eq!(parts(&mut tx, 30)[0].0, chunks[0].0.wrapping_add(1));
}

#[test]
fn reconnect_holds_recent_tap_dedup_and_stale_expiry() {
    let mut s = sync::ReconnectKeys::new();
    s.key(1, 2, true, 100);
    s.key(1, 2, true, 101);
    s.key(2, 3, true, 200);
    s.key(2, 3, false, 250);
    assert_eq!(s.connect(300), ((1u64 << 8), None));
    assert_eq!(s.connect(301), ((1u64 << 8), None));
    s.key(1, 2, false, 302);
    s.offline();
    s.key(0, 0, false, 400);
    assert_eq!(s.connect(401), (0, None));
    s.offline();
    s.key(3, 3, true, u32::MAX - 100);
    s.key(3, 3, false, u32::MAX - 50);
    assert_eq!(s.connect(20), (0, Some(21)));
    s.offline();
    s.key(0, 1, true, 100);
    s.key(0, 1, false, 110);
    assert_eq!(s.connect(2200), (0, None));
    s.offline();
    s.key(0, 1, true, 3000);
    s.key(0, 1, false, 3600);
    assert_eq!(s.connect(3601), (0, None));
    s.offline();
    s.key(0, 2, true, 4000);
    s.key(0, 2, false, 4050);
    s.key(0, 2, true, 4100);
    assert_eq!(s.connect(4200), (4, None));
}

#[test]
fn idle_metadata_period_preserves_active_burst_and_wrap() {
    assert_eq!(sync::metadata_period_ms(100, 100, false), 1000);
    assert_eq!(sync::metadata_period_ms(6000, 0, false), 5000);
    assert_eq!(sync::metadata_period_ms(6000, 0, true), 1000);
    assert_eq!(sync::metadata_period_ms(10, u32::MAX - 100, false), 1000);
}

#[test]
fn reconnect_suppresses_chords_and_multiple_taps_but_preserves_wake_across_retry() {
    let mut s = sync::ReconnectKeys::new();
    s.key(0, 0, true, 100);
    s.key(0, 0, false, 150);
    s.offline();
    assert_eq!(s.connect(300), (0, Some(0)));
    s.offline();
    s.key(0, 0, true, 400);
    s.key(0, 1, true, 410);
    s.key(0, 0, false, 420);
    s.key(0, 1, false, 430);
    assert_eq!(s.connect(450), (0, None));
    s.offline();
    s.key(0, 0, true, 500);
    s.key(0, 0, false, 510);
    s.key(0, 1, true, 520);
    s.key(0, 1, false, 530);
    assert_eq!(s.connect(550), (0, None));
}

#[test]
fn wake_hello_is_bounded_negotiated_and_invalidated_by_new_input() {
    assert!(sync::wake_tap_allowed(100, 300, 1, 1, true));
    assert!(!sync::wake_tap_allowed(100, 601, 1, 1, true));
    assert!(!sync::wake_tap_allowed(100, 300, 1, 2, true));
    assert!(!sync::wake_tap_allowed(100, 300, 1, 1, false));
    assert!(sync::wake_tap_allowed(u32::MAX - 100, 20, 1, 1, true));
}

#[test]
fn wake_never_combines_with_modifiers_menu_layer_or_held_keys() {
    assert!(sync::allow_wake_tap(29, 0, 0, 0, 0));
    // The transport can accept a replay while a local Ctrl is still in the FIFO.
    // Re-evaluate the gate at dispatch with the newly processed Ctrl.
    let mut modifiers = 0;
    let accepted = sync::allow_wake_tap(1, 0, modifiers, 0, 0);
    modifiers |= 1;
    assert!(accepted && !sync::allow_wake_tap(1, 1, modifiers, 0, 0));
    for args in [
        (30, 0, 0, 0, 0),
        (0, 1, 0, 0, 0),
        (0, 0, 1, 0, 0),
        (0, 0, 0, 1, 0),
        (0, 0, 0, 0, 5),
    ] {
        assert!(!sync::allow_wake_tap(
            args.0, args.1, args.2, args.3, args.4
        ));
    }
    assert_eq!(sync::poll_period_ms(7000, 0, false), 100);
    assert_eq!(sync::poll_period_ms(7000, 0, true), 20);
    assert_eq!(sync::poll_period_ms(5, u32::MAX - 100, false), 20);
}

fn baseline() -> (sync::PaletteTx, sync::PaletteRx) {
    let mut tx = sync::PaletteTx::new();
    let mut rx = sync::PaletteRx::new();
    tx.enable_delta(true);
    rx.enable_delta(true);
    tx.update(palette(1));
    for (g, p, d) in parts(&mut tx, 0) {
        if let Some((g, c)) = rx.receive(g, p, d).ack {
            assert!(tx.acknowledge(g, c));
        }
    }
    assert!(tx.confirmed());
    (tx, rx)
}

#[test]
fn all_delta_masks_atomic_reorder_and_legacy_fallback() {
    for mask in 1..16u8 {
        let (mut tx, mut rx) = baseline();
        let mut data = palette(1);
        for i in 0..4 {
            if mask & (1 << i) != 0 {
                data[i * 27] ^= 123;
            }
        }
        tx.offer(data);
        let mut chunks = Vec::new();
        while let Some(chunk) = tx.next(1) {
            chunks.push(chunk);
        }
        assert_eq!(chunks.len(), mask.count_ones() as usize);
        let mut legacy = sync::PaletteRx::new();
        while let Some((g, p, d)) = chunks.pop() {
            if mask != 15 {
                assert!(legacy.receive(g, p, d).apply.is_none());
            }
            let r = rx.receive(g, p, d);
            if chunks.is_empty() {
                assert_eq!(r.apply, Some(data));
                let (sequence, crc) = r.ack.unwrap();
                assert!(tx.acknowledge(sequence, crc));
                assert!(rx.receive(g, p, d).apply.is_none());
            } else {
                assert!(r.apply.is_none() && r.ack.is_none());
            }
        }
        tx.enable_delta(false);
        data[4] ^= 1;
        tx.offer(data);
        assert!(parts(&mut tx, 2).iter().all(|(_, p, _)| *p < 4));
    }
}

#[test]
fn lost_delta_recovers_by_full_generation() {
    let (mut tx, mut rx) = baseline();
    let mut data = palette(1);
    data[27] ^= 2;
    data[107] ^= 4;
    tx.offer(data);
    let (g, p, d) = tx.next(1).unwrap();
    assert!(rx.receive(g, p, d).apply.is_none());
    let _lost = tx.next(1).unwrap();
    assert!(tx.next(300).is_none());
    for (sequence, part, bytes) in parts(&mut tx, 301) {
        assert_ne!(sequence, g);
        assert!(part < 4);
        let received = rx.receive(sequence, part, bytes);
        if part == 3 {
            assert_eq!(received.apply, Some(data));
        }
    }
}

#[test]
fn sleeping_palette_stops_blink_traffic_and_retry_cost_is_adaptive() {
    assert!(!sync::palette_visible(100, 0, 0, 0, 3, true, false));
    assert!(!sync::palette_visible(60001, 0, 20, 0, 0, false, false));
    assert!(sync::palette_visible(60001, 60000, 20, 0, 0, false, false));
    assert!(sync::palette_visible(99999, 0, 20, 1, 1, false, true));
    assert_eq!(sync::palette_retry_floor(0, true), 300);
    assert_eq!(sync::palette_retry_floor(1, true), 600);
    assert_eq!(sync::palette_retry_floor(0, false), 2000);
}
#[test]
fn stats_key_ignores_hidden_changes_but_tracks_visible_best_and_fingers() {
    let f = [0; 14];
    let a = sync::stats_visible_key(0, 0, 0, f, [0; 10]);
    let mut changed = f;
    changed[0] = 99;
    assert_eq!(a, sync::stats_visible_key(0, 0, 0, changed, [5; 10]));
    changed[6] = 100;
    assert_ne!(a, sync::stats_visible_key(0, 0, 0, changed, [0; 10]));
    let a = sync::stats_visible_key(7, 0, 0, f, [0; 10]);
    assert_ne!(a, sync::stats_visible_key(7, 0, 0, f, [1; 10]));
}
#[test]
fn retry_floor_does_not_send_an_idle_retry_early() {
    let mut tx = sync::PaletteTx::new();
    tx.set_retry_floor(2000);
    tx.update(palette(1));
    parts(&mut tx, 0);
    assert!(tx.next(1999).is_none());
    assert!(tx.next(2000).is_some());
    assert_eq!(tx.retries(), 1);
}

#[test]
fn burst_rgb_frames_coalesce_under_delayed_ack_without_losing_latest() {
    let mut tx = sync::PaletteTx::new();
    let mut ack: Option<(u32, u16, u32)> = None;
    let mut packets = 0;
    let mut desired = palette(0);
    for now in 0..1000u32 {
        desired = palette((now % 251) as u8);
        tx.offer(desired);
        while let Some((generation, part, _)) = tx.next(now) {
            packets += 1;
            if part & 3 == 3 {
                ack = Some((now + 20, generation, sync::checksum(&desired)));
            }
        }
        if let Some((_at, generation, hash)) = ack.filter(|a| now >= a.0) {
            assert!(tx.acknowledge(generation, hash));
            ack = None;
        }
    }
    // Let the final in-flight immutable palette finish, then offer the retained latest.
    if let Some((_, generation, hash)) = ack {
        assert!(tx.acknowledge(generation, hash));
    }
    tx.offer(desired);
    let mut last = None;
    while let Some((generation, _, _)) = tx.next(1100) {
        last = Some(generation);
        packets += 1;
    }
    if let Some(generation) = last {
        assert!(tx.acknowledge(generation, sync::checksum(&desired)));
    }
    assert!(tx.matches(&desired) && tx.confirmed());
    assert!(
        packets < 220,
        "coalesced packets {packets}, not4000 full-frame packets"
    );
}

#[path = "../../rmk-ui-core/rmk/src/split/hybrid_model.rs"]
mod hybrid_model;
mod hybrid {
    use super::hybrid_model::{Edge, Frame, Router, Source};
    fn pair() -> (Router, Source) {
        let s = Source::new();
        let mut r = Router::new();
        r.hello(321, s.frame, 0);
        assert!(!r.wire(1, 321, s.frame, s.history));
        assert!(r.wire(9, 321, s.frame, s.history));
        (r, s)
    }
    fn drain(r: &mut Router) -> Vec<Edge> {
        core::iter::from_fn(|| r.pop()).collect()
    }
    #[test]
    fn wire_requires_same_session_and_two_recent_responses() {
        let mut r = Router::new();
        let f = Frame::default();
        for t in 0..5 {
            assert!(!r.wire(t, 1, f, [255; 8]));
        }
        r.hello(1, f, 5);
        assert!(!r.wire(6, 1, f, [255; 8]));
        assert!(!r.wire(106, 1, f, [255; 8]));
        assert!(!r.wire(107, 2, f, [255; 8]));
        assert!(r.wire(108, 1, f, [255; 8]));
        assert!(r.active(207));
        assert!(!r.active(208));
        r.hello(2, f, 209);
        assert!(!r.wire(210, 1, f, [255; 8]));
    }
    #[test]
    fn fastest_transport_wins_and_no_duplicate_on_crossover() {
        let (mut r, mut s) = pair();
        let down = s.update(4, 5, true);
        assert!(r.wire(10, 321, down, s.history));
        r.radio(down);
        let up = s.update(4, 5, false);
        r.radio(up);
        assert!(r.wire(12, 321, up, s.history));
        assert!(!r.wire(13, 321, down, [29, 255, 255, 255, 255, 255, 255, 255]));
        assert_eq!(
            drain(&mut r),
            [
                Edge {
                    id: 29,
                    down: true,
                    resync: false
                },
                Edge {
                    id: 29,
                    down: false,
                    resync: false
                }
            ]
        );
        assert_eq!(r.wire_count, 1);
        r.radio(s.update(3, 3, true));
        assert!(r.wire(14, 321, s.frame, s.history));
        assert_eq!(r.wire_count, 1);
    }
    #[test]
    fn reversed_history_reconstructs_short_tap_and_chord_before_mirror() {
        let (mut r, mut s) = pair();
        let a = s.update(1, 0, true);
        let b = s.update(1, 0, false);
        let c = s.update(1, 3, true);
        assert!(r.wire(17, 321, c, s.history));
        for v in [a, b, c] {
            r.radio(v);
        }
        assert_eq!(
            drain(&mut r)
                .into_iter()
                .map(|e| (e.id, e.down))
                .collect::<Vec<_>>(),
            [(6, true), (6, false), (9, true)]
        );
        assert_eq!(r.wire_count, 2);
    }
    #[test]
    fn no_stuck_keys_on_double_disconnect_and_no_click_from_recovery() {
        let (mut r, mut s) = pair();
        r.radio(s.update(4, 5, true));
        assert_eq!(r.pop().unwrap().id, 29);
        r.disconnect(20);
        assert_eq!(r.expiry(), Some(109));
        r.tick(108);
        assert_eq!(r.pop(), None);
        r.tick(109);
        assert_eq!(
            r.pop(),
            Some(Edge {
                id: 29,
                down: false,
                resync: true
            })
        );
        r.tick(110);
        assert_eq!(r.pop(), None);
        assert!(!r.wire(116, 321, s.frame, s.history));
        assert!(r.wire(124, 321, s.frame, s.history));
        assert_eq!(
            r.pop(),
            Some(Edge {
                id: 29,
                down: true,
                resync: true
            })
        );
        r.hello(321, s.frame, 127);
        assert_eq!(r.pop(), None);
        r.radio(s.update(4, 5, false));
        assert_eq!(r.pop().unwrap().down, false);
    }
    #[test]
    fn wire_continues_while_ble_absent_and_replayed_tap_is_rejected() {
        let (mut r, mut s) = pair();
        r.disconnect(16);
        let down = s.update(2, 1, true);
        assert!(r.wire(18, 321, down, s.history));
        let up = s.update(2, 1, false);
        assert!(r.wire(26, 321, up, s.history));
        assert!(r.already_seen(321, up));
        assert!(!r.already_seen(326, up));
        r.hello(321, down, 30);
        assert_eq!(drain(&mut r).len(), 2);
        r.radio(up);
        assert!(r.pop().is_none());
    }
    #[test]
    fn bad_history_and_impossible_masks_cannot_press_keys_or_renew_link() {
        let (mut r, mut s) = pair();
        let f = s.update(3, 3, true);
        assert!(!r.wire(14, 321, f, [30, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!r.wire(18, 321, f, [20, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!r.wire(22, 321, Frame { seq: 0, held: 4 }, [255; 8]));
        let invalid = Frame {
            seq: 1,
            held: 3 << 30,
        };
        assert!(!r.wire(28, 321, invalid, [255; 8]));
        r.radio(invalid);
        assert!(!r.active(109));
        assert!(r.pop().is_none());
    }
    #[test]
    fn gap_over_eight_edges_keeps_fifo_but_bounds_held_state_repair() {
        let (mut r, mut s) = pair();
        r.radio(s.update(0, 0, true));
        assert!(r.pop().unwrap().down);
        s.update(0, 0, false);
        s.update(0, 1, true);
        s.update(0, 1, false);
        s.update(0, 2, true);
        for _ in 0..3 {
            s.update(0, 3, true);
            s.update(0, 3, false);
        }
        assert!(!r.wire(12, 321, s.frame, s.history));
        assert!(!r.wire(43, 321, s.frame, s.history));
        assert!(r.pop().is_none());
        assert!(r.wire(44, 321, s.frame, s.history));
        assert_eq!(
            drain(&mut r),
            [
                Edge {
                    id: 0,
                    down: false,
                    resync: true
                },
                Edge {
                    id: 2,
                    down: true,
                    resync: true
                }
            ]
        );
        assert_eq!(r.wire_count, 0);
    }
    #[test]
    fn sequence_wrap_and_full_ble_snapshot_are_exact() {
        let mut r = Router::new();
        let mut s = Source::new();
        s.frame.seq = u16::MAX;
        r.hello(1, s.frame, 0);
        assert!(!r.wire(1, 1, s.frame, s.history));
        let f = s.update(4, 5, true);
        assert_eq!(f.seq, 0);
        assert_eq!(Frame::unpack(f.pack()), f);
        assert!(r.wire(9, 1, f, s.history));
        r.radio(f);
        assert_eq!(drain(&mut r).len(), 1);
    }
    #[test]
    fn bounded_overload_reconciles_against_last_dispatched_state() {
        let (mut r, mut s) = pair();
        r.radio(s.update(0, 0, true));
        assert!(r.pop().unwrap().down);
        let mut bits = 1u32;
        for i in 0..512 {
            r.radio(s.update(2, 0, i % 2 == 0));
        }
        r.radio(s.update(0, 0, false));
        for edge in drain(&mut r) {
            assert_ne!(bits & (1 << edge.id) != 0, edge.down);
            bits ^= 1 << edge.id;
        }
        assert_eq!(bits, 0);
    }
}

#[test]
fn offline_encoder_cancels_pending_tap_both_before_and_after_release() {
    for moment in [0, 1] {
        let mut keys = sync::ReconnectKeys::new();
        keys.key(0, 0, true, 100);
        if moment == 0 {
            keys.encoder(103);
        }
        keys.key(0, 0, false, 110);
        if moment == 1 {
            keys.encoder(133);
        }
        assert_eq!(keys.connect(200), (0, None));
        keys.offline();
        keys.key(0, 1, true, 5000);
        keys.key(0, 1, false, 5100);
        assert_eq!(keys.connect(5200), (0, Some(1)));
    }
}

#[test]
fn palette_trigger_is_atomic_across_loss_retry_and_delta() {
    for delta in [false, true] {
        let mut tx = sync::PaletteTx::new();
        let mut rx = sync::PaletteRx::new();
        tx.enable_delta(delta);
        rx.enable_delta(delta);
        let mut data = palette(40);
        tx.offer_frame(data, false);
        for (g, p, d) in parts(&mut tx, 0) {
            let frame = rx.receive(g, p, d);
            if let Some((g, crc)) = frame.ack {
                assert!(!frame.immediate);
                assert!(tx.acknowledge(g, crc));
            }
        }
        data[0] = 0;
        data[34] = 0;
        tx.offer_frame(data, true);
        let packets: Vec<_> = core::iter::from_fn(|| tx.next(40)).collect();
        assert!(packets.iter().all(|(_, p, _)| p & 64 != 0));
        let (g, p, d) = packets[0];
        assert!(rx.receive(g, p, d).apply.is_none());
        let (g, p, d) = packets[1];
        assert!(rx.receive(g, p ^ 64, d).apply.is_none());
        tx.offer_frame(palette(55), false);
        let mut applied = 0;
        for (g, p, d) in parts(&mut tx, 340) {
            assert_ne!(p & 64, 0);
            let r = rx.receive(g, p, d);
            if let Some(bytes) = r.apply {
                assert!(r.immediate);
                assert_eq!(bytes, data);
                applied += 1;
            }
            if let Some((g, crc)) = r.ack {
                assert!(tx.acknowledge(g, crc));
            }
        }
        assert_eq!(applied, 1);
        tx.offer_frame(palette(55), false);
        assert!(parts(&mut tx, 350).iter().all(|(_, p, _)| p & 64 == 0));
    }
}

#[test]
fn ui53_retry_echo_session_and_deadlines() {
    let mut tx = sync::UiSync::default();
    let t = u64::MAX - 100;
    assert!(tx.request(t));
    tx.sent(t, 7);
    for age in [199, 200, 201] {
        assert_eq!(tx.due(t.wrapping_add(age)), age >= 200);
    }
    tx.sent(t.wrapping_add(200), 8);
    assert_eq!(tx.accept(110, 7), None);
    assert_eq!(tx.accept(110, 8), Some((Some(211), 11)));
    assert_eq!(tx.accept(111, 8), None);
    assert!(!tx.request(10000));
    tx.sent(200, 9);
    assert_eq!(tx.accept(2201, 9), None);
    assert_eq!(tx.accept((1u64<<32)+201, 9),None);
    for age in [1999,2000,2001] {
        tx.sent(3000,10);
        assert_eq!(tx.accept(3000+age,10).is_some(),age<=2000);
    }
    let mut other = sync::UiSync::default();
    assert_eq!(other.accept(111, 8), None);
    for ms in [34, 50, 67, 100] {
        let mut t = 0;
        while t < ms {
            t += sync::live_delay(20, (ms - t) as u32);
        }
        assert_eq!(t, ms);
    }
    assert_eq!(sync::live_delay(20, 0), 20);
    assert_eq!(sync::stats_period(0, true, true), 250);
    assert_eq!(sync::stats_period(0, true, false), 500);
    assert_eq!(sync::stats_period(1, true, true), 100);
}

#[test]
fn retry57_deadlines_coalesce_and_end_with_session() {
    let t = u64::MAX - 5;
    let mut r = sync::UiRetry::default();
    r.sent(1, false, t);
    r.sent(2, false, t);
    r.sent(1, true, t + 1);
    assert_eq!(r.deadline(), Some(4));
    assert_eq!(r.take_due(3), 0);
    assert_eq!(r.take_due(4), 2);
    assert_eq!(r.take_due(5), 0);
    r.sent(2, false, 4);
    assert_eq!(r.take_due(23), 0);
    assert_eq!(r.take_due(24), 2);
    r.sent(2, false, 24);
    assert_eq!(r.deadline(), None);
    r.sent(4, false, 25);
    r.sent(4, true, 28);
    assert_eq!(r.take_due(35), 0);
    r.sent(8, false, 40);
    assert!(sync::UiRetry::default().deadline().is_none());
    assert_eq!(r.take_due(51), 8);
}

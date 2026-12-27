// SPDX-License-Identifier: MIT
//! Feed the production serializer, line decoder and merger together.
#[allow(dead_code)]
#[path = "../src/wire_codec.rs"]
mod codec;
#[allow(dead_code)]
#[path = "../../rmk-ui-core/rmk/src/split/hybrid_model.rs"]
mod model;
use model::{Frame, Router, Source};
const TAG: u16 = 123;
#[path = "../../rmk-ui-core/rmk/src/ble/dongle_timing.rs"]
mod timing;

#[test]
fn receiver_supervision_bounds_both_negotiated_latencies() {
    for (interval, latency) in [(7_500, 0), (15_000, 30), (7_500, 60)] {
        let bounded = timing::bounded_latency(interval, latency);
        assert!(bounded <= latency);
        let gap = interval * (u64::from(bounded) + 1);
        assert!(gap <= 300_000);
        assert!(gap * 2 < timing::SUPERVISION_MS * 1000);
        assert!(timing::SUPERVISION_MS < 1_000);
    }
}

#[test]
fn idle_wire_ack_starts_radio_heartbeat_before_wire_loss() {
    let mut dst = Router::new();
    let mut src = Source::new();
    dst.watch(true);
    dst.hello(TAG, src.frame, 0);
    assert!(!exchange(&src, &mut dst, 570));
    assert!(exchange(&src, &mut dst, 580));
    let frame = src.update_id(7, true);
    assert!(exchange(&src, &mut dst, 600));
    assert!(dst.pop().unwrap().down);
    assert!(exchange(&src, &mut dst, 620));
    assert!(model::hold_deadline(1000, 600, true, frame) < 1000);
    assert_eq!(model::hold_deadline(650, 600, true, frame), 650);
    assert_eq!(model::hold_deadline(1000, 600, false, frame), 1000);
    // Drop the first radio image. Even then a wire timeout alone must not
    // post a false release before the next heartbeat.
    dst.tick(725);
    assert!(dst.pop().is_none());
    dst.observe_radio(760, frame, src.history);
    for now in (840..1600).step_by(model::REPAIR_MS as usize) {
        dst.tick(now);
        dst.observe_radio(now, frame, src.history);
        assert!(dst.pop().is_none());
    }
    dst.observe_radio(1620, src.update_id(7, false), src.history);
    assert!(!dst.pop().unwrap().down);
    assert!(dst.pop().is_none());
}

#[test]
fn qualification_rejection_and_duplicates_have_distinct_hold_evidence() {
    use model::WireOutcome::*;
    let mut dst = Router::new();
    let mut src = Source::new();
    dst.watch(true);
    dst.hello(TAG, src.frame, 0);
    let stale = src.frame;
    let down = src.update_id(7, true);
    assert_eq!(dst.receive_wire(10, TAG, down, src.history), Qualifying);
    assert!(!dst.right_confirmed(6, 1, 10));
    assert_eq!(dst.receive_wire(15, TAG, down, src.history), Accepted);
    assert!(dst.right_confirmed(6, 1, 15));
    assert!(dst.right_confirmed(4, 1, 20));
    assert_eq!(dst.receive_wire(25, TAG, stale, src.history), Rejected);
    assert!(!dst.right_confirmed(6, 1, 25));
    assert_eq!(dst.receive_wire(30, TAG, down, src.history), Duplicate);
    assert!(dst.right_confirmed(6, 1, 30));
    assert!(!dst.right_confirmed(6, 2, 30));
    dst.tick(490);
    assert!(!dst.right_confirmed(6, 1, 30));
}

fn exchange(src: &Source, dst: &mut Router, now: u64) -> bool {
    let nonce = now as u16;
    let q = codec::query(nonce, TAG, dst.active(now));
    let (id, _) = codec::read_query(&q, TAG).unwrap();
    let packet = codec::reply(id, (src.frame.seq, src.frame.held, TAG, src.history));
    let (seq, held, tag, history) = codec::read_reply(&packet, nonce, TAG).unwrap();
    dst.wire(now, tag, Frame { seq, held }, history)
}

#[test]
fn mirrored_hardware_edges_survive_wrap_dropouts_and_delayed_radio() {
    let mut dst = Router::new();
    let mut src = Source::new();
    dst.hello(TAG, src.frame, 0);
    assert!(!exchange(&src, &mut dst, 1));
    assert!(exchange(&src, &mut dst, 10));
    let mut t = 10;
    let mut expected = 0u32;
    for i in 0..1_000_000u32 {
        let id = ((i / 2) % 30) as u8;
        let down = i % 2 == 0;
        let before = src.frame;
        let current = src.update(id / 6, id % 6, down);
        t += 9;
        if i % 701 == 0 {
            t += model::TIMEOUT + 1;
        } // cable fails but BLE stays up
        let first = i % 3 == 0;
        if first {
            dst.radio(Frame::unpack(current.pack()));
        }
        let accepted = exchange(&src, &mut dst, t);
        if accepted && !first && down {
            expected = expected.wrapping_add(1);
        }
        dst.radio(before);
        dst.radio(current);
        dst.radio(current);
        let edge = dst.pop().expect("missing edge");
        assert_eq!((edge.id, edge.down, edge.resync), (id, down, false));
        assert!(dst.pop().is_none());
    }
    assert!(expected > 300_000);
    assert_eq!(dst.wire_count, expected);
}

#[test]
fn wire_alone_after_boot_recovers_a_fast_tap_and_releases_when_both_fail() {
    let mut src = Source::new();
    let mut dst = Router::new();
    dst.hello(TAG, src.frame, 0);
    exchange(&src, &mut dst, 1);
    exchange(&src, &mut dst, 10);
    dst.disconnect(11);
    src.update(0, 0, true);
    src.update(0, 0, false);
    src.update(4, 5, true);
    assert!(exchange(&src, &mut dst, 20));
    for (id, down) in [(0, true), (0, false), (29, true)] {
        let e = dst.pop().unwrap();
        assert_eq!((e.id, e.down), (id, down));
    }
    dst.tick(20 + model::TIMEOUT);
    let release = dst.pop().unwrap();
    assert_eq!((release.id, release.down), (29, false));
    assert!(!dst.active(20 + model::TIMEOUT));
    assert!(dst.pop().is_none());
}

#[test]
fn cold_wire_order_and_radio_restart_across_encoder() {
    let mut dst = Router::new();
    let mut src = Source::new();
    dst.discover(TAG, 1);
    assert!(!exchange(&src, &mut dst, 1));
    assert!(exchange(&src, &mut dst, 12));
    let before = src.update(4, 1, true);
    src.update_id(31, true);
    src.update_id(31, false);
    assert!(exchange(&src, &mut dst, 24));
    // BLE starts with an old snapshot during wire-only operation.
    dst.hello(TAG, before, 27);
    dst.radio_history(src.frame, src.history);
    dst.radio_history(src.update(4, 1, false), src.history);
    for (id, down) in [(25, true), (31, true), (31, false), (25, false)] {
        let edge = dst.pop().unwrap();
        assert_eq!((edge.id, edge.down, edge.resync), (id, down, false));
    }
    assert!(dst.pop().is_none());
    assert_eq!(dst.wire_count, 1);
    assert_eq!(dst.radio_count, 0);
}

#[test]
fn wire_delivered_down_while_reconnect_releases_does_not_repeat_wake() {
    let mut src = Source::new();
    let mut dst = Router::new();
    dst.hello(TAG, src.frame, 0);
    exchange(&src, &mut dst, 1);
    exchange(&src, &mut dst, 10);
    dst.disconnect(11);
    src.update(1, 2, true);
    assert!(exchange(&src, &mut dst, 15));
    assert!(dst.pop().unwrap().down);
    src.update(1, 2, false);
    assert!(dst.already_seen(TAG, src.frame));
    dst.hello(TAG, src.frame, 40);
    assert!(!dst.pop().unwrap().down);
    assert!(dst.pop().is_none());
    src.update(1, 2, true);
    src.update(1, 2, false);
    assert!(!dst.already_seen(TAG, src.frame));
}

#[test]
fn deterministic_loss_delay_and_duplicate_injection() {
    let mut src = Source::new();
    let mut dst = Router::new();
    dst.hello(TAG, src.frame, 0);
    exchange(&src, &mut dst, 1);
    exchange(&src, &mut dst, 10);
    let mut rng = 7u32;
    let mut now = 10;
    let mut pending = std::collections::VecDeque::new();
    let mut observed = 0;
    for i in 0..50_000u32 {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let id = (rng % 30) as u8;
        let down = src.frame.held & (1 << id) == 0;
        let old = src.frame;
        src.update_id(id, down);
        pending.push_back((id, down));
        now += 1 + (rng % 17) as u64;
        if rng & 1 == 1 {
            dst.radio_history(src.frame, src.history);
        }
        if rng & 2 == 0 {
            exchange(&src, &mut dst, now);
        }
        if i % 3 == 2 {
            dst.radio_history(src.frame, src.history);
        }
        if rng & 4 == 0 {
            dst.radio(old);
        }
        while let Some(edge) = dst.pop() {
            assert_eq!(Some((edge.id, edge.down)), pending.pop_front());
            assert!(!edge.resync);
            observed += 1;
        }
    }
    dst.radio_history(src.frame, src.history);
    while let Some(edge) = dst.pop() {
        assert_eq!(Some((edge.id, edge.down)), pending.pop_front());
        observed += 1;
    }
    assert_eq!(observed, 50000);
    assert!(pending.is_empty());
}

#[test]
fn full_snapshot_repairs_last_release_and_slow_radio_never_blocks_source() {
    let mut src = Source::new();
    let mut dst = Router::new();
    dst.hello(TAG, src.frame, 0);
    dst.radio_history(src.update(0, 0, true), src.history);
    assert!(dst.pop().unwrap().down);
    src.update(0, 0, false); // last radio notification dropped
    dst.radio_history(src.frame, src.history); // refresh
    assert!(!dst.pop().unwrap().down);
    exchange(&src, &mut dst, 1);
    exchange(&src, &mut dst, 10);
    for n in 0..128 {
        src.update_id(30, n % 2 == 0);
        assert!(exchange(&src, &mut dst, 20 + n * 10));
        assert_eq!(dst.pop().unwrap().down, n % 2 == 0);
    }
    dst.radio_history(src.frame, src.history);
    assert!(dst.pop().is_none());
    dst.disable_wire(1500);
    assert!(!dst.active(1500));
    assert!(model::acknowledged(65535, 0));
    assert!(!model::acknowledged(0, 65535));
}

#[test]
fn cold_wire_replays_eight_edges_between_first_two_responses() {
    for start in [0, u16::MAX - 2] {
        let mut dst = Router::new();
        let mut src = Source::new();
        src.frame.seq = start;
        dst.discover(TAG, 1);
        assert!(!exchange(&src, &mut dst, 1));
        assert!(dst.pop().is_none());
        for id in [30, 1, 31, 2] {
            src.update_id(id, true);
            src.update_id(id, false);
        }
        assert!(exchange(&src, &mut dst, 12));
        dst.hello(TAG, src.frame, 13);
        dst.observe_radio(14, src.frame, src.history);
        for id in [30, 1, 31, 2] {
            for down in [true, false] {
                assert_eq!(
                    dst.pop(),
                    Some(model::Edge {
                        id,
                        down,
                        resync: false
                    })
                );
            }
        }
        assert!(dst.pop().is_none());
    }
}
#[test]
fn held_watchdog_refreshes_on_identical_images_not_stale_and_releases_once() {
    let mut dst = Router::new();
    let mut src = Source::new();
    dst.watch(true);
    dst.hello(TAG, src.frame, 0);
    assert_eq!(dst.expiry(), None);
    let stale = src.frame;
    dst.observe_radio(10, src.update_id(3, true), src.history);
    assert!(dst.pop().unwrap().down);
    for now in (80..=4000).step_by(80) {
        dst.tick(now);
        dst.observe_radio(now, src.frame, src.history);
        assert!(dst.pop().is_none());
    }
    dst.observe_radio(4100, stale, [255; 8]);
    dst.observe_radio(
        4200,
        Frame {
            seq: src.frame.seq,
            held: 0,
        },
        src.history,
    );
    assert_eq!(dst.expiry(), Some(4480));
    dst.tick(4479);
    assert!(dst.pop().is_none());
    dst.tick(4480);
    assert_eq!(
        dst.pop(),
        Some(model::Edge {
            id: 3,
            down: false,
            resync: true
        })
    );
    dst.tick(4900);
    assert!(dst.pop().is_none());
    dst.observe_radio(5100, src.frame, src.history);
    assert_eq!(
        dst.pop(),
        Some(model::Edge {
            id: 3,
            down: true,
            resync: true
        })
    );
    dst.observe_radio(5200, src.update_id(3, false), src.history);
    assert!(!dst.pop().unwrap().down);
    assert_eq!(dst.expiry(), None);
}
#[test]
fn wire_keeps_modifier_alive_after_radio_stalls_and_legacy_never_false_times_out() {
    let mut dst = Router::new();
    let mut src = Source::new();
    dst.hello(TAG, src.update_id(8, true), 0);
    assert!(dst.pop().unwrap().down);
    dst.tick(6000);
    assert!(dst.pop().is_none());
    dst.hello(TAG, src.frame, 6100);
    dst.watch(true);
    assert!(!exchange(&src, &mut dst, 6101));
    for now in (6120..=7000).step_by(20) {
        assert!(exchange(&src, &mut dst, now));
    }
    assert!(dst.pop().is_none());
    dst.tick(7100);
    assert!(!dst.pop().unwrap().down);
    assert!(dst.pop().is_none());
}
#[test]
fn radio_exactly_eight_lost_edges_with_sequence_rollover() {
    let mut dst = Router::new();
    let mut src = Source::new();
    src.frame.seq = 65534;
    dst.watch(true);
    dst.hello(TAG, src.frame, 0);
    for i in 0..8 {
        src.update_id(i, true);
    }
    dst.observe_radio(80, src.frame, src.history);
    for id in 0..8 {
        assert_eq!(
            dst.pop(),
            Some(model::Edge {
                id,
                down: true,
                resync: false
            })
        );
    }
    assert!(dst.pop().is_none());
}

#[test]
fn right_reboot_retires_stale_radio_only_after_coherent_discovery() {
    use model::WireOutcome::*;
    let mut dst = Router::new();
    let mut src = Source::new();
    let old = src.update_id(2, true);
    dst.watch(true);
    dst.hello(TAG, old, 0);
    assert!(dst.pop().unwrap().down);
    let mut right = Source::new();
    let reply = |dst: &mut Router, src: &Source, now: u64| {
        let q = codec::query(now as u16, 0, false);
        let (id, ack) = codec::read_query(&q, TAG + 1).unwrap();
        assert!(!ack);
        let packet = codec::reply(id, (src.frame.seq, src.frame.held, TAG + 1, src.history));
        let (seq, held, tag, history) = codec::read_reply(&packet, id, 0).unwrap();
        dst.discover(tag, now);
        dst.receive_wire(now, tag, Frame { seq, held }, history)
    };
    assert_eq!(reply(&mut dst, &right, 479), Rejected);
    assert!(dst.pop().is_none());
    assert_eq!(reply(&mut dst, &right, 480), Qualifying);
    assert!(!dst.pop().unwrap().down);
    assert_eq!(reply(&mut dst, &right, 580), Qualifying);
    assert!(dst.ble);
    right.frame.held = 8;
    assert_eq!(reply(&mut dst, &right, 581), Rejected);
    assert_eq!(dst.cookie, TAG);
    right.frame.held = 0;
    assert_eq!(reply(&mut dst, &right, 582), Qualifying);
    right.update_id(5, true);
    assert_eq!(reply(&mut dst, &right, 588), Accepted);
    assert_eq!(dst.cookie, TAG + 1);
    assert!(!dst.ble);
    assert!(dst.active(588));
    let event = dst.pop().unwrap();
    assert_eq!((event.id, event.down, event.resync), (5, true, false));
    dst.observe_radio(589, src.update_id(7, true), src.history);
    dst.disconnect(590);
    assert!(dst.pop().is_none());
    dst.hello(TAG + 1, right.frame, 591);
    assert!(dst.pop().is_none());
    dst.observe_radio(592, right.update_id(5, false), right.history);
    assert!(!dst.pop().unwrap().down);
    assert!(dst.pop().is_none());
}

#[test]
fn discovery_never_replaces_fresh_radio_and_legacy_peer() {
    use model::WireOutcome::*;
    for modern in [false, true] {
        let mut dst = Router::new();
        let image = Source::new();
        dst.watch(modern);
        dst.hello(TAG, image.frame, 0);
        let first = dst.receive_wire(1000, TAG + 1, image.frame, image.history);
        assert_eq!(first, if modern { Qualifying } else { Rejected });
        dst.observe_radio(1001, image.frame, image.history);
        assert_eq!(
            dst.receive_wire(1002, TAG + 1, image.frame, image.history),
            Rejected
        );
        assert!(dst.ble);
        assert_eq!(dst.cookie, TAG);
    }
}


#[test]
fn older_ble_start_cannot_repeat_an_acknowledged_tap_after_expiry() {
    for age in [99, 100, 101, 480, 4999] {
        for seq in [10, 65534] {
            let mut r = Router::new();
            let mut s = Source::new();
            s.frame.seq = seq;
            let old = s.frame;
            r.discover(TAG, 1);
            assert!(!exchange(&s, &mut r, 1));
            assert!(exchange(&s, &mut r, 2));
            s.update_id(5, true);
            s.update_id(5, false);
            assert!(exchange(&s, &mut r, 10));
            assert!(r.pop().unwrap().down);
            assert!(!r.pop().unwrap().down);
            r.hello(TAG, old, 10 + age);
            r.observe_radio(11 + age, s.frame, s.history);
            assert!(r.pop().is_none());
            r.observe_radio(12 + age, s.update_id(5, true), s.history);
            assert!(r.pop().unwrap().down);
            r.hello(TAG + 1, old, 13 + age);
            assert!(!r.pop().unwrap().down);
            assert!(r.pop().is_none());
        }
    }
}

#[test]
fn route_is_down_scoped_and_expires_after_two_seconds() {
    let now = u32::MAX as u64 - 100;
    let mut r = Router::new();
    let mut s = Source::new();
    r.hello(TAG, s.frame, now);
    r.observe_radio(now + 1, s.update_id(5, true), s.history);
    r.observe_radio(now + 2, s.update_id(5, false), s.history);
    r.observe_radio(now + 99, s.frame, s.history);
    assert_eq!(r.recent_route(now + 2000), 1);
    assert_eq!(r.recent_route(now + 2001), 0);
    r.observe_radio(now + 2100, s.update_id(5, true), s.history);
    assert_eq!(r.recent_route(now + 2101), 1);
    r.disconnect(now + 2102);
    assert_eq!(r.recent_route(now + 2102), 0);
    let mut r = Router::new();
    r.discover(TAG, now);
    assert!(!exchange(&s, &mut r, now));
    assert!(exchange(&s, &mut r, now+2));
    s.update_id(3, true);
    assert!(exchange(&s, &mut r, now+3));
    assert_eq!(r.recent_route(now+102), 2);
    assert_eq!(r.recent_route(now+103), 0);
}

#[test]
fn reconnect_wake_requires_same_peer_and_host_at_enqueue_and_dispatch() {
    let mut gate = model::WakeGate::new();
    assert!(!gate.observe(TAG, 1));
    assert!(gate.observe(TAG, 1));
    assert!(!gate.reserve(2));
    assert!(gate.reserve(1));
    assert!(!gate.reserve(1));
    assert!(!gate.consume(TAG, 3));
    assert!(!gate.observe(TAG, 3));
    assert!(!gate.observe(TAG + 1, 3));
    assert!(gate.observe(TAG + 1, 3));
    assert!(gate.reserve(3));
    gate.disconnect();
    assert!(!gate.consume(TAG + 1, 3));
    assert!(gate.reserve(3));
    assert!(gate.consume(TAG + 1, 3));
    assert!(!gate.consume(TAG + 1, 3));
}

#[test]
fn saturated_edge_queue_converges_on_the_last_absolute_state() {
    let mut r = Router::new();
    let mut s = Source::new();
    r.hello(TAG, s.frame, 0);
    for n in 0..65 {
        r.observe_radio(n+1, s.update_id(7, n%2==0), s.history);
    }
    let edge = r.pop().unwrap();
    assert_eq!((edge.id,edge.down,edge.resync),(7,true,true));
    assert!(r.pop().is_none());
    r.observe_radio(80,s.update_id(7,false),s.history);
    assert!(!r.pop().unwrap().down);
    assert!(r.pop().is_none());
}

#[test]
fn timed_second_edge_overflow_recovery_and_route_expiry() {
    let mut s = Source::new();
    let mut r = Router::new();
    r.hello(TAG, s.frame, 0);
    r.watch(true);
    s.update_at(2, true, 0);
    r.timed_radio(1, s.frame, model::timed_history(s.history, s.spans));
    assert!(r.pop().unwrap().down);
    s.update_at(2, false, 201);
    s.update_at(3, true, 205);
    r.timed_radio(205, s.frame, model::timed_history(s.history, s.spans));
    assert_eq!(r.pop_timed().unwrap().1, 202);
    assert_eq!(r.pop_timed().unwrap().1, 0);
    for n in 0..65 {
        s.update_at(3, n % 2 != 0, 206+n);
        r.timed_radio(206+n, s.frame, model::timed_history(s.history, s.spans));
    }
    let (release, span) = r.pop_timed().unwrap();
    assert!(release.resync && !release.down && span == 0);
    assert!(r.pop().is_none());
    for elapsed in [1999, 2000, 2001] {
        assert_eq!(model::route_fresh(u64::MAX-1000, elapsed-1001), elapsed < 2000);
    }
}

#[test]
fn late_heartbeat_uses_elapsed_source_time_and_does_not_cancel_long_holds() {
    for wire in [false, true] {
        let mut s = Source::new();
        let mut r = Router::new();
        r.hello(TAG, s.frame, 0);
        r.watch(true);
        assert!(!r.wire(1, TAG, s.frame, s.history));
        assert!(r.wire(2, TAG, s.frame, s.history));
        s.update_at(7, true, 44_000);
        r.timed_radio(5, s.frame, model::timed_history(s.history, s.timing(44_000)));
        assert!(r.pop().unwrap().down);
        for age in 0..=5000 {
            let at = age + 50;
            let packed = model::timed_history(s.history, s.timing(44_000 + age));
            if wire {
                assert!(r.timed_wire(at, TAG, s.frame, packed).accepted());
            } else {
                r.timed_radio(at, s.frame, packed);
            }
            assert_eq!(r.hold_ready(6,1,205,200), age >= 200);
            assert!(r.pop().is_none());
        }
        r.disconnect(5300);
        let (up, duration) = r.pop_timed().unwrap();
        assert!(up.resync && !up.down && duration == 0);
    }
}

#[test]
fn delayed_queue_cannot_borrow_a_newer_release_span() {
    let mut s = Source::new();
    let mut r = Router::new();
    r.hello(TAG, s.frame, 0);
    for n in 0..12 {
        s.update_at(7, n % 2 == 0, n*n);
        r.timed_radio(n*n, s.frame, model::timed_history(s.history, s.timing(n*n)));
    }
    for n in 0..12 {
        let (_, span) = r.pop_timed().unwrap();
        assert_eq!(span, if n < 4 || n % 2 == 0 { 0 } else { n*2 });
    }
}

#[test]
fn route_cutover_preserves_release_owner_and_wraps_only_with_live_input() {
    let mut s = Source::new();
    let mut r = Router::new();
    r.hello(TAG, s.frame, 0);
    for n in 1..=8194 {
        let id = (n % 32) as u8;
        r.radio(s.update_id(id, true));
        let (_, ticket) = r.publish_next().unwrap();
        assert_eq!(ticket, n & 4095);
        let blocked = matches!(n, 4095 | 4096 | 4097);
        if blocked { r.host_changed(); }
        assert_eq!(r.accept_press(id, ticket), !blocked);
        if n == 8192 { r.host_changed(); }
        r.radio(s.update_id(id, false));
        assert!(!r.publish_next().unwrap().0.down);
        assert_eq!(r.accept_release(id), if blocked { None } else { Some(n == 8192) });
    }
}

#[test]
fn full_right_fifo_cannot_recreate_old_down_on_new_host() {
    let mut s = Source::new();
    let mut r = Router::new();
    r.hello(TAG, s.frame, 0);
    r.radio(s.update_id(4, true));
    for n in 0..63 {
        r.radio(s.update_id(7, n % 2 == 0));
    }
    r.host_changed();
    r.radio(s.update_id(1, true));
    for id in [4, 7, 1] {
        let (snapshot, ticket) = r.publish_next().unwrap();
        assert_eq!(snapshot.id, id);
        assert!(snapshot.down && snapshot.resync);
        assert_eq!(r.accept_press(id, ticket), id == 1);
    }
    for id in [4, 7, 1] {
        r.radio(s.update_id(id, false));
        assert!(!r.publish_next().unwrap().0.down);
        assert_eq!(r.accept_release(id), if id == 1 { Some(false) } else { None });
    }
    r.radio(s.update_id(4, true));
    let (_, ticket) = r.publish_next().unwrap();
    assert!(r.accept_press(4, ticket));
}

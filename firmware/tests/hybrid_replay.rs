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
    assert_eq!(dst.wire_count, expected as u16);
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

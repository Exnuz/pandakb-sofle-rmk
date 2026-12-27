// SPDX-License-Identifier: MIT
#[path = "../src/wire_codec.rs"]
mod codec;
use codec::*;

#[test]
fn gap_frames_require_both_versioned_peers_and_exact_reply_tag() {
    let q = request_gap(query(8, 123, true), true, true);
    assert_eq!(read_query(&q, 123), Some((8, true)));
    assert!(read_query(&request_gap(query(8, 0, false), true, true), 123).is_none());
    let image = mark_gap(reply(8, SNAP), true, true);
    assert_eq!(read_gap(&image, 8, 123, true, true), Some(SNAP));
    assert!(read_image(&image, 8, 123, true).is_none());
    assert!(read_gap(&mark_timing(reply(8, SNAP), true), 8, 123, true, true).is_none());
}

const SNAP: Snapshot = (
    65535,
    0x3fff_ffff,
    123,
    [0, 29, 255, 255, 255, 255, 255, 255],
);

#[test]
fn ack_requires_recent_matching_send_even_across_wrap() {
    assert!(!confirms(None, 1, 123, 0));
    let last = Some((65535, 123));
    assert!(confirms(last, 0, 123, 78_000));
    assert!(!confirms(last, 0, 123, 78_001));
    assert!(!confirms(last, 0, 124, 9));
    assert!(!confirms(last, 1, 123, 9));
}

#[test]
fn roundtrip_and_ack() {
    for id in [0, 1, 123, 65535] {
        for ack in [false, true] {
            assert_eq!(read_query(&query(id, 123, ack), 123), Some((id, ack)));
        }
        assert_eq!(read_reply(&reply(id, SNAP), id, 123), Some(SNAP));
    }
}

#[test]
fn no_disconnected_or_unrelated_peer() {
    assert_eq!(read_query(&query(11, 0, true), 0), None);
    assert_eq!(read_query(&query(11, 123, false), 321), None);
    let response = reply(0, SNAP);
    assert_eq!(read_reply(&response, 65535, 123), None);
    assert_eq!(read_reply(&response, 0, 124), None);
    assert_eq!(read_reply(&reply(0, (0, 0, 0, [255; 8])), 0, 0), None);
}

#[test]
fn reject_every_single_bit_corruption() {
    for i in 0..QUERY * 8 {
        let mut frame = query(12, 123, true);
        frame[i / 8] ^= 1 << (i % 8);
        assert!(read_query(&frame, 123).is_none());
    }
    for i in 0..REPLY * 8 {
        let mut frame = reply(12, SNAP);
        frame[i / 8] ^= 1 << (i % 8);
        assert!(read_reply(&frame, 12, 123).is_none());
    }
}

#[test]
fn invalid_matrix_or_history_rejected_even_with_good_crc() {
    for snap in [
        (3, 3 << 30, 123, [255; 8]),
        (3, 0, 123, [1, 32, 4, 255, 255, 255, 255, 255]),
    ] {
        assert!(read_reply(&reply(5, snap), 5, 123).is_none());
    }
}

#[test]
fn fast_confirmation_and_bounded_retry_burst() {
    let mut link = Cadence::default();
    assert_eq!(link.finish(false, 0, false), 500);
    assert_eq!(link.finish(true, 0, false), 1);
    assert!(!link.ack(0));
    assert!(!link.ack(123));
    assert_eq!(link.finish(true, 123, false), 1);
    assert!(link.ack(123));
    assert!(!link.ack(999));
    assert_eq!(link.finish(false, 0, false), 1);
    assert!(!link.ack(123));
    assert_eq!(link.finish(false, 0, false), 1);
    assert_eq!(link.finish(false, 0, false), 500);
    assert_eq!(link.finish(true, 321, false), 1);
    assert!(link.ack(321));
}

#[test]
fn discovery_never_applies_unbound_control_or_ack() {
    assert_eq!(read_query(&query(7, 0, false), 123), Some((7, false)));
    assert_eq!(read_reply(&reply(7, SNAP), 7, 0), Some(SNAP));
    assert!(read_query(&query(7, 0, true), 123).is_none());
    assert!(read_query(&long_query(7, 0, false, [4; CONTROL]), 123).is_none());
    assert!(read_reply(&long_reply(7, SNAP, [5; CONTROL]), 7, 0).is_none());
    assert!(!extended(0, false));
    assert!(!extended(0, true));
    assert_eq!(EMPTY, [255; 32]);
    assert!(extended(123, false));
    assert!(!extended(123, true));
}
#[test]
fn fixed_width_payload_crc_covers_both_directions_and_encoder_markers() {
    let payload = core::array::from_fn(|i| (i * 7) as u8);
    for marker in [30u8, 31] {
        let snap = (44, 1 << marker, 2, [marker, 14, marker, 3, 6, 9, 12, 15]);
        let a = long_query(78, 2, true, payload);
        let b = long_reply(78, snap, payload);
        assert!(is_long(LONG_PULSE));
        assert!(!is_long(SHORT_PULSE));
        assert_eq!(read_query(&a, 2), Some((78, true)));
        assert_eq!(read_reply(&b, 78, 2), Some(snap));
        assert_eq!(a[6..6 + CONTROL], payload);
        assert_eq!(b[19..19 + CONTROL], payload);
        let short: [u8; QUERY] = a[..QUERY].try_into().unwrap();
        assert_eq!(read_query(&short, 2), None);
        for i in 0..a.len() * 8 {
            let mut f = a;
            f[i / 8] ^= 1 << (i % 8);
            assert!(read_query(&f, 2).is_none());
        }
        for i in 0..b.len() * 8 {
            let mut f = b;
            f[i / 8] ^= 1 << (i % 8);
            assert!(read_reply(&f, 78, 2).is_none());
        }
    }
}
#[test]
fn slot_accounts_for_full_reply_and_rejects_late_tx() {
    for (q, r) in [(QUERY, REPLY), (LONG_QUERY, LONG_REPLY)] {
        let earliest_left_finish = TURN_US + duration(q) + duration(r) + TURN_US / 2 + RX_MARGIN_US;
        for delay in (0..=12000).step_by(50) {
            let start = 2 * TURN_US + duration(q) + delay;
            if can_answer(q, start) {
                // Even with a 1 ms timestamp skew, leave end-of-frame headroom.
                assert!(start + 1000 + duration(r) < earliest_left_finish);
            }
            if delay > 3000 {
                assert!(!can_answer(q, start));
            }
        }
        assert!(can_answer(q, 2 * TURN_US + duration(q) + 250));
    }
}
#[test]
fn adaptive_idle_and_recovery() {
    let mut c = Cadence::default();
    for _ in 0..3 {
        assert_eq!(c.finish(false, 0, true), 500);
    }
    assert_eq!(c.finish(false, 0, true), 2000);
    assert_eq!(c.finish(true, 0, true), 1);
    assert_eq!(c.finish(true, 3, true), 23);
    assert!(c.ack(3));
    for _ in 0..3 {
        assert_eq!(c.finish(false, 0, false), 1);
        assert_eq!(c.finish(true, 3, false), 1);
    }
    assert_eq!(c.finish(false, 0, false), 750);
    assert!(c.degraded());
    assert!(!c.ack(3));
    assert_eq!(c.finish(true, 0, false), 1);
    assert!(!c.degraded());
}

#[test]
fn compact_input_never_starved_by_busy_control_and_idle_feedback_is_bounded() {
    for (policy, period) in [(0, 80), (1, 40), (2, 150)] {
        assert!(!control_slot(0, false, true, false, 600, policy));
        assert!(!control_slot(1, true, true, false, 600, policy));
        assert!(!control_slot(1, false, false, false, period - 1, policy));
        assert!(control_slot(1, false, false, false, period, policy));
        assert!(control_slot(1, false, true, false, 0, policy));
        assert!(!control_slot(1, false, true, true, period + 100, policy));
    }
    assert_eq!(delay_ms(1, false, 0), 1);
    assert_eq!(delay_ms(23, true, 1), 4);
    assert_eq!(delay_ms(1, false, 2), 3);
    assert_eq!(delay_ms(23, true, 2), 32);
    assert_eq!(delay_ms(2000, true, 2), 4000);
    assert_eq!(delay_ms(750, true, 2), 750);
    assert!(duration(QUERY + REPLY) < duration(LONG_QUERY + LONG_REPLY));
    assert!(duration(LONG_QUERY + LONG_REPLY) + LONG_PULSE + TURN_US * 2 + 32_000 < 78_000);
}
#[test]
fn cable_diagnostics_distinguish_absence_fault_loss_and_recovery() {
    let mut state = WireState::default();
    assert!(!state.known());
    assert_eq!(state.status(0, 1, false), 0);
    assert_eq!(state.status(1, 0, false), 1);
    assert_eq!(state.status(10, 0, true), 2);
    assert!(state.known());
    assert_eq!(state.status(20, 1, false), 2);
    assert_eq!(state.status(31, 2, false), 4);
    assert_eq!(state.status(110, 1, false), 3);
    assert_eq!(state.status(204, 0, true), 2);
    assert_eq!(state.status(213, 3, false), 6);
}

#[test]
fn timed_query_and_reply_never_cross_legacy_or_discovery() {
    assert!(read_query(&request_timing(query(5, 0, false), true), 123).is_none());
    let q = request_timing(long_query(5, 123, true, EMPTY), true);
    assert_eq!(read_query(&q, 123), Some((5, true)));
    assert_eq!(q[1], 7);
    let legacy = long_reply(5, SNAP, EMPTY);
    let timed = mark_timing(legacy, true);
    assert_eq!(read_image(&timed, 5, 123, true), Some(SNAP));
    assert!(read_image(&legacy, 5, 123, true).is_none());
    assert!(read_reply(&timed, 5, 123).is_none());
    for i in 0..LONG_REPLY * 8 {
        let mut frame = timed;
        frame[i / 8] ^= 1 << (i % 8);
        assert!(read_image(&frame, 5, 123, true).is_none());
    }
}

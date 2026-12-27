// SPDX-License-Identifier: MIT
#[path = "../src/wire_codec.rs"]
mod codec;
use codec::*;

const SNAP: Snapshot = (65535, 0x3fff_ffff, 123, [0, 29, 255]);

#[test]
fn ack_requires_recent_matching_send_even_across_wrap() {
    assert!(!confirms(None, 1, 123, 0));
    let last = Some((65535, 123));
    assert!(confirms(last, 0, 123, 32_000));
    assert!(!confirms(last, 0, 123, 32_001));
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
    assert_eq!(read_reply(&reply(0, (0, 0, 0, [255; 3])), 0, 0), None);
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
        (3, 1 << 30, 123, [255; 3]),
        (3, 1 << 31, 123, [255; 3]),
        (3, 0, 123, [1, 30, 4]),
    ] {
        assert!(read_reply(&reply(5, snap), 5, 123).is_none());
    }
}

#[test]
fn fast_confirmation_and_bounded_retry_burst() {
    let mut link = Cadence::default();
    assert_eq!(link.finish(false, 0), 500);
    assert_eq!(link.finish(true, 0), 1);
    assert!(!link.ack(0));
    assert!(!link.ack(123));
    assert_eq!(link.finish(true, 123), 1);
    assert!(link.ack(123));
    assert!(!link.ack(999));
    assert_eq!(link.finish(false, 0), 1);
    assert!(!link.ack(123));
    assert_eq!(link.finish(false, 0), 1);
    assert_eq!(link.finish(false, 0), 500);
    assert_eq!(link.finish(true, 321), 1);
    assert!(link.ack(321));
}

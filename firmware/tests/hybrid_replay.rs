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
    let mut expected = 0u16;
    for i in 0..70000u32 {
        let id = ((i / 2) % 30) as u8;
        let down = i % 2 == 0;
        let before = src.frame;
        let current = src.update(id / 6, id % 6, down);
        t += 9;
        if i % 701 == 0 {
            t += 85;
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
    assert!(expected > 10000);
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

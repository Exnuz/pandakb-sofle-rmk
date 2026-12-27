//! Exercise production Vial decoding + Morse, then feed the host action
//! sink into the same slot ownership and counting logic as a direct key.
use super::*;
use core::sync::atomic::AtomicU16;
#[path = "../../rmk-ui-core/rmk/src/panda_wpm.rs"]
mod wpm;

#[test]
fn vial_tap_counts_once_and_a_shortcut_hold_does_not_count() {
    let mut owners = [None; 6];
    let mut codes = [HidKeyCode::No; 6];
    let mut pending = None;
    let ui = AtomicU16::new(0);
    let mapping = map(13, 0x7e10); // J / menu
    for (row, start, span) in [(7, 0, 60), (2, 300, 240)] {
        clock(start);
        let mut k = keyboard::Keyboard::new(&mapping);
        let key = KeyAction::Morse(0);
        let down = event::KeyboardEvent::key(row, 2, true);
        let up = event::KeyboardEvent::key(row, 2, false);
        run(k.process_key_action_morse(&key, down, Instant::now()));
        clock(start + span);
        run(k.process_key_action_morse(&key, up, Instant::now()));
        let action = if span < 200 { action(13) } else { action(0x7e10) };
        assert_eq!(k.output, [(action, true), (action, false)]);
        for (a, pressed) in k.output {
            if let Action::Key(KeyCode::Hid(code)) = a {
                if pressed {
                    wpm::register(&mut owners, &mut codes, down, code, |e| e.pos, true, &mut pending).unwrap();
                    let raw = codes.map(|h| h as u8);
                    assert_eq!(wpm::record_report(&mut pending, &raw, 0, 0, false, start + span, 0), Some(13));
                } else {
                    let i = ownership::release_slot(&owners, &codes, up, code).unwrap();
                    owners[i] = None;
                    codes[i] = HidKeyCode::No;
                }
            }
        }
        assert_eq!(wpm::sample_ui(start + 250, 0, 2, &ui), 6);
        assert!(owners.iter().all(Option::is_none));
    }
}

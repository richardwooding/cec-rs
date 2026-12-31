mod common;

use cec_playback::{Event, Key, Opcode, Options};
use common::{drain, frame, new_test_device};

#[test]
fn key_display() {
    for (k, want) in [
        (Key::Select, "Select"),
        (Key::RootMenu, "RootMenu"),
        (Key::Back, "Back"),
        (Key::Digit7, "7"),
        (Key::ThreeDMode, "3DMode"),
        (Key::from(0xee), "Key(0xee)"),
    ] {
        assert_eq!(k.to_string(), want, "{k:?}");
    }
}

#[test]
fn key_codes_round_trip() {
    for code in 0..=u8::MAX {
        let k = Key::from_code(code);
        assert_eq!(k.code(), code);
        assert_eq!(k.name().is_some(), !matches!(k, Key::Other(_)));
    }
    assert_eq!(Key::from(0x91), Key::Back);
    assert_eq!(Key::Other(0x01), Key::Up, "Other compares by code");
}

#[test]
fn unknown_keys_still_arrive() {
    let (d, _, ev) = new_test_device(Options::default());
    d.handle(&frame(&[0x04, Opcode::UserControlPressed.code(), 0xee]));
    d.handle(&frame(&[0x04, Opcode::UserControlReleased.code()]));
    let got = drain(&ev);
    assert_eq!(
        got,
        [
            Event::Connected,
            Event::Key {
                key: Key::Other(0xee),
                pressed: true
            },
            Event::Key {
                key: Key::Other(0xee),
                pressed: false
            },
        ]
    );
}

#[test]
fn key_all_lists_every_named_key_in_code_order() {
    let named: Vec<Key> = (0..=u8::MAX)
        .map(Key::from_code)
        .filter(|k| k.name().is_some())
        .collect();
    assert_eq!(Key::ALL, named.as_slice());
    assert!(Key::ALL.windows(2).all(|w| w[0].code() < w[1].code()));
    assert!(!Key::ALL.iter().any(|k| matches!(k, Key::Other(_))));
    assert_eq!(Key::ALL.first(), Some(&Key::Select));
    assert_eq!(Key::ALL.last(), Some(&Key::Back));
}

#[test]
fn key_names() {
    assert_eq!(Key::Digit7.name(), Some("7"));
    assert_eq!(Key::Epg.name(), Some("EPG"));
    assert_eq!(Key::Other(0xee).name(), None);
    assert_eq!(Key::Other(0x44).name(), Some("Play"), "named code as Other");
    for k in Key::ALL {
        assert_eq!(k.name(), Some(k.to_string().as_str()));
    }
}

#[test]
fn opcode_all_lists_every_named_opcode_in_code_order() {
    let named: Vec<Opcode> = (0..=u8::MAX)
        .map(Opcode::from_code)
        .filter(|o| o.name().is_some())
        .collect();
    assert_eq!(Opcode::ALL, named.as_slice());
}

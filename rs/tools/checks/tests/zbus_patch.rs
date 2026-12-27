//! The patched `zbus` (`vendor/README.md`, RUSTSEC-2026-0724) is the one in the build, and does what
//! the D-Bus specification asks: a header field or a flag it does not know is ignored. The crates.io
//! copy fails here, and its connection to the bus ends at such a message.

use std::collections::HashMap;

use zbus::Message;
use zbus::zvariant::serialized::{Context, Data};
use zbus::zvariant::{LE, Value, to_bytes};

/// The bytes before the header's fields: the fixed part and the fields' length.
const FIXED: usize = 16;

/// A signal with `flags` and one more header field, of `code`, whose value is encoded `value` (its
/// signature first) and starts on a 4-byte boundary.
fn signal(flags: u8, code: u8, value: &[u8]) -> Vec<u8> {
    let message = Message::signal("/a/path", "eu.zonus.Test", "Changed")
        .unwrap()
        .build(&("a body", 7u32))
        .unwrap();
    let bytes = message.data().to_vec();
    assert_eq!(bytes[0], b'l', "the tests run on little-endian machines");
    let fields = u32::from_le_bytes(bytes[12..FIXED].try_into().unwrap()) as usize;
    let end = FIXED + fields;
    let mut out = bytes[..end].to_vec();
    out.resize(out.len().next_multiple_of(8), 0);
    out.push(code);
    out.extend_from_slice(value);
    let fields = (out.len() - FIXED) as u32;
    out[12..FIXED].copy_from_slice(&fields.to_le_bytes());
    out[2] = flags;
    out.resize(out.len().next_multiple_of(8), 0);
    out.extend_from_slice(&bytes[end.next_multiple_of(8)..]);
    out
}

fn read(bytes: Vec<u8>) -> zbus::Result<Message> {
    // SAFETY: the bytes are a message built above; what it holds is checked by the tests.
    unsafe { Message::from_bytes(Data::new(bytes, Context::new_dbus(LE, 0))) }
}

fn assert_whole(message: &Message, what: &str) {
    let header = message.header();
    assert_eq!(header.path().unwrap().as_str(), "/a/path", "{what}");
    assert_eq!(header.member().unwrap().as_str(), "Changed", "{what}");
    let body = message.body();
    let (text, number): (&str, u32) = body.deserialize().unwrap();
    assert_eq!((text, number), ("a body", 7), "{what}");
}

#[test]
fn a_header_field_with_an_unknown_code_is_ignored() {
    // A value encoded at 1 byte into an 8-byte block, where a field's value lies.
    let encoded = |v: Value| to_bytes(Context::new_dbus(LE, 1), &v).unwrap().to_vec();
    let values = [
        ("a number", encoded(Value::from(5u32))),
        ("a string", encoded(Value::from("more"))),
        ("an array", encoded(Value::from(vec![1u64, 2, 3]))),
        ("a structure", encoded(Value::from((1u8, "in", 2.5f64)))),
        (
            "a dictionary",
            encoded(Value::from(HashMap::from([("k", Value::from(4u8))]))),
        ),
        (
            "a variant",
            encoded(Value::Value(Box::new(Value::from("x")))),
        ),
        // The handle of a file descriptor that did not come with the message.
        #[cfg(unix)]
        ("a handle", vec![1, b'h', 0, 0, 0, 0, 0]),
        #[cfg(unix)]
        ("a list of handles", {
            let mut v = vec![2, b'a', b'h', 0, 0, 0, 0];
            v.extend([8, 0, 0, 0, 3, 0, 0, 0, 9, 0, 0, 0]);
            v
        }),
    ];
    for (what, value) in &values {
        for code in [10, 255] {
            let message = read(signal(0, code, value))
                .unwrap_or_else(|e| panic!("{what} in a field of code {code}: {e}"));
            assert_whole(&message, what);
        }
    }
}

#[test]
fn an_unknown_flag_is_ignored_and_a_known_one_kept() {
    let message = read(signal(0x81, 10, &[1, b'y', 0, 1])).expect("a flag of 0x80");
    assert_whole(&message, "a flag");
    let flags = message.primary_header().flags();
    assert_eq!(flags.bits(), 0x01, "NoReplyExpected alone");
}

#[test]
fn the_code_0_is_still_an_error() {
    assert!(read(signal(0, 0, &[1, b'y', 0, 1])).is_err());
}

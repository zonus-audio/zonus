//! Base64 text for binary data: the standard alphabet of RFC 4648, section 4, with padding and
//! without line breaks.
//!
//! The decoder is strict: it accepts exactly the texts the encoder writes, so each byte string has
//! one text only (RFC 4648, sections 3.2, 3.3 and 3.5).

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const PAD: u8 = b'=';

/// Marks a byte outside the alphabet; no 6-bit value has its high bits.
const INVALID: u8 = 0xFF;

/// The 6-bit value of each byte, or `INVALID`.
const VALUES: [u8; 256] = {
    let mut values = [INVALID; 256];
    let mut i = 0;
    while i < ALPHABET.len() {
        values[ALPHABET[i] as usize] = i as u8;
        i += 1;
    }
    values
};

/// Encodes `bytes` as padded base64 on one line.
pub fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut groups = bytes.chunks_exact(3);
    for group in &mut groups {
        let [a, b, c] = [group[0], group[1], group[2]];
        text.push(symbol(a >> 2));
        text.push(symbol(a << 4 | b >> 4));
        text.push(symbol(b << 2 | c >> 6));
        text.push(symbol(c));
    }
    match *groups.remainder() {
        [a] => {
            text.push(symbol(a >> 2));
            text.push(symbol(a << 4));
            text.push_str("==");
        }
        [a, b] => {
            text.push(symbol(a >> 2));
            text.push(symbol(a << 4 | b >> 4));
            text.push(symbol(b << 2));
            text.push('=');
        }
        _ => {}
    }
    text
}

/// Decodes padded base64. `None` for a length that is not a multiple of 4, a character outside the
/// alphabet (white space included), misplaced padding, or unused bits that are not zero.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    // Any `=` left in `symbols` is misplaced, and fails the lookup below.
    let symbols = match text {
        [rest @ .., PAD, PAD] | [rest @ .., PAD] => rest,
        _ => text,
    };
    let mut bytes = Vec::with_capacity(symbols.len() / 4 * 3 + 2);
    let mut groups = symbols.chunks_exact(4);
    for group in &mut groups {
        let [a, b, c, d] = [
            value(group[0]),
            value(group[1]),
            value(group[2]),
            value(group[3]),
        ];
        if (a | b | c | d) > 63 {
            return None;
        }
        bytes.extend_from_slice(&[a << 2 | b >> 4, b << 4 | c >> 2, c << 6 | d]);
    }
    match *groups.remainder() {
        [] => {}
        [a, b] => {
            let [a, b] = [value(a), value(b)];
            if (a | b) > 63 || b & 0x0F != 0 {
                return None;
            }
            bytes.push(a << 2 | b >> 4);
        }
        [a, b, c] => {
            let [a, b, c] = [value(a), value(b), value(c)];
            if (a | b | c) > 63 || c & 0x03 != 0 {
                return None;
            }
            bytes.extend_from_slice(&[a << 2 | b >> 4, b << 4 | c >> 2]);
        }
        _ => return None,
    }
    Some(bytes)
}

/// The character of the low 6 bits.
fn symbol(bits: u8) -> char {
    char::from(ALPHABET[usize::from(bits & 0x3F)])
}

fn value(symbol: u8) -> u8 {
    VALUES[usize::from(symbol)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn refused(texts: &[&str]) {
        for text in texts {
            assert_eq!(decode(text), None, "{text:?}");
        }
    }

    #[test]
    fn rfc_4648_section_10_vectors() {
        for (plain, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(plain.as_bytes()), text);
            assert_eq!(decode(text).as_deref(), Some(plain.as_bytes()));
        }
    }

    #[test]
    fn whole_alphabet_in_order() {
        let text = std::str::from_utf8(ALPHABET).unwrap();
        let bytes = decode(text).unwrap();
        assert_eq!(bytes[..3], [0x00, 0x10, 0x83]);
        assert_eq!(bytes[45..], [0xF3, 0xDF, 0xBF]);
        assert_eq!(encode(&bytes), text);
    }

    #[test]
    fn round_trip_of_every_byte_value_at_each_length() {
        for len in 0..=300 {
            for first in 0..=255u8 {
                let bytes: Vec<u8> = (0..len).map(|i| first.wrapping_add(i as u8)).collect();
                let text = encode(&bytes);
                assert_eq!(text.len(), bytes.len().div_ceil(3) * 4);
                assert_eq!(decode(&text), Some(bytes));
            }
        }
    }

    #[test]
    fn refuses_a_length_that_is_not_a_multiple_of_four() {
        refused(&["Z", "Zg", "Zg=", "Zm9", "Zm9vY", "Zm9vYg", "Zm9vYg="]);
    }

    #[test]
    fn refuses_characters_outside_the_alphabet() {
        refused(&[
            "Zm9-", "Zm9_", "Z.9v", "*m9v", "Zm\09", "Zmé", "Z-==", "Zm-=",
        ]);
        refused(&[
            " Zm9",
            "Zm9 ",
            "Zm 9",
            "Zm9\n",
            "Zm9v\r\n\r\n",
            "Zm9v\nYg=",
            "\t\t\t\t",
        ]);
        for byte in (0..=127u8).filter(|byte| !ALPHABET.contains(byte)) {
            for at in 0..4 {
                let mut text = *b"AAAAAAAA";
                text[at] = byte;
                refused(&[std::str::from_utf8(&text).unwrap()]);
            }
        }
    }

    #[test]
    fn refuses_misplaced_or_excess_padding() {
        refused(&["====", "Z===", "=", "==", "Zm9v====", "Zm9vZ==="]);
        refused(&[
            "=m9v", "Z=9v", "Zm=v", "Z=g=", "=Zg=", "Zg==Zm9v", "Zm8=Zm9v",
        ]);
    }

    #[test]
    fn refuses_unused_bits_that_are_not_zero() {
        refused(&["Zh==", "Zk==", "Zo==", "Zv==", "Zm9=", "Zm+=", "Zm9vYh=="]);
    }
}

//! The pairing code as a link. Scanners, Google's among them, pass over a code
//! that holds plain bytes; a link they open, and on the phone it opens Lintel.

pub const SCHEME: &str = "lintel://";
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// `lintel://` and the payload in base32 without padding (RFC 4648).
pub fn pairing_link(payload: &[u8]) -> String {
    let mut out = String::with_capacity(SCHEME.len() + payload.len().div_ceil(5) * 8);
    out.push_str(SCHEME);
    let (mut held, mut bits) = (0u32, 0);
    let mut push = |value: u32| out.push(char::from(ALPHABET[value as usize & 31]));
    for &byte in payload {
        (held, bits) = ((held << 8 | u32::from(byte)) & 0xFFFF, bits + 8);
        while bits >= 5 {
            bits -= 5;
            push(held >> bits);
        }
    }
    if bits > 0 { push(held << (5 - bits)); }
    out
}

#[test]
fn the_link_is_plain_base32() {
    for (raw, text) in [("", ""), ("f", "MY"), ("fo", "MZXQ"), ("foo", "MZXW6"), ("foob", "MZXW6YQ"), ("fooba", "MZXW6YTB"), ("foobar", "MZXW6YTBOI")] {
        assert_eq!(pairing_link(raw.as_bytes()), format!("lintel://{text}"));
    }
}

/// With a network in it the code is as fine as before: a camera is no worse off.
#[test]
fn the_longest_code_stays_coarse() {
    use super::{Part, encode};
    let link = pairing_link(&[0xA5; 109]);
    let (size, _) = encode(&[Part::Bytes(b"lintel://"), Part::Plain(&link.as_bytes()[9..])]).unwrap();
    assert!(size <= 45, "{size}");
}

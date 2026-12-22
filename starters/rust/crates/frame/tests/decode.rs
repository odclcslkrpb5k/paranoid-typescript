//! What the decoder accepts and refuses, and what holds for any input at all (TS-16).

use frame::{Error, MAX_LEN, decode, encode};
use proptest::prelude::*;

#[test]
fn a_message_is_taken_off_the_front() {
    assert_eq!(decode(b"\x00\x02hi\x00"), Ok(("hi", &b"\x00"[..])));
}

#[test]
fn a_message_cut_short_is_refused() {
    for bytes in [&b""[..], b"\x00", b"\x00\x02h"] {
        assert_eq!(decode(bytes), Err(Error::Short));
    }
}

#[test]
fn the_limit_holds_at_its_boundary() {
    let longest = "a".repeat(MAX_LEN);
    let bytes = encode(&longest);
    assert_eq!(bytes.as_deref().map(decode), Ok(Ok((longest.as_str(), &[][..]))));
    assert_eq!(encode(&"a".repeat(MAX_LEN + 1)), Err(Error::TooLong));
    let mut past = u16::try_from(MAX_LEN + 1).map(u16::to_be_bytes).unwrap_or_default().to_vec();
    past.resize(2 * MAX_LEN, b'a');
    assert_eq!(decode(&past), Err(Error::TooLong));
}

#[test]
fn text_that_is_not_utf8_is_refused() {
    assert_eq!(decode(b"\x00\x01\xff"), Err(Error::NotText));
}

/// A message, one byte of it changed or not, and what follows it. Bytes drawn at random are almost
/// never a message, and a property that only they are held to holds of nothing.
fn nearly_a_message() -> impl Strategy<Value = Vec<u8>> {
    let tail = prop::collection::vec(any::<u8>(), 0..8);
    (".{0,20}", tail, any::<prop::sample::Index>(), prop::option::of(any::<u8>())).prop_map(
        |(text, tail, index, change)| {
            let mut bytes = encode(&text).unwrap_or_default();
            let at = index.index(bytes.len());
            if let (Some(change), Some(byte)) = (change, bytes.get_mut(at)) {
                *byte = change;
            }
            [bytes, tail].concat()
        },
    )
}

proptest! {
    #[test]
    fn what_decodes_encodes_back_to_the_bytes_it_came_from(bytes in nearly_a_message()) {
        if let Ok((text, rest)) = decode(&bytes) {
            let mut again = encode(text)?;
            again.extend_from_slice(rest);
            prop_assert_eq!(again, bytes);
        }
    }

    #[test]
    fn what_encodes_decodes_to_the_same_text(text in ".{0,300}") {
        let bytes = encode(&text)?;
        prop_assert_eq!(decode(&bytes), Ok((text.as_str(), &[][..])));
    }
}

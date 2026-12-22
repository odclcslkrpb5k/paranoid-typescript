//! The example decoder: a message is a two-byte big-endian length, then that many bytes of UTF-8.
//! It reads nothing but its argument (CD-10).

use std::fmt;

/// The longest message accepted, in bytes. A limit of our own, far below what the length field can
/// say, so that one message cannot ask for much memory.
pub const MAX_LEN: usize = 4096;

/// Why bytes are not a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// They end before the message does.
    Short,
    /// The length is past [`MAX_LEN`].
    TooLong,
    /// The text is not UTF-8.
    NotText,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Short => "the message is cut short",
            Self::TooLong => "the message is too long",
            Self::NotText => "the message is not UTF-8",
        })
    }
}

impl std::error::Error for Error {}

/// Takes one message off the front of `bytes`, and returns it with what follows it.
///
/// # Errors
///
/// When the bytes do not begin with a whole message.
pub fn decode(bytes: &[u8]) -> Result<(&str, &[u8]), Error> {
    let (header, rest) = bytes.split_first_chunk().ok_or(Error::Short)?;
    let len = usize::from(u16::from_be_bytes(*header));
    if len > MAX_LEN {
        return Err(Error::TooLong);
    }
    let (text, rest) = rest.split_at_checked(len).ok_or(Error::Short)?;
    let text = str::from_utf8(text).map_err(|_invalid| Error::NotText)?;
    Ok((text, rest))
}

/// The bytes that [`decode`] reads as `text`.
///
/// # Errors
///
/// When the text is past [`MAX_LEN`].
pub fn encode(text: &str) -> Result<Vec<u8>, Error> {
    let len = u16::try_from(text.len()).map_err(|_too_large| Error::TooLong)?;
    if usize::from(len) > MAX_LEN {
        return Err(Error::TooLong);
    }
    let mut bytes = len.to_be_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    Ok(bytes)
}

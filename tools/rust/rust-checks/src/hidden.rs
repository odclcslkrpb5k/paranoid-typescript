//! CD-7: a hidden character stands in a file only as an escape.

/// No-break and zero-width characters, the soft hyphen, directional marks and embeddings (the
/// "Trojan Source" set), line and paragraph separators, invisible operators, the byte-order mark,
/// and the variation selectors and tag characters, which can carry a whole sentence past a reader
/// to an agent. The control characters are not listed: `char::is_control` knows them.
const HIDDEN: [(u32, u32); 14] = [
    (0x00a0, 0x00a0),
    (0x00ad, 0x00ad),
    (0x061c, 0x061c),
    (0x180b, 0x180f),
    (0x200b, 0x200f),
    (0x2028, 0x202f),
    (0x2060, 0x206f),
    (0xfe00, 0xfe0f),
    (0xfeff, 0xfeff),
    (0xe0000, 0xe007f),
    (0xe0100, 0xe01ef),
    // The Hangul fillers, which are letters to a compiler and blank to a reader.
    (0x115f, 0x1160),
    (0x3164, 0x3164),
    (0xffa0, 0xffa0),
];

/// What one file has to say: hidden characters by line, or that it cannot be judged.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Finding {
    Character { line: usize, code: u32 },
    NotUtf8,
}

/// Whether a file that is named as binary is so: it holds a NUL and is not UTF-8. Either alone can be
/// true of source code that some compiler or shell still accepts.
pub(crate) fn is_binary(bytes: &[u8]) -> bool {
    bytes.contains(&0) && str::from_utf8(bytes).is_err()
}

/// Judges a file's bytes. None is taken for binary and passed over: any sign of that, such as a NUL,
/// can be put in a source file, where compilers accept it in a comment. Only the first NUL is a
/// finding, since an image that is UTF-8 by chance holds hundreds.
pub(crate) fn find(bytes: &[u8]) -> Vec<Finding> {
    let Ok(text) = str::from_utf8(bytes) else { return vec![Finding::NotUtf8] };
    let mut findings = Vec::new();
    let mut line = 1_usize;
    let mut nul_seen = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let is_hidden = match c {
            '\n' => {
                line = line.saturating_add(1);
                false
            }
            '\t' => false,
            '\0' => !std::mem::replace(&mut nul_seen, true),
            // Alone, it sends a terminal back to write over the line's beginning.
            '\r' => chars.peek() != Some(&'\n'),
            _ => {
                let code = u32::from(c);
                c.is_control()
                    || HIDDEN.iter().any(|(first, last)| (*first..=*last).contains(&code))
            }
        };
        if is_hidden {
            findings.push(Finding::Character { line, code: u32::from(c) });
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_of_every_range_are_found_and_nothing_beside_them() {
        let is_hidden = |code: u32| {
            let c = char::from_u32(code).unwrap();
            !find(c.to_string().as_bytes()).is_empty()
        };
        let ends = "0 8 b c d e 1f 7f 9f a0 ad 61c 180b 180f 200b 200f 2028 202f 2060 206f fe00 fe0f feff e0000 e007f \
                    e0100 e01ef 115f 1160 3164 ffa0";
        let beside = "9 a 20 7e a1 ac ae 61b 61d 180a 1810 200a 2010 2027 2030 205f 2070 fdff fe10 fefe \
                      ff00 dffff e0080 e00ff e01f0 115e 1161 3163 3165 ff9f ffa1";
        for (list, expected) in [(ends, true), (beside, false)] {
            for code in list.split_whitespace() {
                let code_point = u32::from_str_radix(code, 16).unwrap();
                assert_eq!(is_hidden(code_point), expected, "{code}");
            }
        }
    }

    #[test]
    fn a_file_is_judged_by_line_whatever_else_it_holds() {
        let found = |line, code| Finding::Character { line, code };
        assert_eq!(find("a\n\u{a0}b\n".as_bytes()), [found(2, 0xa0)]);
        assert_eq!(find("\0\n\u{a0}\0".as_bytes()), [found(1, 0), found(2, 0xa0)]);
        assert_eq!(find(b"a\r\nb\rc\r\n"), [found(2, 0xd)]);
        assert_eq!(find(b"a\xff\0"), [Finding::NotUtf8]);
    }
}

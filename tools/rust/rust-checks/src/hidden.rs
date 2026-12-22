//! CD-7: a hidden character stands in a file only as an escape.

/// No-break and zero-width characters, the soft hyphen, directional marks and embeddings (the
/// "Trojan Source" set), line and paragraph separators, invisible operators, the byte-order mark,
/// and the variation selectors and tag characters, which can carry a whole sentence past a reader
/// to an agent.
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

/// Judges a file's bytes. One that holds a NUL is binary, and has nothing for a reader to miss.
pub(crate) fn find(bytes: &[u8]) -> Vec<Finding> {
    if bytes.contains(&0) {
        return Vec::new();
    }
    let Ok(text) = str::from_utf8(bytes) else { return vec![Finding::NotUtf8] };
    let mut findings = Vec::new();
    for (line, text) in (1..).zip(text.split('\n')) {
        for code in text.chars().map(u32::from) {
            if HIDDEN.iter().any(|(first, last)| (*first..=*last).contains(&code)) {
                findings.push(Finding::Character { line, code });
            }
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
        let ends = "a0 ad 61c 180b 180f 200b 200f 2028 202f 2060 206f fe00 fe0f feff e0000 e007f \
                    e0100 e01ef 115f 1160 3164 ffa0";
        let beside = "9f a1 ac ae 61b 61d 180a 1810 200a 2010 2027 2030 205f 2070 fdff fe10 fefe \
                      ff00 dffff e0080 e00ff e01f0 115e 1161 3163 3165 ff9f ffa1";
        for (list, expected) in [(ends, true), (beside, false)] {
            for code in list.split_whitespace() {
                let code_point = u32::from_str_radix(code, 16).unwrap();
                assert_eq!(is_hidden(code_point), expected, "{code}");
            }
        }
    }

    #[test]
    fn a_file_is_judged_by_line_unless_it_is_binary() {
        let found = [Finding::Character { line: 2, code: 0xa0 }];
        assert_eq!(find("a\n\u{a0}b\n".as_bytes()), found);
        assert_eq!(find("\u{a0}\0".as_bytes()), []);
        assert_eq!(find(b"a\xff"), [Finding::NotUtf8]);
    }
}

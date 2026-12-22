//! Splits Rust source into tokens, as far as telling code, literals and comments apart.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A comment that can stand above an item. `//!` and `/*!` describe what holds them instead.
    Comment,
    InnerComment,
    Word,
    Number,
    /// A string, byte string, C string, character or byte.
    Text,
    Lifetime,
    /// One character of punctuation.
    Mark,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token<'a> {
    pub(crate) kind: Kind,
    pub(crate) text: &'a str,
    /// The lines it starts and ends on, from 1.
    pub(crate) line: usize,
    pub(crate) end: usize,
}

/// Every token but white space. Source that rustc accepts is read as rustc reads it; for the rest
/// the answer is unspecified, and the compiler has refused it already.
pub(crate) fn tokens(source: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = source;
    let mut line: usize = 1;
    while let Some(first) = rest.chars().next() {
        let (kind, length) = if first.is_whitespace() {
            (None, first.len_utf8())
        } else {
            let (kind, length) = token(rest, first);
            (Some(kind), length)
        };
        let (text, after) = rest.split_at_checked(length).unwrap_or((rest, ""));
        let end = line.saturating_add(text.matches('\n').count());
        if let Some(kind) = kind {
            tokens.push(Token { kind, text, line, end });
        }
        line = end;
        rest = after;
    }
    tokens
}

fn token(rest: &str, first: char) -> (Kind, usize) {
    if rest.starts_with("//") {
        let kind = if rest.starts_with("//!") { Kind::InnerComment } else { Kind::Comment };
        return (kind, rest.find('\n').unwrap_or(rest.len()));
    }
    if rest.starts_with("/*") {
        let kind = if rest.starts_with("/*!") { Kind::InnerComment } else { Kind::Comment };
        return (kind, block_comment(rest));
    }
    if let Some(length) = raw_text(rest) {
        return (Kind::Text, length);
    }
    for prefix in ["", "b", "c"] {
        if let Some(body) = rest.strip_prefix(prefix).and_then(|r| r.strip_prefix('"')) {
            return (Kind::Text, quoted(rest, body, '"'));
        }
    }
    if let Some(body) = rest.strip_prefix("b'") {
        return (Kind::Text, quoted(rest, body, '\''));
    }
    if let Some(body) = rest.strip_prefix('\'') {
        // 'a' is a character and 'a a lifetime: a character ends one character on, or is escaped.
        let mut chars = body.chars();
        if chars.next() == Some('\\') || chars.next() == Some('\'') {
            return (Kind::Text, quoted(rest, body, '\''));
        }
        return (Kind::Lifetime, word(body).saturating_add(1));
    }
    if first.is_ascii_digit() {
        return (Kind::Number, number(rest));
    }
    if first == '_' || first.is_alphabetic() {
        return (Kind::Word, word(rest));
    }
    (Kind::Mark, first.len_utf8())
}

fn word(rest: &str) -> usize {
    rest.find(|c: char| c != '_' && !c.is_alphanumeric()).unwrap_or(rest.len())
}

/// A number with its suffix: `0xff_u8`, `1.5e-3`, but only the `1` of `1..2` and of `1.max(2)`.
fn number(rest: &str) -> usize {
    let mut length = word(rest);
    let after = rest.get(length..).unwrap_or_default();
    if let Some(fraction) = after.strip_prefix('.')
        && !fraction.starts_with(|c: char| c == '.' || c == '_' || c.is_alphabetic())
    {
        length = length.saturating_add(1).saturating_add(word(fraction));
    }
    let digits = rest.get(..length).unwrap_or_default();
    let after = rest.get(length..).unwrap_or_default();
    if !digits.starts_with("0x") && digits.ends_with(['e', 'E']) && after.starts_with(['-', '+']) {
        let exponent = after.get(1..).unwrap_or_default();
        length = length.saturating_add(1).saturating_add(word(exponent));
    }
    length
}

/// The length of a quoted literal whose text after the opening quote is `body`.
fn quoted(rest: &str, body: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, c) in body.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            let opening = rest.len().saturating_sub(body.len());
            return opening.saturating_add(at).saturating_add(1);
        }
    }
    rest.len()
}

/// The length of `r"..."` or `r#"..."#`, with any prefix and any number of hashes.
fn raw_text(rest: &str) -> Option<usize> {
    let body = ["r", "br", "cr"].iter().find_map(|prefix| rest.strip_prefix(prefix))?;
    let hashes = body.len().saturating_sub(body.trim_start_matches('#').len());
    let body = body.trim_start_matches('#').strip_prefix('"')?;
    let closing = format!("\"{}", "#".repeat(hashes));
    let opening = rest.len().saturating_sub(body.len());
    let end = body.find(&closing).map_or(body.len(), |at| at.saturating_add(closing.len()));
    Some(opening.saturating_add(end))
}

/// The length of a block comment, which may hold others.
fn block_comment(rest: &str) -> usize {
    let mut depth: usize = 0;
    let mut at: usize = 0;
    while let Some(here) = rest.get(at..).filter(|here| !here.is_empty()) {
        let step = if here.starts_with("/*") {
            depth = depth.saturating_add(1);
            2
        } else if here.starts_with("*/") {
            depth = depth.saturating_sub(1);
            2
        } else {
            here.chars().next().map_or(1, char::len_utf8)
        };
        at = at.saturating_add(step);
        if depth == 0 {
            return at;
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(source: &str, kind: Kind) -> Vec<&str> {
        tokens(source).iter().filter(|t| t.kind == kind).map(|t| t.text).collect()
    }

    #[test]
    fn literals_end_where_rustc_ends_them() {
        let source =
            r##"x("a\"b", b"c", br#"d"e"#, c"f", 'g', '\'', b'\\', '"', r"\") + 'h: &'static"##;
        let text = [r#""a\"b""#, r#"b"c""#, r##"br#"d"e"#"##, r#"c"f""#, "'g'", r"'\''", r"b'\\'"];
        let all = [&text[..], &["'\"'", r#"r"\""#]].concat();
        assert_eq!(texts(source, Kind::Text), all);
        assert_eq!(texts(source, Kind::Lifetime), ["'h", "'static"]);
        let numbers = "0xff_u8 1.5e-3 1e+9f64 2. 3..4 5.max(6) t.7 0x1e-8";
        let all = ["0xff_u8", "1.5e-3", "1e+9f64", "2.", "3", "4", "5", "6", "7", "0x1e", "8"];
        assert_eq!(texts(numbers, Kind::Number), all);
    }

    #[test]
    fn comments_nest_and_lines_are_counted() {
        let source = "/* a /* b */\n\"c */ d // e \"\n//! f\n\"g\n\" h";
        assert_eq!(texts(source, Kind::Comment), ["/* a /* b */\n\"c */", "// e \""]);
        assert_eq!(texts(source, Kind::InnerComment), ["//! f"]);
        assert_eq!(texts(source, Kind::Word), ["d", "h"]);
        let h = tokens(source).last().map(|t| t.line);
        assert_eq!(h, Some(5));
    }
}

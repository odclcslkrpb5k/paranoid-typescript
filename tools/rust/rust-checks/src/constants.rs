//! CD-9: a constant set from a literal says what the value is and why.

use crate::lex::{Kind, Token, tokens};

/// Macros whose text argument names something to read, and is not itself the value.
const READING_MACROS: [&str; 5] = ["include", "include_bytes", "include_str", "env", "option_env"];

/// A constant with no comment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) line: usize,
    pub(crate) name: String,
}

/// One `const` or `static` item.
struct Item {
    /// Its first token, attributes and visibility included, and the one after its semicolon.
    from: usize,
    to: usize,
    name: String,
    line: usize,
    has_literal: bool,
}

/// The constants with a literal in their value and no comment, outside test code. Prose explains
/// itself unless the reading is strict.
pub(crate) fn unexplained(source: &str, is_strict: bool) -> Vec<Finding> {
    let tokens = tokens(source);
    let mut findings = Vec::new();
    // The line the last constant ended on, and whether a comment above its run covers it.
    let mut run: Option<(usize, bool)> = None;
    let mut at = 0;
    while tokens.get(at).is_some() {
        let head = after_attributes(&tokens, at);
        if tokens.get(at..head).is_some_and(is_test) {
            at = end_of_item(&tokens, head);
            continue;
        }
        let Some(item) = item(&tokens, at, head, is_strict) else {
            // Attributes are passed over with what they stand on, so that a string in one is not
            // read as code; a block is entered, since constants can stand in it.
            at = head.max(at.saturating_add(1));
            continue;
        };
        let first_line = tokens.get(item.from).map_or(item.line, |token| token.line);
        let last_line = tokens.get(item.to.saturating_sub(1)).map_or(item.line, |token| token.end);
        let above = item.from.checked_sub(1).and_then(|i| tokens.get(i));
        let commented = above.is_some_and(|t| {
            // A comment at the end of another line of code explains that line.
            let alone = item
                .from
                .checked_sub(2)
                .and_then(|i| tokens.get(i))
                .is_none_or(|before| before.end < t.line);
            t.kind == Kind::Comment && alone && adjacent(t.end, first_line)
        }) || tokens.get(item.from..item.to).is_some_and(|inside| {
            // Between the attributes and the constant.
            inside.iter().take_while(|t| t.text != "=").any(|t| t.kind == Kind::Comment)
        });
        let in_covered_run = run.is_some_and(|(end, covered)| covered && adjacent(end, first_line));
        let beside =
            tokens.get(item.to).is_some_and(|t| t.kind == Kind::Comment && t.line == last_line);
        let covered = commented || in_covered_run;
        if item.has_literal && !covered && !beside {
            findings.push(Finding { line: item.line, name: item.name });
        }
        at = item.to;
        let mut end = last_line;
        if beside {
            at = at.saturating_add(1);
            end = tokens.get(item.to).map_or(end, |t| t.end);
        }
        run = Some((end, covered));
    }
    findings
}

/// Whether nothing, not even a blank line, stands between two lines.
fn adjacent(above: usize, below: usize) -> bool {
    below <= above.saturating_add(1)
}

/// The names of the modules a file declares for tests and keeps in files of their own.
pub(crate) fn test_modules(source: &str) -> Vec<String> {
    let tokens = tokens(source);
    let mut names = Vec::new();
    for at in 0..tokens.len() {
        let head = after_attributes(&tokens, at);
        if !tokens.get(at..head).is_some_and(is_test) {
            continue;
        }
        let head = after_visibility(&tokens, head);
        if let Some([keyword, name, end]) = tokens.get(head..head.saturating_add(3))
            && keyword.text == "mod"
            && end.text == ";"
        {
            names.push(name.text.to_owned());
        }
    }
    names
}

/// Whether the whole file is test code: `#![cfg(test)]`.
pub(crate) fn is_test_file(source: &str) -> bool {
    let tokens = tokens(source);
    let code: Vec<&str> =
        tokens.iter().filter(|t| !is_comment(t)).map(|token| token.text).collect();
    code.windows(7).any(|w| w == ["#", "!", "[", "cfg", "(", "test", ")"])
}

fn is_comment(token: &Token<'_>) -> bool {
    matches!(token.kind, Kind::Comment | Kind::InnerComment)
}

fn text<'a>(tokens: &[Token<'a>], at: usize) -> &'a str {
    tokens.get(at).map_or("", |token| token.text)
}

/// Passes over `#[...]`, and the comments among them, from `at`.
fn after_attributes(tokens: &[Token<'_>], at: usize) -> usize {
    let mut at = at;
    while text(tokens, at) == "#" && text(tokens, at.saturating_add(1)) == "[" {
        at = after_group(tokens, at.saturating_add(1));
        let mut next = at;
        while tokens.get(next).is_some_and(is_comment) {
            next = next.saturating_add(1);
        }
        // Comments belong to these attributes only if a constant or another attribute follows.
        at = next;
    }
    at
}

fn after_visibility(tokens: &[Token<'_>], at: usize) -> usize {
    if text(tokens, at) != "pub" {
        return at;
    }
    let next = at.saturating_add(1);
    if text(tokens, next) == "(" { after_group(tokens, next) } else { next }
}

/// Whether these attributes keep what they stand on for tests: `test` as the whole condition of a
/// `cfg`, or one that `all` requires; or a test's own attribute.
fn is_test(attributes: &[Token<'_>]) -> bool {
    let texts: Vec<&str> =
        attributes.iter().filter(|t| !is_comment(t)).map(|token| token.text).collect();
    texts.windows(4).any(|w| w == ["#", "[", "test", "]"])
        || texts.windows(4).any(|w| w == ["cfg", "(", "test", ")"])
        || texts.windows(6).any(|w| w == ["cfg", "(", "all", "(", "test", ","])
}

/// Reads the constant whose attributes start at `from` and whose first word is at `head`.
fn item(tokens: &[Token<'_>], from: usize, head: usize, is_strict: bool) -> Option<Item> {
    let is_telling = |token: &Token<'_>| is_telling(token, is_strict);
    let mut at = after_visibility(tokens, head);
    // `*const T` is a pointer, and `<const N: usize>` a parameter.
    if let Some(before) = from.checked_sub(1).and_then(|i| tokens.get(i))
        && ["*", "<", ","].contains(&before.text)
    {
        return None;
    }
    if !["const", "static"].contains(&text(tokens, at)) {
        return None;
    }
    at = at.saturating_add(1);
    if text(tokens, at) == "mut" {
        at = at.saturating_add(1);
    }
    let name = tokens.get(at).filter(|token| token.kind == Kind::Word)?;
    // Not `const fn`, a `const` block or a `static` closure.
    if text(tokens, at.saturating_add(1)) != ":" {
        return None;
    }
    let mut has_literal = false;
    let mut in_value = false;
    let mut at = at.saturating_add(2);
    while let Some(token) = tokens.get(at) {
        if token.text == ";" {
            break;
        }
        if !in_value {
            // The type may hold a literal of its own, as `[u8; 4]` does.
            if ["[", "("].contains(&token.text) {
                at = after_group(tokens, at);
                continue;
            }
            in_value = token.text == "=";
        } else if READING_MACROS.contains(&token.text) && text(tokens, at.saturating_add(1)) == "!"
        {
            at = after_group(tokens, at.saturating_add(2));
            continue;
        } else if ["{", "[", "("].contains(&token.text) {
            let end = after_group(tokens, at);
            has_literal |= tokens.get(at..end).is_some_and(|group| group.iter().any(is_telling));
            at = end;
            continue;
        } else {
            has_literal |= is_telling(token);
        }
        at = at.saturating_add(1);
    }
    let to = at.saturating_add(1).min(tokens.len());
    Some(Item { from, to, name: name.text.to_owned(), line: name.line, has_literal })
}

/// Whether a token is a literal that does not explain itself: any but 0, 1, the empty string and
/// prose, which a strict reading counts too. Bytes are never prose, since a file format's magic number can have spaces in it.
fn is_telling(token: &Token<'_>, is_strict: bool) -> bool {
    match token.kind {
        Kind::Text => {
            !["\"\"", "b\"\"", "c\"\""].contains(&token.text)
                && (is_strict || !is_prose(token.text))
        }
        Kind::Number => !["0", "1", "0.0", "1.0", "0.", "1."].contains(&without_suffix(token.text)),
        Kind::Comment | Kind::InnerComment | Kind::Word | Kind::Lifetime | Kind::Mark => false,
    }
}

/// Whether a string is a message for people, which says what it is: three words or more.
fn is_prose(text: &str) -> bool {
    // Two words can still be a protocol's token or a format's name, such as "GIMP xcf".
    const FEWEST_WORDS: usize = 3;
    let is_word = |word: &&str| word.chars().filter(|c| c.is_alphabetic()).count() > 1;
    text.starts_with(['"', 'r']) && text.split_whitespace().filter(is_word).count() >= FEWEST_WORDS
}

fn without_suffix(number: &str) -> &str {
    // In hexadecimal, `f32` and the like are digits.
    if number.starts_with("0x") {
        return number;
    }
    let end = number.find(['u', 'i', 'f']).unwrap_or(number.len());
    number.get(..end).unwrap_or(number).trim_end_matches('_')
}

/// The token after the group that opens at `at`.
fn after_group(tokens: &[Token<'_>], at: usize) -> usize {
    let mut depth: usize = 0;
    let mut at = at;
    while let Some(token) = tokens.get(at) {
        at = at.saturating_add(1);
        match token.text {
            "(" | "[" | "{" => depth = depth.saturating_add(1),
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    at
}

/// The token after an item: past its semicolon, or past the braces that end it.
fn end_of_item(tokens: &[Token<'_>], at: usize) -> usize {
    let mut at = at;
    let mut value = false;
    while let Some(token) = tokens.get(at) {
        match token.text {
            ";" => return at.saturating_add(1),
            "{" if !value => return after_group(tokens, at),
            "(" | "[" | "{" => at = after_group(tokens, at),
            // The end of the block that holds it: a field, an argument or a last expression.
            ")" | "]" | "}" => return at,
            other => {
                value |= other == "=";
                at = at.saturating_add(1);
            }
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(source: &str) -> Vec<String> {
        unexplained(source, false).into_iter().map(|finding| finding.name).collect()
    }

    #[test]
    fn a_literal_anywhere_in_the_value_needs_a_comment() {
        let source = "
const PLAIN: u32 = 12_345;
pub(crate) static TEXT: &str = \"abc\";
const NEGATIVE: i32 = -7;
const SHIFTED: usize = 64 << 20;
const PAIR: (u8, &str) = (0, \"x\");
const LATER: [u16; 4] = [
    0, 0,
    0, 9,
];
const CALLED: Duration = Duration::from_secs(30);
const BLOCK: u8 = {
    let a = 5;
    a
};
static mut BYTE: u8 = b'x';
const TWO_WORDS: &str = \"GIMP xcf\";
const BYTES: &[u8] = b\"not a valid BMP\";
const HEX: u32 = 0x1f32;
impl A { const INNER: u8 = 3; }
fn f() { const LOCAL: u8 = 4; }
trait T { const GIVEN: u8 = 6; }
";
        let all = [
            "PLAIN",
            "TEXT",
            "NEGATIVE",
            "SHIFTED",
            "PAIR",
            "LATER",
            "CALLED",
            "BLOCK",
            "BYTE",
            "TWO_WORDS",
            "BYTES",
            "HEX",
            "INNER",
            "LOCAL",
            "GIVEN",
        ];
        assert_eq!(names(source), all);
    }

    #[test]
    fn a_value_that_explains_itself_needs_none() {
        let source = "
const ZERO: [u8; 512] = [0; LEN];
const ONE: f32 = 1.0_f32;
const EMPTY: &str = \"\";
const OTHER: u8 = u8::MAX;
const PROSE: Error = Error(\"not a valid BMP\");
const FILE: &[u8] = include_bytes!(\"a.bin\");
const fn seven() -> u8 { 7 }
fn g<const N: usize>(p: *const u8) -> u8 { let x = const { 8 }; x }
trait T { const NEEDED: u8; }
#[doc = \"const NOT: u8 = 5;\"]
struct S;
";
        assert_eq!(names(source), [""; 0]);
    }

    #[test]
    fn a_strict_reading_wants_a_comment_on_prose_too() {
        let source = "const A: &str = \"three whole words\";\nconst B: E = E(\"and in a group\");\n\n\
                      // Why.\nconst C: &str = \"with a comment above\";\n\nconst D: &str = \"\";";
        let strict: Vec<String> = unexplained(source, true).into_iter().map(|f| f.name).collect();
        assert_eq!(strict, ["A", "B"]);
        assert_eq!(names(source), [""; 0]);
    }

    #[test]
    fn a_comment_covers_what_it_stands_directly_above() {
        let source = "
// Why five.
#[allow(dead_code)]
const ATTRIBUTE: u8 = 5;
#[allow(dead_code)]
// Why six.
const BETWEEN: u8 = 6;
const RUN: u8 = 7;

const RUN_ENDED: u8 = 8;
const BESIDE: u8 = 9; // Why nine.
const NOT_BESIDE: u8 = 10;
/* Why eleven. */ const BLOCK: u8 = 11;

// A heading.

const HEADING: u8 = 12;
fn f() {} // About f.
const AFTER_CODE: u8 = 13;
";
        assert_eq!(names(source), ["RUN_ENDED", "NOT_BESIDE", "HEADING", "AFTER_CODE"]);
        assert_eq!(names("//! The module.\nconst MODULE: u8 = 14;"), ["MODULE"]);
    }

    #[test]
    fn test_code_is_passed_over_and_nothing_after_it() {
        let source = "
#[cfg(test)]
mod tests { const A: u8 = 5; mod b { const B: u8 = 5; } }
#[cfg(all(test, unix))]
const C: [u8; 1] = [5];
#[cfg(test)]
pub(crate) mod helpers;
#[test]
fn t() { const D: u8 = 5; }
#[cfg(not(test))]
const REAL: u8 = 5;
const LAST: u8 = 6;
";
        assert_eq!(names(source), ["REAL", "LAST"]);
        assert_eq!(test_modules(source), ["helpers"]);
        assert!(is_test_file("//! Doc.\n#![cfg(test)]\n"));
        assert!(!is_test_file(source));
    }
}

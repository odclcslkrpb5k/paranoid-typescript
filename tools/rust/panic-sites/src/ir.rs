//! Reads LLVM's textual IR, as far as finding the calls that never return.

use std::collections::{BTreeMap, BTreeSet};

use rustc_demangle::demangle;

/// Functions std holds compiled, so that no build has their code, and that end the program when
/// they cannot allocate. `HashMap`'s are not here: `try_reserve` calls the same ones and returns.
const ALLOCATES_UNSEEN: [&str; 3] = [
    "<alloc::raw_vec::RawVec>::grow_one",
    "alloc::fmt::format::format_inner",
    "<alloc::string::String as core::clone::Clone>::clone",
];

/// A function, one that never returns, and how the first comes to call the second. All the names are
/// demangled.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Site {
    pub(crate) function: String,
    pub(crate) entry: String,
    /// The std or dependency function its source calls, where that is not `entry` itself.
    pub(crate) through: Option<String>,
}

/// One call. The debug information says which function its source stands in, so what the compiler
/// inlined where makes no difference.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Call<'a> {
    callee: &'a str,
    /// Whether the callee never returns.
    ends: bool,
    /// The innermost function of the listed crates that the call was inlined from or stands in, and
    /// the function its source calls there, if that is not the callee.
    from: Option<(String, Option<String>)>,
}

/// One function the IR defines.
#[derive(Debug)]
struct Function<'a> {
    name: String,
    calls: BTreeSet<Call<'a>>,
}

/// What one crate's IR holds: its functions, by symbol.
#[derive(Debug)]
pub(crate) struct Module<'a> {
    functions: BTreeMap<&'a str, Function<'a>>,
    own: &'a [String],
}

/// Reads the IR of a crate; `own` is every listed crate, as symbols spell it. Nothing is returned
/// for IR without debug information, whose calls cannot be told apart.
///
/// A panic entry point is a function rustc marks `noreturn`, which is every function whose return
/// type is `!`. No list of names is kept, so one a new toolchain adds is found all the same.
pub(crate) fn read<'a>(ir: &'a str, own: &'a [String]) -> Option<Module<'a>> {
    let mut groups: BTreeSet<&str> = BTreeSet::new();
    for line in ir.lines() {
        if let Some((group, attributes)) =
            line.strip_prefix("attributes ").and_then(|rest| rest.split_once(" = "))
            && has_word(attributes, "noreturn")
        {
            groups.insert(group);
        }
    }
    let ends = |attributes: &str| {
        has_word(attributes, "noreturn")
            || attributes.split_whitespace().any(|word| groups.contains(word))
    };
    let mut diverging: BTreeSet<&str> = BTreeSet::new();
    for line in ir.lines().filter(|l| l.starts_with("declare ") || l.starts_with("define ")) {
        if let Some((_, name, rest)) = symbol(line)
            && ends(rest)
        {
            diverging.insert(name);
        }
    }
    let debug: BTreeMap<&str, &str> = ir
        .lines()
        .filter(|line| line.starts_with('!') && line.contains("!DI"))
        .filter_map(|line| line.split_once(" = "))
        .collect();
    if debug.is_empty() {
        return None;
    }

    let mut functions = BTreeMap::new();
    let mut open: Option<(&str, Function<'_>)> = None;
    let mut lines = ir.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("define ") {
            open = symbol(line).map(|(_, symbol, _)| {
                (symbol, Function { name: plain(symbol), calls: BTreeSet::new() })
            });
        } else if line == "}" {
            functions.extend(open.take());
        } else if let Some((_, function)) = &mut open
            && let Some(callee) = callee(line)
        {
            // An `invoke` goes on to a second line, and its location is there.
            let second = lines.next_if(|next| next.trim_start().starts_with("to label "));
            let mut frames = frames(second.unwrap_or(line), &debug);
            if frames.is_empty() {
                frames.push(function.name.clone());
            }
            let from = frames.iter().position(|name| is_own(name, own)).map(|at| {
                let through = at.checked_sub(1).and_then(|inner| frames.get(inner));
                (frames.get(at).cloned().unwrap_or_default(), through.map(|name| bare(name)))
            });
            function.calls.insert(Call { callee, ends: diverging.contains(callee), from });
        }
    }
    Some(Module { functions, own })
}

impl Module<'_> {
    /// Whether any function's name has the crate `ident` in it.
    pub(crate) fn has(&self, ident: &str) -> bool {
        self.functions.values().any(|function| mentions(&function.name, ident))
    }

    /// The sites to review in the listed crates. A function of theirs answers for every call its
    /// source makes and for those of the std or dependency code it calls. Code built for their
    /// types that none of their functions calls by name, as from a vtable, answers for itself; with
    /// `all`, so does the rest of what the IR holds.
    pub(crate) fn sites(&self, all: bool) -> BTreeSet<Site> {
        let mut sites = BTreeSet::new();
        let mut reached = BTreeSet::new();
        for call in self.functions.values().flat_map(|function| &function.calls) {
            let Some((function, through)) = &call.from else { continue };
            let mut add = |entry: String, through: Option<String>| {
                sites.insert(Site { function: function.clone(), entry, through });
            };
            if call.ends {
                add(plain(call.callee), through.clone());
                continue;
            }
            let through = through.clone().unwrap_or_else(|| bare(&plain(call.callee)));
            let (entries, mut passed) = self.follow(call.callee);
            for entry in entries {
                add(entry, Some(through.clone()));
            }
            reached.append(&mut passed);
        }
        for (symbol, function) in &self.functions {
            let listed = all || self.own.iter().any(|ident| mentions(&function.name, ident));
            if listed && !reached.contains(symbol) {
                for entry in self.follow(symbol).0 {
                    let function = function.name.clone();
                    sites.insert(Site { function, entry, through: None });
                }
            }
        }
        // The compiler's pad for a second panic while the first unwinds: no source of one.
        sites.retain(|site| site.entry != "core::panicking::panic_in_cleanup");
        sites
    }

    /// What never returns that `from` reaches by calls no listed crate's source makes, and the
    /// functions on the way. A listed crate's function answers for itself.
    fn follow<'m>(&'m self, from: &'m str) -> (BTreeSet<String>, BTreeSet<&'m str>) {
        let mut entries = BTreeSet::new();
        let mut reached = BTreeSet::from([from]);
        let mut open = vec![from];
        while let Some(symbol) = open.pop() {
            let Some(function) = self.functions.get(symbol) else {
                if ALLOCATES_UNSEEN.contains(&bare(&plain(symbol)).as_str()) {
                    entries.insert("alloc::raw_vec::handle_error".to_owned());
                }
                continue;
            };
            for call in function.calls.iter().filter(|call| call.from.is_none()) {
                if call.ends {
                    entries.insert(plain(call.callee));
                } else if reached.insert(call.callee) {
                    open.push(call.callee);
                }
            }
        }
        (entries, reached)
    }
}

/// The functions a call's source stands in, the innermost first: where it is written, then where
/// each was inlined.
fn frames(line: &str, debug: &BTreeMap<&str, &str>) -> Vec<String> {
    let mut frames = Vec::new();
    let mut location = reference(line, "!dbg ");
    while let Some(node) = location.and_then(|id| debug.get(id)) {
        let mut scope = reference(node, "scope: ").and_then(|id| debug.get(id));
        // A block within a function has the function, or another block, as its own scope.
        while let Some(block) = scope.filter(|scope| !scope.contains("!DISubprogram(")) {
            scope = reference(block, "scope: ").and_then(|id| debug.get(id));
        }
        // Where the symbol is the name itself, as under `no_mangle`, only the name is given.
        let symbol = scope.and_then(|scope| {
            ["linkageName: \"", "name: \""].iter().find_map(|field| {
                let (_, rest) = scope.split_once(field)?;
                rest.split_once('"').map(|(symbol, _)| symbol)
            })
        });
        frames.extend(symbol.map(plain));
        location = reference(node, "inlinedAt: ");
    }
    frames
}

/// The metadata node, as `!12`, that follows `field`.
fn reference<'a>(text: &'a str, field: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(field)?;
    let digits = rest.strip_prefix('!')?;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    rest.get(..end.saturating_add(1))
}

/// Whether the function is one of the listed crates' own.
fn is_own(name: &str, own: &[String]) -> bool {
    // A `no_mangle` name has no crate in it, and is the crate's own all the same.
    !name.contains("::") || own.iter().any(|ident| home(name) == ident)
}

/// The name without its generic arguments, which hold the numbers of closures and can run to
/// hundreds of characters: `<alloc::vec::Vec>::push` for `<alloc::vec::Vec<u8>>::push`.
fn bare(name: &str) -> String {
    let mut kept = String::new();
    let mut depth = 0_usize;
    let mut last = ' ';
    for c in name.chars() {
        let opens = c == '<' && (depth > 0 || last == ':' || last == '_' || last.is_alphanumeric());
        if opens {
            depth = depth.saturating_add(1);
        }
        if depth == 0 {
            kept.push(c);
        }
        // The arrow of a function's type closes nothing.
        if c == '>' && last != '-' {
            depth = depth.saturating_sub(1);
        }
        last = c;
    }
    kept.trim_end_matches("::").to_owned()
}

/// The crate a demangled name begins with: `a` for `a::f`, `<a::T as b::U>::f` and `<&a::T>::f`.
fn home(name: &str) -> &str {
    let mut name = name;
    while let Some(rest) = ["<", "&", "*const ", "*mut ", "mut ", "dyn ", "[", "("]
        .iter()
        .find_map(|sign| name.strip_prefix(sign))
    {
        name = rest;
    }
    name.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default()
}

/// The function a `call` or an `invoke` names, or nothing if it is reached through a pointer.
fn callee(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let (_, call) = ["call ", "invoke "].iter().find_map(|word| {
        let (before, after) = line.split_once(word)?;
        // Only an instruction: optionally `%x = `, optionally a tail-call marker.
        let before = before.split_once(" = ").map_or(before, |(_, marker)| marker);
        ["", "tail ", "musttail ", "notail "].contains(&before).then_some((before, after))
    })?;
    let (before, name, _) = symbol(call)?;
    // A local value before the first global name is the pointer being called.
    (!before.contains('%')).then_some(name)
}

/// Splits a line at its first global name: what comes before, the name, and what follows.
fn symbol(line: &str) -> Option<(&str, &str, &str)> {
    let (before, rest) = line.split_once('@')?;
    if let Some(quoted) = rest.strip_prefix('"') {
        let (name, rest) = quoted.split_once('"')?;
        return Some((before, name, rest));
    }
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"_.$-".contains(c))?;
    let (name, rest) = rest.split_at_checked(end)?;
    Some((before, name, rest))
}

fn has_word(text: &str, word: &str) -> bool {
    text.split_whitespace().any(|w| w == word)
}

/// The demangled name without what changes when nothing in the function has: rustc's hashes, and the
/// number in `f.631`. Under `lto = "fat"` each crate linked brings its own copy of `f`, and LLVM
/// tells them apart by a count of all such names, which other code moves.
fn plain(symbol: &str) -> String {
    let numbered = symbol.rsplit_once('.').filter(|(name, number)| {
        // A name the source chose, as with `export_name`, can end so itself.
        let mangled = name.starts_with("_R") || name.starts_with("_ZN");
        mangled && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    });
    format!("{:#}", demangle(numbered.map_or(symbol, |(name, _)| name)))
}

/// Whether a demangled name has `ident` as a whole segment of some path in it.
fn mentions(name: &str, ident: &str) -> bool {
    name.split(|c: char| !c.is_alphanumeric() && c != '_').any(|segment| segment == ident)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IR: &str = r#"
define void @own(ptr %f) unnamed_addr #0 {
  %x = tail call noundef range(i8 0, 2) i8 @fine(ptr @stops)
  call void @stops(ptr @fine) #9
  %y = invoke noundef i8 @"quoted.stop"()
  call void %f(ptr @stops_inline)
  store ptr @stops_inline, ptr %f
}
define void @other() #0 {
  musttail call void @stops_inline(i32 1)
}
declare i8 @fine(ptr) #0
declare void @stops(ptr) unnamed_addr #1
declare i8 @"quoted.stop"() #1
declare void @stops_inline(i32) noreturn
attributes #0 = { nounwind "note"="noreturn-not" }
attributes #1 = { cold noreturn nounwind }
!1 = !DILocation(line: 1, scope: !2)
"#;

    fn sites(ir: &str, own: &str, all: bool) -> Vec<String> {
        let own = [own.to_owned()];
        let sites = read(ir, &own).unwrap().sites(all);
        let through =
            |site: &Site| site.through.clone().map_or_else(String::new, |t| format!(" {t}"));
        sites.iter().map(|s| format!("{} {}{}", s.function, s.entry, through(s))).collect()
    }

    #[test]
    fn every_direct_call_that_never_returns_is_a_site() {
        let all = ["other stops_inline", "own quoted.stop", "own stops"];
        assert_eq!(sites(IR, "none", false), all);
    }

    #[test]
    fn a_crates_function_answers_for_the_unlisted_code_it_calls() {
        let calls = [
            ("my::a", &["std::x", "my::b"][..]),
            ("std::x", &["std::y"]),
            // A cycle, and a way back into the crate.
            ("std::y", &["std::x", "my::b", "stop::y"]),
            ("my::b", &["stop::b"]),
            ("std::unreached", &["std::y"]),
            ("<std::V<my::T>>::unreached", &["std::y"]),
        ];
        let define = |(name, calls): (&str, &[&str])| {
            let calls: Vec<_> =
                calls.iter().map(|call| format!("  call void @\"{call}\"()")).collect();
            format!("define void @\"{name}\"() {{\n{}\n}}\n", calls.join("\n"))
        };
        let mut ir = calls.map(define).join("");
        ir += "declare void @\"stop::y\"() noreturn\ndeclare void @\"stop::b\"() noreturn\n";
        ir += "!1 = !DILocation(line: 1, scope: !2)\n";
        let mut all =
            vec!["<std::V<my::T>>::unreached stop::y", "my::a stop::y std::x", "my::b stop::b"];
        assert_eq!(sites(&ir, "my", false), all);
        all.push("std::unreached stop::y");
        assert_eq!(sites(&ir, "my", true), all);
    }

    #[test]
    fn a_call_belongs_to_the_innermost_listed_function_it_was_inlined_from() {
        let ir = r#"
define void @"my::outer"() {
  invoke void @"stop::now"()
          to label %a unwind label %b, !dbg !1
  call void @"stop::now"(), !dbg !5
}
declare void @"stop::now"() noreturn
!1 = !DILocation(line: 1, scope: !2, inlinedAt: !3)
!2 = distinct !DILexicalBlock(scope: !7, file: !9)
!3 = distinct !DILocation(line: 2, scope: !8, inlinedAt: !5)
!5 = !DILocation(line: 3, scope: !6)
!6 = distinct !DISubprogram(name: "outer", linkageName: "my::outer", scope: !9)
!7 = distinct !DISubprogram(name: "push<u8>", linkageName: "<std::V<u8>>::push", scope: !9)
!8 = distinct !DISubprogram(name: "helper", linkageName: "my::helper", scope: !9)
"#;
        assert_eq!(
            sites(ir, "my", false),
            ["my::helper stop::now <std::V>::push", "my::outer stop::now"]
        );
    }

    #[test]
    fn ir_without_debug_information_is_refused() {
        assert!(read("define void @a() {\n}\n", &[]).is_none());
    }

    #[test]
    fn generic_arguments_are_left_out_of_a_bare_name() {
        for (name, kept) in [
            ("<std::V<my::T, fn(u8) -> u8>>::push", "<std::V>::push"),
            ("std::from::<u8>", "std::from"),
            (
                "<std::M<std::I<u8>, my::f::{closure#0}> as std::It>::fold::<u8>",
                "<std::M as std::It>::fold",
            ),
            ("<[u8]>::to_vec", "<[u8]>::to_vec"),
        ] {
            assert_eq!(bare(name), kept);
        }
    }

    #[test]
    fn a_number_llvm_added_is_left_out_of_a_name() {
        for (symbol, name) in [
            ("_RNvCs1_2my1f", "my::f"),
            ("_RNvCs1_2my1f.631", "my::f"),
            ("_ZN2my1f17h0123456789abcdefE.7", "my::f"),
            ("_RNvCs1_2my1f.cold", "my::f.cold"),
            ("exported.1", "exported.1"),
        ] {
            assert_eq!(plain(symbol), name);
        }
    }

    #[test]
    fn a_name_begins_with_the_crate_that_holds_its_code() {
        for name in ["my::f", "<my::T as std::U>::f", "<&mut [my::T]>::f", "<dyn my::T>::f"] {
            assert_eq!(home(name), "my", "{name}");
        }
        assert_eq!(home("<std::V<my::T>>::f"), "std");
    }

    #[test]
    fn a_crate_is_a_whole_segment_wherever_it_stands() {
        assert!(mentions("<alloc::vec::Vec<my_crate::T>>::push", "my_crate"));
        assert!(!mentions("my_crate_too::f", "my_crate"));
    }
}

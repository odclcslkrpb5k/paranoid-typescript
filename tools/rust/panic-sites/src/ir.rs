//! Reads LLVM's textual IR, as far as finding the calls that never return.

use std::collections::{BTreeMap, BTreeSet};

use rustc_demangle::demangle;

/// One function and one that never returns, which it calls itself or through others. Both names are
/// demangled.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Site {
    pub(crate) function: String,
    pub(crate) entry: String,
}

/// One function the IR defines.
#[derive(Debug)]
struct Function<'a> {
    name: String,
    /// The symbols of the functions it calls, those that never return apart.
    calls: BTreeSet<&'a str>,
    entries: BTreeSet<String>,
}

/// The sites, each with the function that makes the call where it is not the site's own.
pub(crate) type Sites = BTreeMap<Site, Option<String>>;

/// What one crate's IR holds: its functions, by symbol.
#[derive(Debug)]
pub(crate) struct Module<'a>(BTreeMap<&'a str, Function<'a>>);

/// A panic entry point is a function rustc marks `noreturn`, which is every function whose return
/// type is `!`. No list of names is kept, so one a new toolchain adds is found all the same.
pub(crate) fn read(ir: &str) -> Module<'_> {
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
    let mut diverging: BTreeMap<&str, bool> = BTreeMap::new();
    for line in ir.lines().filter(|l| l.starts_with("declare ") || l.starts_with("define ")) {
        if let Some((_, name, rest)) = symbol(line) {
            diverging.insert(name, ends(rest));
        }
    }

    let mut functions = BTreeMap::new();
    let mut open: Option<(&str, Function<'_>)> = None;
    for line in ir.lines() {
        if line.starts_with("define ") {
            open = symbol(line).map(|(_, symbol, _)| {
                let name = plain(symbol);
                (symbol, Function { name, calls: BTreeSet::new(), entries: BTreeSet::new() })
            });
        } else if line == "}" {
            functions.extend(open.take());
        } else if let Some((_, function)) = &mut open
            && let Some(symbol) = callee(line)
        {
            if diverging.get(symbol) != Some(&true) {
                function.calls.insert(symbol);
                continue;
            }
            let entry = plain(symbol);
            // The compiler's pad for a second panic while the first unwinds: no source of one.
            if entry != "core::panicking::panic_in_cleanup" {
                function.entries.insert(entry);
            }
        }
    }
    Module(functions)
}

impl Module<'_> {
    /// Whether any function's name has the crate `ident` in it.
    pub(crate) fn has(&self, ident: &str) -> bool {
        self.0.values().any(|function| mentions(&function.name, ident))
    }

    /// The sites to review in the crates `own`. A function of theirs answers for every call it
    /// makes and for those of the std or dependency code it calls, however much of that the
    /// compiler inlined. Code built for their types that none of their functions calls by name, as
    /// from a vtable, answers for itself; with `all`, so does the rest of what the IR holds.
    pub(crate) fn sites(&self, own: &[String], all: bool) -> Sites {
        let is_own = |name: &str| {
            // A `no_mangle` name has no crate in it, and is the crate's own all the same.
            !name.contains("::") || own.iter().any(|ident| home(name) == ident)
        };
        let mut sites = Sites::new();
        let mut reached = BTreeSet::new();
        for (symbol, function) in &self.0 {
            if is_own(&function.name) {
                reached.append(&mut self.follow(symbol, &is_own, &mut sites));
            }
        }
        for (symbol, function) in &self.0 {
            let listed = all || own.iter().any(|ident| mentions(&function.name, ident));
            if listed && !reached.contains(symbol) {
                self.follow(symbol, &is_own, &mut sites);
            }
        }
        sites
    }

    /// Adds what the function `from` reaches without passing through one of the crates' own, which
    /// answers for itself, and returns the functions on the way.
    fn follow<'m>(
        &'m self,
        from: &'m str,
        is_own: &impl Fn(&str) -> bool,
        sites: &mut Sites,
    ) -> BTreeSet<&'m str> {
        let mut reached = BTreeSet::from([from]);
        let mut open = vec![from];
        let Some(first) = self.0.get(from) else { return reached };
        while let Some(function) = open.pop().and_then(|symbol| self.0.get(symbol)) {
            for entry in &function.entries {
                let site = Site { function: first.name.clone(), entry: entry.clone() };
                let holder = (function.name != first.name).then(|| function.name.clone());
                sites.entry(site).or_insert(holder);
            }
            for symbol in &function.calls {
                if self.0.get(symbol).is_some_and(|called| !is_own(&called.name))
                    && reached.insert(symbol)
                {
                    open.push(symbol);
                }
            }
        }
        reached
    }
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

/// The demangled name without the hashes, which change when nothing in the function has.
fn plain(symbol: &str) -> String {
    format!("{:#}", demangle(symbol))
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
"#;

    fn sites(ir: &str, own: &str, all: bool) -> Vec<String> {
        let sites = read(ir).sites(&[own.to_owned()], all);
        sites.into_keys().map(|site| format!("{} {}", site.function, site.entry)).collect()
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
        let mut all = vec!["<std::V<my::T>>::unreached stop::y", "my::a stop::y", "my::b stop::b"];
        assert_eq!(sites(&ir, "my", false), all);
        all.push("std::unreached stop::y");
        assert_eq!(sites(&ir, "my", true), all);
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

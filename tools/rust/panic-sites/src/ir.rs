//! Reads LLVM's textual IR, as far as finding the calls that never return.

use std::collections::{BTreeMap, BTreeSet};

use rustc_demangle::demangle;

/// One function calling one that never returns, both demangled.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Site {
    pub(crate) function: String,
    pub(crate) entry: String,
}

/// What one crate's IR holds.
#[derive(Debug, Default)]
pub(crate) struct Module {
    /// Every function the IR defines, demangled.
    pub(crate) functions: BTreeSet<String>,
    pub(crate) sites: BTreeSet<Site>,
}

/// A panic entry point is a function rustc marks `noreturn`, which is every function whose return
/// type is `!`. No list of names is kept, so one a new toolchain adds is found all the same.
pub(crate) fn read(ir: &str) -> Module {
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

    let mut module = Module::default();
    let mut function = None;
    for line in ir.lines() {
        if line.starts_with("define ") {
            function = symbol(line).map(|(_, name, _)| plain(name));
            module.functions.extend(function.clone());
        } else if line == "}" {
            function = None;
        } else if let Some(function) = &function
            && let Some(name) = callee(line)
            && diverging.get(name) == Some(&true)
        {
            let entry = plain(name);
            // The compiler's pad for a second panic while the first unwinds: no source of one.
            if entry != "core::panicking::panic_in_cleanup" {
                module.sites.insert(Site { function: function.clone(), entry });
            }
        }
    }
    module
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
pub(crate) fn mentions(name: &str, ident: &str) -> bool {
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

    #[test]
    fn every_direct_call_that_never_returns_is_a_site() {
        let module = read(IR);
        let sites: Vec<_> =
            module.sites.iter().map(|s| (s.function.as_str(), s.entry.as_str())).collect();
        assert_eq!(sites, [("other", "stops_inline"), ("own", "quoted.stop"), ("own", "stops")]);
        assert_eq!(module.functions.len(), 2);
    }

    #[test]
    fn a_crate_is_a_whole_segment_wherever_it_stands() {
        assert!(mentions("<alloc::vec::Vec<my_crate::T>>::push", "my_crate"));
        assert!(!mentions("my_crate_too::f", "my_crate"));
    }
}

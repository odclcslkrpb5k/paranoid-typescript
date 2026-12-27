//! Runs the real program on small workspaces, each built by the real compiler.

// A module of tests, so that clippy.toml's exemptions reach its helpers too.
#[cfg(test)]
mod inventory {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const MANIFEST: &str = r#"[package]
name = "small-crate"
version = "0.1.0"
edition = "2024"

[features]
more = []

[workspace]

[profile.release]
overflow-checks = true
"#;

    /// One function for each way std has of ending a program from code that names no panic. After
    /// a toolchain bump, a function missing from the list is a kind the tool no longer sees.
    const EVERY_WAY: &str = r#"
use std::cell::RefCell;
pub fn index(v: &[u8], i: usize) -> u8 { v[i] }
pub fn slice(v: &[u8], i: usize) -> &[u8] { &v[i..] }
pub fn text(v: &str, i: usize) -> &str { &v[i..] }
pub fn unwrap(v: Option<u8>) -> u8 { v.unwrap() }
pub fn expect(v: Option<u8>) -> u8 { v.expect("some") }
pub fn result(v: Result<u8, String>) -> u8 { v.unwrap() }
pub fn borrow(v: &RefCell<u8>) -> u8 { *v.borrow() }
pub fn borrow_mut(v: &RefCell<u8>) { *v.borrow_mut() = 1; }
pub fn add(a: u8, b: u8) -> u8 { a + b }
pub fn divide(a: u8, b: u8) -> u8 { a / b }
pub fn shift(a: u8, b: u32) -> u8 { a << b }
pub fn copy(a: &mut [u8], b: &[u8]) { a.copy_from_slice(b); }
pub fn split(a: &[u8], n: usize) -> (&[u8], &[u8]) { a.split_at(n) }
pub fn chunks(a: &[u8], n: usize) -> usize { a.chunks(n).len() }
pub fn remove(a: &mut Vec<u8>, n: usize) -> u8 { a.remove(n) }
pub fn grow(n: usize) -> Vec<u8> { Vec::with_capacity(n) }
pub fn boxed() -> Box<[u8; 64]> { Box::new([1; 64]) }
pub fn explicit(a: u8) { if a == 7 { panic!("seven") } }
pub fn assertion(a: u8) { assert!(a != 7); }
pub fn equal(a: u8) { assert_eq!(a, 7); }
pub fn exit() { std::process::exit(3) }
pub fn abort() { std::process::abort() }
#[unsafe(no_mangle)]
pub extern "C" fn exported(a: u8, b: u8) -> u8 { a % b }
pub fn none(a: u8) -> u8 { a.wrapping_add(1) }
"#;

    struct Project(PathBuf);

    impl Project {
        fn new(name: &str, crates: &str, lib: &str) -> Self {
            let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
            if dir.exists() {
                fs::remove_dir_all(&dir).unwrap();
            }
            for part in ["src", "tools", "docs"] {
                fs::create_dir_all(dir.join(part)).unwrap();
            }
            let project = Self(dir);
            project.write("Cargo.toml", MANIFEST);
            project.write("src/lib.rs", lib);
            project.write("tools/panic-crates.txt", crates);
            let mut lock = Command::new(env!("CARGO"));
            lock.args(["generate-lockfile", "--offline"]).current_dir(&project.0);
            assert!(lock.status().unwrap().success());
            project
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).unwrap();
        }

        fn run(&self, args: &[&str], status: i32) -> String {
            let mut command = Command::new(env!("CARGO_BIN_EXE_panic-sites"));
            let Output { status: ended, stdout, stderr } =
                command.args(args).current_dir(&self.0).output().unwrap();
            let text = String::from_utf8(stdout).unwrap() + &String::from_utf8(stderr).unwrap();
            assert_eq!(ended.code(), Some(status), "{text}");
            text
        }

        /// Records the list, and takes every mark away as a reviewer does.
        fn record_reviewed(&self) {
            self.run(&["--record"], 0);
            let record = fs::read_to_string(self.0.join("docs/panic-sites.txt")).unwrap();
            self.write("docs/panic-sites.txt", &record.replace("unreviewed: ", ""));
        }
    }

    #[test]
    fn every_way_std_ends_a_program_is_listed() {
        let project = Project::new("every", "small-crate\n", EVERY_WAY);
        let text = project.run(&[], 0);
        for line in EVERY_WAY.lines().filter_map(|line| line.strip_prefix("pub fn ")) {
            let name = line.split('(').next().unwrap();
            let listed = text.contains(&format!("small-crate: small_crate::{name} -> "));
            assert_eq!(listed, name != "none", "{name} in:\n{text}");
        }
        assert!(text.contains("small-crate: exported -> "), "{text}");
    }

    #[test]
    fn a_change_either_way_fails_and_a_reviewed_record_settles_it() {
        let project = Project::new(
            "record",
            "# why\nsmall-crate\n",
            "pub fn a(v: &[u8], i: usize) -> u8 { v[i] }",
        );
        assert!(project.run(&["--check"], 2).contains("docs/panic-sites.txt"));
        project.write("docs/panic-sites.txt", "# Reviewed: a.\nold line\n");
        project.record_reviewed();
        let record = fs::read_to_string(project.0.join("docs/panic-sites.txt")).unwrap();
        assert!(record.starts_with("# Reviewed: a.\nsmall-crate: small_crate::a -> "), "{record}");
        assert!(!record.contains("old line"));
        // The second run meets a crate that is already built.
        assert!(project.run(&["--check"], 0).contains("panic-sites finished: 1 in 1 builds"));

        project.write("src/lib.rs", "pub fn b(v: &[u8], i: usize) -> u8 { v[i] }");
        let text = project.run(&["--check"], 1);
        assert!(text.contains("new:  small-crate: small_crate::b -> "), "{text}");
        assert!(text.contains("gone: small-crate: small_crate::a -> "), "{text}");
        project.write("src/lib.rs", "pub fn c() {}");
        assert!(project.run(&["--check"], 1).contains("gone: small-crate: small_crate::a -> "));
    }

    #[test]
    fn a_line_that_record_added_fails_until_its_mark_is_taken_away() {
        let a = "pub fn a(v: &[u8], i: usize) -> u8 { v[i] }\n";
        let project = Project::new("unreviewed", "small-crate\n", a);
        project.record_reviewed();
        project.run(&["--check"], 0);

        let b = "pub fn b(v: &[u8], i: usize) -> u8 { v[i] }\n";
        project.write("src/lib.rs", &format!("{a}{b}"));
        // Recorded again before anyone looked, the mark stays.
        for _ in 0..2 {
            assert!(project.run(&["--record"], 0).contains("panic-sites.txt: 1\n"));
            let record = fs::read_to_string(project.0.join("docs/panic-sites.txt")).unwrap();
            assert!(record.starts_with("small-crate: small_crate::a -> "), "{record}");
            assert!(record.contains("\nunreviewed: small-crate: small_crate::b -> "), "{record}");
            let text = project.run(&["--check"], 1);
            assert!(text.contains("unreviewed: small-crate: small_crate::b -> "), "{text}");
            assert!(!text.contains("small_crate::a -> "), "{text}");
            assert!(!text.contains("new:") && !text.contains("gone:"), "{text}");
        }
        project.record_reviewed();
        project.run(&["--check"], 0);
    }

    #[test]
    fn a_note_stays_with_its_line_and_is_never_dropped() {
        let a = "pub fn a(v: &[u8], i: usize) -> u8 { v[i] }\n";
        let b = "pub fn b(v: &[u8], i: usize) -> u8 { v[i] }\n";
        let project = Project::new("notes", "small-crate\n", &format!("{a}{b}"));
        let path = "docs/panic-sites.txt";
        project.record_reviewed();
        let plain = fs::read_to_string(project.0.join(path)).unwrap();
        let (first, second) = plain.split_once('\n').unwrap();
        let noted = format!("# Top.\n\n# On a,\n# twice.\n{first}\n# On b.\n{second}");
        project.write(path, &noted);
        project.run(&["--check"], 0);
        for _ in 0..2 {
            project.run(&["--record"], 0);
            assert_eq!(fs::read_to_string(project.0.join(path)).unwrap(), noted);
        }

        project.write("src/lib.rs", a);
        assert!(project.run(&["--record"], 2).contains("# On b.\n  stood over: small-crate"));
        assert_eq!(fs::read_to_string(project.0.join(path)).unwrap(), noted);
        let after_all = format!("{first}\n# Over nothing.\n");
        project.write(path, &after_all);
        project.run(&["--record"], 2);
        assert_eq!(fs::read_to_string(project.0.join(path)).unwrap(), after_all);
    }

    #[test]
    fn std_code_left_out_of_line_is_listed_under_the_function_that_calls_it() {
        let lib = "use std::collections::VecDeque;
pub struct Own(pub u64);
pub fn own(v: &mut Vec<Own>) { v.push(Own(1)); }
pub fn plain(v: &mut Vec<(u64, u8)>) { v.push((1, 2)); }
pub fn deque(v: &mut VecDeque<u16>, a: usize, b: usize) { v.insert(a, 1); v.insert(b, 1); }
pub fn kept() -> fn(&mut VecDeque<u32>, usize, u32) { VecDeque::insert }";
        let project = Project::new("generic", "small-crate\n", lib);
        let text = project.run(&[], 0);
        for line in ["own -> alloc::", "plain -> alloc::", "deque -> core::panicking::panic_fmt"] {
            assert!(text.contains(&format!("small-crate: small_crate::{line}")), "{line}: {text}");
        }
        let through = "(through <alloc::collections::vec_deque::VecDeque>::insert)";
        assert!(text.contains(through), "{text}");
        assert!(!text.contains("<u32>"), "{text}");
        project.write("tools/panic-crates.txt", "small-crate all\n");
        let text = project.run(&[], 0);
        assert!(text.contains("VecDeque<u32>>::insert -> core::panicking::panic_fmt"), "{text}");
    }

    /// One function for each name in `ALLOCATES_UNSEEN`, and more for the types whose growth std
    /// holds compiled. After a toolchain bump, one that is missing has been renamed.
    #[test]
    fn an_allocation_in_code_std_holds_compiled_is_listed() {
        let lib = "pub fn bytes(v: &mut Vec<u8>) { v.push(1) }
pub fn sizes(v: &mut Vec<usize>) { v.push(1) }
pub fn strings(v: &mut Vec<String>) { v.push(String::new()) }
pub fn inserted(v: &mut Vec<u8>, i: usize) { v.insert(i, 1) }
pub fn deque(v: &mut std::collections::VecDeque<u8>) { v.push_back(1) }
pub fn formatted(a: u32) -> String { format!(\"{a}x\") }
pub fn cloned(a: &String) -> String { a.clone() }
pub fn fallible(v: &mut Vec<u8>, n: usize) -> bool { v.try_reserve(n).is_ok() }";
        let project = Project::new("compiled", "small-crate\n", lib);
        let text = project.run(&[], 0);
        for line in lib.lines().filter_map(|line| line.strip_prefix("pub fn ")) {
            let name = line.split('(').next().unwrap();
            let site = format!("small_crate::{name} -> alloc::raw_vec::handle_error (through ");
            assert_eq!(text.contains(&site), name != "fallible", "{name} in:\n{text}");
        }
    }

    /// A buffer reserved first, and an element pushed, already reach a failed allocation.
    #[test]
    fn a_new_kind_of_allocation_is_a_new_line_beside_a_reviewed_one() {
        let lib = |last: &str| {
            format!(
                "fn helper(v: &mut Vec<u16>, n: usize) -> Option<Vec<u8>> {{
    v.push(1);
    let mut out = Vec::new();
    out.try_reserve_exact(n).ok()?;
    out.resize(n, 0);
    {last}
}}
pub fn outer(v: &mut Vec<u16>, n: usize) -> Option<Vec<u8>> {{ helper(v, n) }}"
            )
        };
        let project = Project::new("allocation", "small-crate\n", &lib("Some(out)"));
        project.record_reviewed();
        project.write("src/lib.rs", &lib("drop(out); Some(vec![0; n])"));
        let text = project.run(&["--check"], 1);
        let new = "new:  small-crate: small_crate::helper -> alloc::raw_vec::handle_error \
                   (through alloc::vec::from_elem)";
        assert!(text.contains(new), "{text}");
        assert!(!text.contains("gone:"), "{text}");
    }

    #[test]
    fn what_the_compiler_inlines_changes_no_line() {
        let lib = |inline: &str| {
            format!(
                "#[inline({inline})]
fn helper(v: &mut Vec<u16>, w: &[u16], i: usize) {{ v.push(w[i]); v.extend_from_slice(&w[i..]); }}
pub fn outer(v: &mut Vec<u16>, w: &[u16]) {{ helper(v, w, v.len()) }}"
            )
        };
        let project = Project::new("inlined", "small-crate\n", &lib("never"));
        let text = project.run(&[], 0);
        for call in ["push", "extend_from_slice"] {
            let line = format!(
                "small_crate::helper -> alloc::raw_vec::handle_error (through <alloc::vec::Vec>::{call})"
            );
            assert!(text.contains(&line), "{text}");
        }
        assert!(!text.contains("small_crate::outer -> "), "{text}");
        project.record_reviewed();
        project.write("src/lib.rs", &lib("always"));
        project.run(&["--check"], 0);
    }

    #[test]
    fn a_build_without_debug_information_is_no_pass() {
        let project = Project::new("debug", "small-crate\n", "pub fn a() {}");
        fs::create_dir_all(project.0.join(".cargo")).unwrap();
        project.write(".cargo/config.toml", "[build]\nrustflags = [\"-Cdebuginfo=0\"]\n");
        assert!(project.run(&[], 2).contains("no debug information"));
    }

    #[test]
    fn an_entry_point_can_be_left_out_by_name() {
        let lib = "pub fn a(v: &[u8], i: usize) -> Vec<u8> { v[i..].to_vec() }";
        let crates = "not-listed: alloc::raw_vec::handle_error\nsmall-crate\n";
        let project = Project::new("unlisted", crates, lib);
        let text = project.run(&[], 0);
        assert!(text.contains("small_crate::a -> core::slice::index::slice_index_fail"), "{text}");
        assert!(!text.contains("handle_error"), "{text}");
    }

    #[test]
    fn an_entry_point_can_be_left_out_of_one_build_alone() {
        let lib = "pub fn a(v: &[u8], i: usize) -> Vec<u8> { v[i..].to_vec() }";
        let crates = "small-crate except=alloc::raw_vec::handle_error except=none\n\
                      small-crate features=more\n";
        let project = Project::new("except", crates, lib);
        let text = project.run(&[], 0);
        assert!(text.contains("small-crate: small_crate::a -> core::slice::"), "{text}");
        assert!(!text.contains("small-crate: small_crate::a -> alloc::"), "{text}");
        assert!(text.contains("features=more: small_crate::a -> alloc::raw_vec::"), "{text}");
    }

    #[test]
    fn features_and_binaries_are_builds_of_their_own() {
        let lib = "#[cfg(feature = \"more\")]\npub fn more(v: &[u8], i: usize) -> u8 { v[i] }
pub fn less() {}";
        let crates = "small-crate\nsmall-crate features=more\nsmall-crate bin=small-tool\n";
        let project = Project::new("builds", crates, lib);
        project.write(
            "Cargo.toml",
            &format!("{MANIFEST}codegen-units = 16\nlto = true\nincremental = true\n\n[[bin]]\nname = \"small-tool\"\npath = \"src/tool.rs\"\n"),
        );
        project.write("src/tool.rs", "fn main() { std::process::exit(3) }");
        let text = project.run(&[], 0);
        assert!(text.contains("small-crate features=more: small_crate::more -> "), "{text}");
        assert!(!text.contains("small-crate: small_crate::more"), "{text}");
        assert!(text.contains("small-crate bin=small-tool: small_tool::main -> "), "{text}");
    }

    #[test]
    fn a_list_that_cannot_be_made_is_no_pass() {
        let generic = "pub fn first<T: Copy>(v: &[T]) -> T { v[0] }";
        let project = Project::new("cannot", "small-crate\n", generic);
        assert!(project.run(&[], 2).contains("has no function of small_crate"));
        project.write("src/lib.rs", "pub fn broken( {}");
        assert!(project.run(&[], 2).contains("failed (exit status: 101)"));
        project.write("tools/panic-crates.txt", "# none\n");
        assert!(project.run(&[], 2).contains("names no crate"));
        assert!(project.run(&["--chekc"], 2).contains("usage: panic-sites"));
    }
}

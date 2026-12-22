//! Small checks of a Rust tree that no compiler or lint makes, each a step of a project's gate.
//! README.md says what each one enforces.

mod constants;
mod floor;
mod hidden;
mod lex;
mod manifests;
mod reviews;
mod tree;

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use support::{Stop, say};

const USAGE: &str = "\
usage: rust-checks <check> [argument...], at the root of the project
  constants [--strict] [pathspec...]
      every constant set from a literal has a comment saying what it is and why (CD-9); a string of
      three words or more needs one only with --strict
  hidden-chars [--binary <pathspec>]... [pathspec...]
      no file holds an invisible character that is not written as an escape (CD-7); one that a
      --binary pathspec matches is passed over if it holds a NUL and is not UTF-8
  workspace-lints
      every member inherits the workspace's lints, and only the root sets a profile (LN-1)
  test-floor [--record] [nextest argument...]
      no test binary has fewer tests than tools/test-floor.txt says, or none unrecorded (TS-8)
  tool-reviews <file> <text before the commit>
      the commit a tool is pinned at in the file has a review in docs/tool-reviews.md (AD-7)
A pathspec is git's: ':!crates/generated' leaves a directory out.
exit status: 0 nothing found, 1 findings, 2 the check could not be made";

const FLOOR: &str = "tools/test-floor.txt";
const REVIEWS: &str = "docs/tool-reviews.md";

fn read(path: &Path) -> Result<String, Stop> {
    fs::read_to_string(path).map_err(Stop::io("reading", path))
}

/// Cargo's own directories of code that is never in a product.
fn is_test_path(path: &Path) -> bool {
    path.iter().any(|part| ["tests", "benches"].iter().any(|name| part == *name))
}

/// Where `mod name;` in the file `parent` may keep its code.
fn module_files(parent: &Path, name: &str) -> [PathBuf; 2] {
    let stem = parent.file_stem().unwrap_or_default();
    let mut dir = parent.with_file_name("");
    if !["lib", "main", "mod"].iter().any(|root| stem == *root) {
        dir.push(stem);
    }
    [dir.join(format!("{name}.rs")), dir.join(name).join("mod.rs")]
}

/// Takes `flag` off the front of the arguments, and says whether it was there.
fn flag<'a>(args: &'a [String], flag: &str) -> (bool, &'a [String]) {
    match args {
        [first, rest @ ..] if first == flag => (true, rest),
        _ => (false, args),
    }
}

fn constants(args: &[String]) -> Result<bool, Stop> {
    let (is_strict, pathspecs) = flag(args, "--strict");
    let mut sources = Vec::new();
    let mut tests = BTreeSet::new();
    for path in tree::files(pathspecs)? {
        if path.extension().is_none_or(|extension| extension != "rs") || is_test_path(&path) {
            continue;
        }
        let source = read(&path)?;
        for name in constants::test_modules(&source) {
            tests.extend(module_files(&path, &name));
        }
        if !constants::is_test_file(&source) {
            sources.push((path, source));
        }
    }
    sources.retain(|(path, _)| !tests.contains(path));
    if sources.is_empty() {
        return Err(Stop::new("constants: no Rust source to read"));
    }
    let mut findings = Vec::new();
    for (path, source) in &sources {
        for constants::Finding { line, name } in constants::unexplained(source, is_strict) {
            let path = path.display();
            findings
                .push(format!("{path}:{line}: {name} has no comment saying what it is and why"));
        }
    }
    report(&findings, &format!("constants finished: {} files read", sources.len()))
}

fn hidden_chars(args: &[String]) -> Result<bool, Stop> {
    let mut pathspecs = args;
    let mut binary = BTreeSet::new();
    while let (true, rest) = flag(pathspecs, "--binary") {
        let Some((pathspec, rest)) = rest.split_first() else {
            return Err(Stop::new("hidden-chars: --binary needs a pathspec"));
        };
        binary.extend(tree::files(std::slice::from_ref(pathspec))?);
        pathspecs = rest;
    }
    let files = tree::files(pathspecs)?;
    let mut findings = Vec::new();
    let mut read = 0_usize;
    for path in &files {
        let bytes = fs::read(path).map_err(Stop::io("reading", path))?;
        if binary.contains(path) && hidden::is_binary(&bytes) {
            continue;
        }
        read = read.saturating_add(1);
        let path = path.display();
        findings.extend(hidden::find(&bytes).into_iter().map(|finding| match finding {
            hidden::Finding::Character { line, code } => {
                format!("{path}:{line}: a literal U+{code:04X}; write it as an escape")
            }
            hidden::Finding::NotUtf8 => format!("{path}: not UTF-8, so it cannot be judged"),
        }));
    }
    if read == 0 {
        return Err(Stop::new("hidden-chars: no file to read"));
    }
    report(&findings, &format!("hidden-chars finished: {read} files read"))
}

fn workspace_lints() -> Result<bool, Stop> {
    let (members, root) = manifests::members()?;
    let mut findings = Vec::new();
    for path in &members {
        for problem in manifests::problems(&read(path)?, manifests::is_root(path, &root)) {
            findings.push(format!("{}: {problem}", path.display()));
        }
    }
    report(&findings, &format!("workspace-lints finished: {} members", members.len()))
}

/// What nextest lists, built with the gate's own arguments.
fn list(list_type: &str, args: &[String]) -> Result<String, Stop> {
    let mut command = Command::new("cargo");
    command.args(["nextest", "list", "--locked", "--message-format", "oneline", "--list-type"]);
    let output = command
        .arg(list_type)
        .args(args)
        .output()
        .map_err(|error| Stop::new(format!("could not run cargo: {error}")))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(Stop::new(format!("{command:?} failed: {}", message.trim())));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn test_floor(args: &[String]) -> Result<bool, Stop> {
    let (is_record, args) = flag(args, "--record");
    let path = Path::new(FLOOR);
    // Read before the build, so that a missing file costs seconds.
    let floor = if is_record && !path.exists() { String::new() } else { read(path)? };
    // The full list leaves out a binary with nothing to run, so the binaries are asked for as well.
    let listing =
        floor::Listing { binaries: list("binaries-only", args)?, tests: list("full", args)? };
    let count: usize = floor::counts(&listing).values().sum();
    if count == 0 {
        return Err(Stop::new("test-floor: nextest listed no test to run"));
    }
    if is_record {
        fs::write(path, floor::record(&listing, &floor)).map_err(Stop::io("writing", path))?;
        return say(&format!("test-floor: {FLOOR} written")).map(|()| true);
    }
    report(&floor::problems(&listing, &floor), &format!("test-floor finished: {count} tests"))
}

fn tool_reviews(file: &str, marker: &str) -> Result<bool, Stop> {
    let text = read(Path::new(file))?;
    let pins = reviews::pins(&text, marker);
    if pins.is_empty() {
        return Err(Stop::new(format!("tool-reviews: {file} does not hold \"{marker}\"")));
    }
    let record = read(Path::new(REVIEWS))?;
    let judge = |pin: &Result<&str, &str>| match pin {
        Ok(commit) => {
            reviews::missing(&record, commit).map(|lack| format!("{file}: {REVIEWS} {lack}"))
        }
        Err(word) => Some(format!("{file}: \"{marker}{word}\" is not a full commit hash")),
    };
    let findings: Vec<String> = pins.iter().filter_map(judge).collect();
    report(&findings, &format!("tool-reviews finished: {} pins", pins.len()))
}

/// Prints the findings, or the line that says the check ran to its end and found none.
fn report(findings: &[String], finished: &str) -> Result<bool, Stop> {
    for finding in findings {
        say(finding)?;
    }
    if findings.is_empty() {
        say(finished)?;
    }
    Ok(findings.is_empty())
}

fn run(args: &[String]) -> Result<bool, Stop> {
    match args {
        [help] if help == "--help" => say(USAGE).map(|()| true),
        [check, args @ ..] if check == "constants" => constants(args),
        [check, args @ ..] if check == "hidden-chars" => hidden_chars(args),
        [check] if check == "workspace-lints" => workspace_lints(),
        [check, args @ ..] if check == "test-floor" => test_floor(args),
        [check, file, marker] if check == "tool-reviews" && !marker.is_empty() => {
            tool_reviews(file, marker)
        }
        _ => Err(Stop::new(format!("cannot read the arguments\n{USAGE}"))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    support::exit("rust-checks", run(&args))
}

//! Lists every call to a function that never returns which a release build keeps in the crates that
//! read outside data, and compares the list with a reviewed record (AD-2). README.md says how a
//! project uses it.

mod ir;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::iter;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use support::{Stop, remove_file, say};

const USAGE: &str = "\
usage: panic-sites [--check | --record]
  Run it at the workspace's root, where tools/panic-crates.txt is. Alone, it prints the list.
  --check   compare the list with docs/panic-sites.txt
  --record  write the list there, under the comment already at its top, with
            unreviewed: before each line it adds, which --check refuses until that is taken away
exit status: 0 as recorded, 1 the lists differ, 2 the list could not be made";

const CRATES: &str = "tools/panic-crates.txt";
const RECORD: &str = "docs/panic-sites.txt";
/// Stands before a line `--record` added, until the person who reviewed it takes it away.
const UNREVIEWED: &str = "unreviewed: ";
/// A target directory of its own, since each crate is cleaned out of it on every run.
const TARGET: &str = ".cache/panic-sites";

/// Reads the crate list: the builds, and the entry points its `not-listed:` lines name.
fn parse(list: &str) -> Result<(Vec<Entry>, BTreeSet<&str>), Stop> {
    let mut crates = Vec::new();
    let mut unlisted = BTreeSet::new();
    for line in entries(list) {
        match line.strip_prefix("not-listed:") {
            Some(entry) => drop(unlisted.insert(entry.trim())),
            None => crates.push(Entry::parse(line)?),
        }
    }
    if crates.is_empty() {
        return Err(Stop::new(format!("{CRATES} names no crate")));
    }
    Ok((crates, unlisted))
}

/// One line of the crate list: `package [bin=name] [features=a,b] [all] [except=entry]...`.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    package: String,
    bin: Option<String>,
    features: Option<String>,
    /// Every function the build holds, not only what the listed crates' own functions reach.
    all: bool,
    /// Entry points left out of this build's list alone.
    except: BTreeSet<String>,
}

impl Entry {
    fn parse(line: &str) -> Result<Self, Stop> {
        let mut words = line.split_whitespace();
        let mut entry = Self {
            package: words.next().unwrap_or_default().to_owned(),
            bin: None,
            features: None,
            all: false,
            except: BTreeSet::new(),
        };
        for word in words {
            match word.split_once('=') {
                Some(("bin", name)) if !name.is_empty() => entry.bin = Some(name.to_owned()),
                Some(("features", list)) if !list.is_empty() => {
                    entry.features = Some(list.to_owned());
                }
                Some(("except", name)) if !name.is_empty() => {
                    entry.except.insert(name.to_owned());
                }
                None if word == "all" => entry.all = true,
                _ => return Err(Stop::new(format!("{CRATES}: cannot read \"{word}\" in: {line}"))),
            }
        }
        Ok(entry)
    }

    /// What names this build in the record.
    fn label(&self) -> String {
        let mut label = self.package.clone();
        for (key, value) in [("bin", &self.bin), ("features", &self.features)] {
            if let Some(value) = value {
                label = format!("{label} {key}={value}");
            }
        }
        label
    }

    /// The crate as symbols spell it.
    fn ident(&self) -> String {
        self.bin.as_ref().unwrap_or(&self.package).replace('-', "_")
    }

    /// Builds the crate and reads its sites; `own` is every listed crate, as symbols spell it.
    fn sites(&self, root: &Path, own: &[String]) -> Result<BTreeSet<ir::Site>, Stop> {
        let label = self.label();
        let target = root.join(TARGET);
        let ir = target.join("crate.ll");
        let incremental = target.join("incremental");
        remove_file(&ir)?;
        remove_dir(&incremental)?;
        let package = ["--release", "--locked", "--quiet", "--package", &self.package];
        // Cargo runs no compiler, and so writes no IR, for a crate it holds fresh.
        cargo(root, &target, Command::new("cargo").arg("clean").args(package))?;
        let mut build = Command::new("cargo");
        build.arg("rustc").args(package);
        match &self.bin {
            Some(name) => build.args(["--bin", name]),
            None => build.arg("--lib"),
        };
        if let Some(features) = &self.features {
            build.args(["--features", features]);
        }
        build.arg("--").arg(flag("--emit=llvm-ir=", &ir));
        // An optimized build leaves a small function out of its own crate, for the callers to
        // compile, so its panics would be in no list. An incremental build does not. One codegen
        // unit then keeps the inlining that incremental's many would lose.
        build.arg(flag("-Cincremental=", &incremental)).arg("-Ccodegen-units=1");
        // Which function each call was written in, however it was inlined.
        build.arg("-Cdebuginfo=line-tables-only");
        cargo(root, &target, &mut build)?;

        let text = fs::read_to_string(&ir).map_err(Stop::io("reading", &ir))?;
        let module = ir::read(&text, own).ok_or_else(|| {
            Stop::new(format!(
                "{label}: its build has no debug information; do RUSTFLAGS turn it off?"
            ))
        })?;
        let ident = self.ident();
        // A crate of generic code alone compiles to nothing until another crate uses it.
        if !module.has(&ident) {
            return Err(Stop::new(format!(
                "{label}: its release build has no function of {ident}; list the crate that uses it"
            )));
        }
        Ok(module.sites(self.all))
    }
}

fn flag(name: &str, path: &Path) -> OsString {
    let mut flag = OsString::from(name);
    flag.push(path);
    flag
}

fn remove_dir(path: &Path) -> Result<(), Stop> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Stop::io("removing", path)(error)),
        Ok(()) | Err(_) => Ok(()),
    }
}

fn cargo(root: &Path, target: &Path, command: &mut Command) -> Result<(), Stop> {
    let status = command
        .current_dir(root)
        .env("CARGO_TARGET_DIR", target)
        .stdin(Stdio::null())
        .status()
        .map_err(|error| Stop::new(format!("could not run cargo: {error}")))?;
    if status.success() {
        return Ok(());
    }
    Err(Stop::new(format!("{command:?} failed ({status})")))
}

fn read(path: &Path) -> Result<String, Stop> {
    fs::read_to_string(path).map_err(Stop::io("reading", path))
}

/// The lines that are neither comments nor blank.
fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.starts_with('#') && !line.trim().is_empty())
}

/// The recorded lines without their marks, and those of them that have one.
fn recorded(text: &str) -> (BTreeSet<&str>, BTreeSet<&str>) {
    let marked: BTreeSet<_> =
        entries(text).filter_map(|line| line.strip_prefix(UNREVIEWED)).collect();
    let all = entries(text).map(|line| line.strip_prefix(UNREVIEWED).unwrap_or(line)).collect();
    (all, marked)
}

/// The comment at the top, and each one further down by the line it stands over ("" for none).
fn notes(text: &str) -> (Vec<&str>, BTreeMap<&str, Vec<&str>>) {
    let mut lines = text.lines().peekable();
    let top = iter::from_fn(|| lines.next_if(|line| line.starts_with('#'))).collect();
    let mut notes = BTreeMap::<_, Vec<_>>::new();
    let mut note = Vec::new();
    for line in lines.filter(|line| !line.trim().is_empty()) {
        if line.starts_with('#') {
            note.push(line);
        } else if !note.is_empty() {
            let line = line.strip_prefix(UNREVIEWED).unwrap_or(line);
            notes.entry(line).or_default().append(&mut note);
        }
    }
    if !note.is_empty() {
        notes.insert("", note);
    }
    (top, notes)
}

fn run(args: &[String]) -> Result<bool, Stop> {
    let mode = match args {
        [] => "",
        [mode] if ["--check", "--record"].contains(&mode.as_str()) => mode,
        [help] if help == "--help" => return say(USAGE).map(|()| true),
        _ => return Err(Stop::new(format!("cannot read the arguments\n{USAGE}"))),
    };
    let root = env::current_dir().map_err(Stop::io("finding", Path::new(".")))?;
    let list = read(&root.join(CRATES))?;
    let (crates, unlisted) = parse(&list)?;
    let own: Vec<String> = crates.iter().map(Entry::ident).collect();
    // Read before the builds, so that a missing record costs seconds.
    let path = root.join(RECORD);
    let record = if mode == "--check" { read(&path)? } else { String::new() };
    let target = root.join(TARGET);
    fs::create_dir_all(&target).map_err(Stop::io("making", &target))?;

    let mut found = BTreeSet::new();
    for build in &crates {
        let label = build.label();
        for ir::Site { function, entry, through } in build.sites(&root, &own)? {
            if !unlisted.contains(entry.as_str()) && !build.except.contains(&entry) {
                let through = through.map_or_else(String::new, |name| format!(" (through {name})"));
                found.insert(format!("{label}: {function} -> {entry}{through}"));
            }
        }
    }
    match mode {
        "--check" => {
            let found: BTreeSet<&str> = found.iter().map(String::as_str).collect();
            let (recorded, marked) = recorded(&record);
            let new: Vec<_> = found.difference(&recorded).collect();
            let gone: Vec<_> = recorded.difference(&found).collect();
            let unreviewed: Vec<_> = marked.intersection(&found).collect();
            for line in &new {
                say(&format!("new:  {line}"))?;
            }
            for line in &gone {
                say(&format!("gone: {line}"))?;
            }
            for line in &unreviewed {
                say(&format!("{UNREVIEWED}{line}"))?;
            }
            if !(new.is_empty() && gone.is_empty()) {
                say("panic-sites: remove each new panic, or run panic-sites --record")?;
            }
            if !unreviewed.is_empty() {
                say(&format!(
                    "panic-sites: remove each unreviewed panic, or say in {RECORD} why it is \
                     acceptable and take its mark away"
                ))?;
            }
            if !(new.is_empty() && gone.is_empty() && unreviewed.is_empty()) {
                return Ok(false);
            }
        }
        "--record" => {
            let old = if path.exists() { read(&path)? } else { String::new() };
            let (before, marked) = recorded(&old);
            let (top, notes) = notes(&old);
            let orphans: Vec<_> =
                notes.iter().filter(|(line, _)| !found.contains(**line)).collect();
            for (line, note) in &orphans {
                say(&format!("{}\n  stood over: {line}", note.join("\n")))?;
            }
            if !orphans.is_empty() {
                return Err(Stop::new(format!(
                    "nothing recorded: move or delete each note above in {RECORD}, whose line is \
                     gone, and record again"
                )));
            }
            let mut text = String::new();
            for line in &top {
                text.extend([line, "\n"]);
            }
            // Else a note over the first line would join the comment at the top.
            if !top.is_empty() && found.first().is_some_and(|line| notes.contains_key(&**line)) {
                text.push('\n');
            }
            let mut unreviewed = 0_usize;
            for line in found.iter().map(String::as_str) {
                for note in notes.get(line).into_iter().flatten() {
                    text.extend([note, "\n"]);
                }
                if !before.contains(line) || marked.contains(line) {
                    text.push_str(UNREVIEWED);
                    unreviewed = unreviewed.saturating_add(1);
                }
                text.extend([line, "\n"]);
            }
            fs::write(&path, text).map_err(Stop::io("writing", &path))?;
            say(&format!("panic-sites: lines marked unreviewed in {RECORD}: {unreviewed}"))?;
        }
        _ => {
            for line in &found {
                say(line)?;
            }
        }
    }
    say(&format!("panic-sites finished: {} in {} builds", found.len(), crates.len()))?;
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    support::exit("panic-sites", run(&args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crate_line_is_read_whole_or_refused() {
        let entry = Entry::parse("a-b features=x,y all").unwrap();
        assert_eq!(entry.label(), "a-b features=x,y");
        assert!(entry.all);
        assert_eq!(Entry::parse("c bin=d").unwrap().bin.as_deref(), Some("d"));
        for line in ["a al", "a bin=", "a feature=x", "a except="] {
            assert!(Entry::parse(line).unwrap_err().to_string().contains("cannot read"), "{line}");
        }
    }
}

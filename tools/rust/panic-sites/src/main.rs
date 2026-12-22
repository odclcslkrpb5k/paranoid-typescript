//! Lists every call to a function that never returns which a release build keeps in the crates that
//! read outside data, and compares the list with a reviewed record (AD-2). README.md says how a
//! project uses it.

mod ir;

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use support::{Stop, remove_file, say};

const USAGE: &str = "\
usage: panic-sites [--check | --record]
  Run it at the workspace's root, where tools/panic-crates.txt is. Alone, it prints the list.
  --check   compare the list with docs/panic-sites.txt
  --record  write the list there, under the comment already at its top
exit status: 0 as recorded, 1 the lists differ, 2 the list could not be made";

const CRATES: &str = "tools/panic-crates.txt";
const RECORD: &str = "docs/panic-sites.txt";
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

/// One line of the crate list: `package [bin=name] [features=a,b] [all]`.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    package: String,
    bin: Option<String>,
    features: Option<String>,
    /// Every function the build holds, not only those whose name has a listed crate in it.
    all: bool,
}

impl Entry {
    fn parse(line: &str) -> Result<Self, Stop> {
        let mut words = line.split_whitespace();
        let mut entry = Self {
            package: words.next().unwrap_or_default().to_owned(),
            bin: None,
            features: None,
            all: false,
        };
        for word in words {
            match word.split_once('=') {
                Some(("bin", name)) if !name.is_empty() => entry.bin = Some(name.to_owned()),
                Some(("features", list)) if !list.is_empty() => {
                    entry.features = Some(list.to_owned());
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
    fn sites(&self, root: &Path, own: &[String]) -> Result<ir::Module, Stop> {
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
        cargo(root, &target, &mut build)?;

        let text = fs::read_to_string(&ir).map_err(Stop::io("reading", &ir))?;
        let mut module = ir::read(&text);
        let ident = self.ident();
        // A crate of generic code alone compiles to nothing until another crate uses it.
        if !module.functions.iter().any(|name| ir::mentions(name, &ident)) {
            return Err(Stop::new(format!(
                "{label}: its release build has no function of {ident}; list the crate that uses it"
            )));
        }
        module.sites.retain(|site| {
            // A `no_mangle` name has no crate in it, and is the crate's own all the same.
            self.all
                || !site.function.contains("::")
                || own.iter().any(|ident| ir::mentions(&site.function, ident))
        });
        Ok(module)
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
    for entry in &crates {
        let label = entry.label();
        for ir::Site { function, entry } in entry.sites(&root, &own)?.sites {
            if !unlisted.contains(entry.as_str()) {
                found.insert(format!("{label}: {function} -> {entry}"));
            }
        }
    }
    match mode {
        "--check" => {
            let recorded: BTreeSet<String> = entries(&record).map(str::to_owned).collect();
            for line in found.difference(&recorded) {
                say(&format!("new:  {line}"))?;
            }
            for line in recorded.difference(&found) {
                say(&format!("gone: {line}"))?;
            }
            if found != recorded {
                say(
                    "panic-sites: remove each new panic, or review it and run panic-sites --record",
                )?;
                return Ok(false);
            }
        }
        "--record" => {
            let old = if path.exists() { read(&path)? } else { String::new() };
            let mut lines: Vec<&str> = old.lines().take_while(|l| l.starts_with('#')).collect();
            lines.extend(found.iter().map(String::as_str));
            let text = lines.join("\n") + "\n";
            fs::write(&path, text).map_err(Stop::io("writing", &path))?;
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
        for line in ["a al", "a bin=", "a feature=x"] {
            assert!(Entry::parse(line).unwrap_err().to_string().contains("cannot read"), "{line}");
        }
    }
}

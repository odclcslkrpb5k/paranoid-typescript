//! Runs the gate in the copy and reads what it said.

use std::ffi::OsString;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::copy::command;
use crate::grep;
use crate::table::{Plant, Table};
use support::Stop;

/// Names the plant in place, so that the gate's own `--applies-only` step can pass over it.
pub(crate) const PLANTED: &str = "PROVE_CHECKS_PLANTED";

/// How the gate announces a step: this, then the step's name.
const STEP: &[u8] = b"== ";

/// Lines that name a test without its having failed, as `cargo nextest` and `cargo test` print
/// them. A reason must not be met by a test that passed (TS-5).
const PASSING: [&str; 2] =
    [r"^ *(PASS|FLAKY|SLOW|START|SKIP|LEAK) .*\[", r"^test .* \.\.\. (ok|ignored)"];

/// Lines that every failure of a kind prints, whatever failed: the test runners' counts and
/// headings, rustc's and cargo's last words. A reason that one of them meets proves nothing.
const BOILERPLATE: &str = "\
thread 'a::b' (1234) panicked at a/b.rs:1:1:
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
assertion `left == right` failed
        FAIL [   0.004s] (1/1) a b::c
     Summary [   0.005s] 1 test run: 0 passed, 1 failed, 0 skipped
error: test run failed
test a::b ... FAILED
failures:
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
error: test failed, to rerun pass `--lib`
error: aborting due to 1 previous error
error: could not compile `a` (lib) due to 1 previous error
";

/// How the gate ended.
#[derive(Debug, Clone, Copy)]
pub(crate) enum End {
    Exited(ExitStatus),
    TimedOut,
}

/// One run of the gate: how it ended, the last step it reached, and that step's output.
#[derive(Debug)]
pub(crate) struct Run {
    pub(crate) end: End,
    pub(crate) step: String,
    output: PathBuf,
    ceiling: Duration,
}

/// A command of the project's, to be run in `copy`.
fn project_command(words: &[OsString], copy: &Path) -> Result<Command, Stop> {
    let Some((program, args)) = words.split_first() else {
        return Err(Stop::new("the gate has no command"));
    };
    let program = if program.as_bytes().contains(&b'/') {
        copy.join(program)
    } else {
        PathBuf::from(program)
    };
    let mut command = command(&program, copy);
    command
        .args(args)
        // The copy builds into its own directory, never one inherited from the tree (TS-8).
        .env("CARGO_TARGET_DIR", copy.join(".cache/target"))
        // Colour codes would sit between the words a reason looks for.
        .env("CARGO_TERM_COLOR", "never")
        .env_remove(PLANTED);
    Ok(command)
}

/// Runs the command of one quick step in `copy`. Returns what it printed if it failed.
pub(crate) fn try_quick_step(words: &[OsString], copy: &Path) -> Result<Option<String>, Stop> {
    let output = project_command(words, copy)?
        .output()
        .map_err(|error| Stop::new(format!("could not start {words:?}: {error}")))?;
    if output.status.success() {
        return Ok(None);
    }
    let printed = [output.stdout, output.stderr].concat();
    let printed = String::from_utf8_lossy(&printed);
    let lines: Vec<&str> = printed.lines().filter(|line| !line.trim().is_empty()).take(8).collect();
    Ok(Some(lines.join("\n      ")))
}

/// Runs the gate in `copy`, its output to `log`. What the last step printed goes beside the log,
/// less the lines that report something passing.
pub(crate) fn run(
    table: &Table,
    copy: &Path,
    planted: Option<&str>,
    log: &Path,
) -> Result<Run, Stop> {
    let out = File::create(log).map_err(Stop::io("creating", log))?;
    let err = out.try_clone().map_err(Stop::io("opening", log))?;
    let words: Vec<OsString> = table.gate.iter().map(OsString::from).collect();
    let mut gate = project_command(&words, copy)?;
    gate.stdout(out)
        .stderr(err)
        // A group of its own, so that everything the gate started can be ended with it.
        .process_group(0);
    if let Some(name) = planted {
        gate.env(PLANTED, name);
    }
    let mut child =
        gate.spawn().map_err(|error| Stop::new(format!("could not start {table:?}: {error}")))?;
    let end = wait(&mut child, table.ceiling);
    // Whatever the gate left running would hold ports, displays and locks the next plant needs.
    let ended = kill_group(child.id());
    let end = end?;
    ended?;
    if matches!(end, End::TimedOut) {
        child.wait().map_err(|error| Stop::new(format!("waiting for the gate: {error}")))?;
    }

    let text = fs::read(log).map_err(Stop::io("reading", log))?;
    let (step, body) = last_step(&text);
    let output = log.with_extension("step");
    fs::write(&output, body).map_err(Stop::io("writing", &output))?;
    let passing: Vec<&str> =
        PASSING.into_iter().chain(table.passing.iter().map(String::as_str)).collect();
    let kept = grep::lines_without(&passing, &output)?;
    fs::write(&output, kept).map_err(Stop::io("writing", &output))?;
    Ok(Run { end, step, output, ceiling: table.ceiling })
}

/// What to say of a gate that passed, but took more than four fifths of its ceiling: a busy or
/// slower machine would end it. The share leaves a quarter more time than this run took.
pub(crate) fn near_ceiling(took: Duration, ceiling: Duration) -> Option<String> {
    (took.saturating_mul(5) > ceiling.saturating_mul(4)).then(|| {
        format!(
            "that is close to its ceiling of {} s (ceiling-seconds), which a slower run would pass",
            ceiling.as_secs()
        )
    })
}

fn wait(child: &mut Child, ceiling: Duration) -> Result<End, Stop> {
    let started = Instant::now();
    loop {
        let status = child
            .try_wait()
            .map_err(|error| Stop::new(format!("waiting for the gate: {error}")))?;
        if let Some(status) = status {
            return Ok(End::Exited(status));
        }
        if started.elapsed() >= ceiling {
            return Ok(End::TimedOut);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Ends the process group `id` leads. That it has already ended is not an error.
fn kill_group(id: u32) -> Result<(), Stop> {
    command("bash", Path::new("/"))
        .args(["-c", "kill -KILL -- \"-$1\" 2>/dev/null || true", "kill", &id.to_string()])
        .stdout(Stdio::null())
        .status()
        .map(drop)
        .map_err(|error| Stop::new(format!("could not end the gate's processes: {error}")))
}

/// The name of the last step a log announces, and everything printed after that.
fn last_step(log: &[u8]) -> (String, &[u8]) {
    let mut step = String::new();
    let mut body = log;
    let mut rest = log;
    while !rest.is_empty() {
        let end = rest.iter().position(|&byte| byte == b'\n').unwrap_or(rest.len());
        let (line, after) = rest.split_at_checked(end).unwrap_or((rest, &[]));
        rest = after.strip_prefix(b"\n").unwrap_or(after);
        if let Some(name) = line.strip_prefix(STEP) {
            step = String::from(String::from_utf8_lossy(name).trim_end());
            body = rest;
        }
    }
    (step, body)
}

impl Run {
    pub(crate) fn passed(&self) -> bool {
        matches!(self.end, End::Exited(status) if status.success())
    }

    /// Why this run says nothing about the tree, if it was ended before it could.
    pub(crate) fn inconclusive(&self) -> Option<String> {
        match self.end {
            End::TimedOut => Some(format!(
                "inconclusive: the gate ran past its ceiling, still in \"{}\" after {} s \
                 (ceiling-seconds)",
                self.step,
                self.ceiling.as_secs()
            )),
            End::Exited(status) if status.code().is_none() => {
                Some(format!("inconclusive: the gate was killed in \"{}\" ({status})", self.step))
            }
            End::Exited(_) => None,
        }
    }

    /// Why this run does not prove the plant caught, or nothing if it does.
    pub(crate) fn objection(&self, plant: &Plant) -> Result<Option<String>, Stop> {
        if let Some(ended) = self.inconclusive() {
            return Ok(Some(ended));
        }
        if self.passed() {
            return Ok(Some("the gate passed".into()));
        }
        if self.step != plant.step {
            return Ok(Some(format!("failed at \"{}\", wanted \"{}\"", self.step, plant.step)));
        }
        if grep::first_match(&plant.reason, &self.output)?.is_none() {
            return Ok(Some(format!(
                "failed at \"{}\", but no line there matches /{}/",
                self.step, plant.reason
            )));
        }
        Ok(None)
    }

    /// The lines most likely to say what went wrong, for a console that keeps no files.
    pub(crate) fn excerpt(&self) -> Result<Vec<String>, Stop> {
        let text = fs::read(&self.output).map_err(Stop::io("reading", &self.output))?;
        let text = String::from_utf8_lossy(&text);
        let telling = |line: &&str| {
            line.starts_with("error")
                || ["panicked at", "FAIL", "TIMEOUT"].iter().any(|word| line.contains(word))
        };
        let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
        let tail = lines.len().saturating_sub(8);
        let mut kept: Vec<String> =
            lines.iter().take(tail).copied().filter(telling).take(12).map(str::to_owned).collect();
        kept.extend(lines.iter().skip(tail).map(|&line| line.to_owned()));
        Ok(kept)
    }
}

/// Refuses each reason that would be met by a failure of anything (TS-5), judged by trying it on
/// lines that say nothing in particular. `scratch` is a file to write those to.
pub(crate) fn refuse_empty_reasons(plants: &[Plant], scratch: &Path) -> Result<Vec<String>, Stop> {
    let mut sample = String::from("\n");
    for c in ('a'..='z').chain('A'..='Z').chain('0'..='9').chain(" .:-_/()[]`'\"".chars()) {
        sample.push(c);
        sample.push('\n');
    }
    sample.push_str(BOILERPLATE);
    fs::write(scratch, sample).map_err(Stop::io("writing", scratch))?;
    let mut refused = Vec::new();
    for plant in plants {
        if let Some(line) = grep::first_match(&plant.reason, scratch)? {
            refused.push(format!(
                "{}: the reason /{}/ would match any failure: it matches \"{line}\"",
                plant.name, plant.reason
            ));
        }
    }
    Ok(refused)
}

/// Refuses each reason the unplanted tree's passing gate already prints in the same step.
pub(crate) fn refuse_passing_reasons(
    table: &Table,
    plants: &[&Plant],
    log: &Path,
    scratch: &Path,
) -> Result<Vec<String>, Stop> {
    let text = fs::read(log).map_err(Stop::io("reading", log))?;
    let passing: Vec<&str> =
        PASSING.into_iter().chain(table.passing.iter().map(String::as_str)).collect();
    let mut refused = Vec::new();
    for plant in plants {
        let Some(body) = step_body(&text, &plant.step) else {
            refused.push(format!("{}: the gate has no step \"{}\"", plant.name, plant.step));
            continue;
        };
        fs::write(scratch, body).map_err(Stop::io("writing", scratch))?;
        let kept = grep::lines_without(&passing, scratch)?;
        fs::write(scratch, kept).map_err(Stop::io("writing", scratch))?;
        if let Some(line) = grep::first_match(&plant.reason, scratch)? {
            refused.push(format!(
                "{}: the reason /{}/ matches when nothing is planted: \"{line}\"",
                plant.name, plant.reason
            ));
        }
    }
    Ok(refused)
}

/// What a log holds between the step named `wanted` and the next one.
fn step_body(log: &[u8], wanted: &str) -> Option<Vec<u8>> {
    let mut body: Option<Vec<u8>> = None;
    let mut inside = false;
    for line in log.split_inclusive(|&byte| byte == b'\n') {
        if let Some(name) = line.strip_prefix(STEP) {
            inside = String::from_utf8_lossy(name).trim_end() == wanted;
            if inside {
                body.get_or_insert_default();
            }
        } else if inside {
            body.get_or_insert_default().extend_from_slice(line);
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_step_is_the_one_that_failed() {
        let (step, body) = last_step(b"\n== one\nfine\n\n== two (x)\nbad\nworse");
        assert_eq!((step.as_str(), body), ("two (x)", &b"bad\nworse"[..]));
        assert_eq!(last_step(b"no step\n"), (String::new(), &b"no step\n"[..]));
    }

    #[test]
    fn a_step_ends_where_the_next_begins() {
        let log = b"a\n== one\nb\n== two\nc\n";
        assert_eq!(step_body(log, "one"), Some(b"b\n".to_vec()));
        assert_eq!(step_body(log, "two"), Some(b"c\n".to_vec()));
        assert_eq!(step_body(log, "three"), None);
    }
}

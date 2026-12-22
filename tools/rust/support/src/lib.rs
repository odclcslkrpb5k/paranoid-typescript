//! What every tool here shares: how it reports, and how it says that it could not.

use std::fmt;
use std::fs;
use std::io::{self, ErrorKind, Write as _};
use std::path::Path;
use std::process::ExitCode;

/// Why the run stopped before it could judge, which is never a finding (SH-11). The process
/// exits 2.
#[derive(Debug)]
pub struct Stop(String);

impl Stop {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// For `map_err`: what was being done to which path when the system refused.
    pub fn io(doing: &str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        let context = format!("{doing} {}", path.display());
        move |error| Self(format!("{context}: {error}"))
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Prints one line, and fails the run if nobody can read it.
///
/// # Errors
/// When stdout cannot be written.
pub fn say(line: &str) -> Result<(), Stop> {
    writeln!(io::stdout(), "{line}")
        .map_err(|error| Stop::new(format!("could not write to stdout: {error}")))
}

/// Removes a file that may not be there.
///
/// # Errors
/// When it is there and cannot be removed.
pub fn remove_file(path: &Path) -> Result<(), Stop> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Stop::io("removing", path)(error)),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// The exit status of a finished tool: 0 for nothing found, 1 for a finding, 2 for a run that
/// could not judge, whose reason goes to stderr.
#[must_use = "main returns it, or the tool's answer is lost"]
pub fn exit(tool: &str, outcome: Result<bool, Stop>) -> ExitCode {
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(stop) => {
            // Nothing is left to tell if stderr is closed too; the status still says it.
            drop(writeln!(io::stderr(), "{tool}: {stop}"));
            ExitCode::from(2)
        }
    }
}

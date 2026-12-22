//! Extended regular expressions, by the system's own `grep`: the dialect every plant table is
//! already written in, and no dependency.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::stop::Stop;

fn grep(args: &[&str], file: &Path) -> Result<Option<Vec<u8>>, Stop> {
    let output = Command::new("grep")
        // Bytes, not characters: a log may hold anything, and must not be skipped as binary.
        .env("LC_ALL", "C")
        .arg("-aE")
        .args(args)
        .arg("--")
        .arg(file)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| Stop::new(format!("could not run grep: {error}")))?;
    match output.status.code() {
        Some(0) => Ok(Some(output.stdout)),
        Some(1) => Ok(None),
        _ => Err(Stop::new(format!(
            "grep {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
    }
}

/// The first line of `file` the pattern matches.
pub(crate) fn first_match(pattern: &str, file: &Path) -> Result<Option<String>, Stop> {
    let found = grep(&["-m1", "-e", pattern], file)?;
    Ok(found.map(|line| String::from_utf8_lossy(&line).trim_end().to_owned()))
}

/// Every line of `file` that none of the patterns matches.
pub(crate) fn lines_without(patterns: &[&str], file: &Path) -> Result<Vec<u8>, Stop> {
    let mut args = vec!["-v"];
    for pattern in patterns {
        args.extend(["-e", pattern]);
    }
    Ok(grep(&args, file)?.unwrap_or_default())
}

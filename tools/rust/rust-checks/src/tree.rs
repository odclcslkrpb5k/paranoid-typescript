//! The files a check reads: what git tracks, and what it would.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use support::Stop;

/// The regular files below the current directory that match git's `pathspecs`, all if there are
/// none. New files that git does not ignore are included, and a symbolic link is not followed.
pub(crate) fn files(pathspecs: &[String]) -> Result<Vec<PathBuf>, Stop> {
    let mut command = Command::new("git");
    command.args(["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--"]);
    let output = command
        .args(pathspecs)
        .output()
        .map_err(|error| Stop::new(format!("could not run git: {error}")))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(Stop::new(format!("{command:?}: {}", message.trim())));
    }
    let listed = String::from_utf8(output.stdout)
        .map_err(|error| Stop::new(format!("a file's name is not UTF-8: {error}")))?;
    let names: BTreeSet<&str> = listed.split_terminator('\0').collect();
    let regular = |path: &Path| fs::symlink_metadata(path).is_ok_and(|found| found.is_file());
    Ok(names.into_iter().map(PathBuf::from).filter(|path| regular(path)).collect())
}

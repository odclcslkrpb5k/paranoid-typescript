//! LN-1: the workspace's lints and profiles reach every member.

use std::path::{Path, PathBuf};
use std::process::Command;

use support::Stop;

/// The manifests of the workspace's members, and the workspace's root, as cargo sees them.
pub(crate) fn members() -> Result<(Vec<PathBuf>, PathBuf), Stop> {
    let mut command = Command::new("cargo");
    command.args(["metadata", "--no-deps", "--offline", "--format-version", "1"]);
    let output =
        command.output().map_err(|error| Stop::new(format!("could not run cargo: {error}")))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let manifests = values(&text, "manifest_path");
    let root = values(&text, "workspace_root").pop();
    match root {
        Some(root) if output.status.success() && !manifests.is_empty() => Ok((manifests, root)),
        _ => {
            let message = String::from_utf8_lossy(&output.stderr);
            Err(Stop::new(format!("{command:?} ({}): {}", output.status, message.trim())))
        }
    }
}

/// The paths cargo's JSON gives for a key. It writes no space around the colon.
fn values(json: &str, key: &str) -> Vec<PathBuf> {
    let start = format!("\"{key}\":\"");
    json.split(&start)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(PathBuf::from)
        .collect()
}

/// What is wrong with one member's manifest.
pub(crate) fn problems(manifest: &str, is_root: bool) -> Vec<&'static str> {
    let mut problems = Vec::new();
    let mut table = String::new();
    let mut inherits = false;
    let mut has_profile = false;
    for line in manifest.lines() {
        // No key or table looked for here can hold a quote or a hash.
        let line: String = line.split('#').next().unwrap_or_default().split_whitespace().collect();
        if let Some(name) = line.strip_prefix('[') {
            name.trim_end_matches(']').clone_into(&mut table);
            has_profile |= table == "profile" || table.starts_with("profile.");
        } else {
            inherits |= (table == "lints" && line == "workspace=true")
                || (table.is_empty() && line == "lints.workspace=true");
        }
    }
    if !inherits {
        problems.push("has no \"[lints] workspace = true\", so no workspace lint reaches it");
    }
    if has_profile && !is_root {
        problems.push("sets a profile, which cargo ignores outside the workspace's root");
    }
    problems
}

/// Whether a manifest is the one at the workspace's root.
pub(crate) fn is_root(manifest: &Path, root: &Path) -> bool {
    manifest.parent() == Some(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lints_are_inherited_only_by_the_table_that_says_so() {
        for good in [
            "[lints]\nworkspace = true",
            "lints.workspace=true\n[package]",
            "[ lints ] # a\n workspace  = true # b",
        ] {
            assert_eq!(problems(good, false), [""; 0], "{good}");
        }
        for bad in [
            "",
            "[dependencies]\nworkspace = true",
            "[lints]\n# workspace = true",
            "[lints]\nworkspace = false",
            "[a]\nlints.workspace = true",
            "[lints]\n[b]\nworkspace = true",
        ] {
            assert_eq!(problems(bad, false).len(), 1, "{bad}");
        }
    }

    #[test]
    fn a_profile_belongs_at_the_root() {
        let manifest = "[lints]\nworkspace = true\n[profile.release]\nlto = true";
        assert_eq!(problems(manifest, false).len(), 1);
        assert_eq!(problems(manifest, true), [""; 0]);
    }
}

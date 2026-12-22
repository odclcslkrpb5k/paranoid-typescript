//! `tools/plants.sh`: the bugs themselves, one bash function each.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::copy::command;
use crate::stop::Stop;
use crate::table::Table;

const PREFIX: &str = "plant_";

/// The file of plants, as it was when the run began: a full run takes hours, and an edit made
/// meanwhile must not reach it.
#[derive(Debug)]
pub(crate) struct Plants {
    script: PathBuf,
}

impl Plants {
    pub(crate) fn new(script: PathBuf) -> Self {
        Self { script }
    }

    fn bash(&self, code: &str, argument: &str, dir: &Path) -> Result<Output, Stop> {
        // Strict mode on both sides of the source, so that a plant whose second command fails
        // does not count as planted (SH-14).
        let code = format!("set -euo pipefail; IFS=$'\\n\\t'; source \"$1\"; {code}");
        command("bash", dir)
            .args(["-c", &code, "plants"])
            .arg(&self.script)
            .arg(argument)
            .output()
            .map_err(|error| Stop::new(format!("could not run bash: {error}")))
    }

    /// Plants with no function and functions with no plant, each a control nobody is proving.
    pub(crate) fn mismatches(&self, table: &Table, dir: &Path) -> Result<Vec<String>, Stop> {
        let output = self.bash("declare -F", "", dir)?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            return Err(Stop::new(format!("tools/plants.sh does not load: {}", message.trim())));
        }
        let listing = String::from_utf8_lossy(&output.stdout);
        let functions: BTreeSet<&str> = listing
            .lines()
            .filter_map(|line| line.strip_prefix("declare -f ")?.strip_prefix(PREFIX))
            .collect();
        let named: BTreeSet<&str> = table.plants.iter().map(|plant| plant.name.as_str()).collect();
        let mut found: Vec<String> = named
            .difference(&functions)
            .map(|name| format!("{name}: tools/plants.sh has no function {PREFIX}{name}"))
            .collect();
        found.extend(
            functions
                .difference(&named)
                .map(|name| format!("{name}: planted by no line of tools/plants.txt")),
        );
        Ok(found)
    }

    /// Runs one plant in the copy. Returns what it said if it failed.
    pub(crate) fn plant(&self, name: &str, copy: &Path) -> Result<Option<String>, Stop> {
        let output = self.bash("\"$2\"", &format!("{PREFIX}{name}"), copy)?;
        if output.status.success() {
            return Ok(None);
        }
        let message = String::from_utf8_lossy(&output.stderr);
        Ok(Some(format!("the plant itself failed ({}): {}", output.status, message.trim())))
    }
}

//! `tools/plants.txt`: which plants there are, and what the gate must say to each.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use support::Stop;

/// Long enough for a cold build and a full gate, short enough that a plant which makes the gate
/// hang costs minutes and not the night. A project sets its own with `ceiling-seconds:`.
const DEFAULT_CEILING: Duration = Duration::from_mins(20);

/// In a quick step's command, the place of the files it is to look at.
const CHANGED: &str = "{changed}";

#[derive(Debug)]
pub(crate) struct Plant {
    pub(crate) name: String,
    /// The gate step that must fail, as its `== ` line names it.
    pub(crate) step: String,
    /// The extended regular expression a line of that step's output must match.
    pub(crate) reason: String,
}

/// A gate step quick enough to try on every planted tree without running the gate.
#[derive(Debug)]
pub(crate) struct QuickStep {
    pub(crate) step: String,
    /// git pathspecs: only a plant that changes one of these files is tried. Empty for all.
    pub(crate) files: Vec<String>,
    pub(crate) command: Vec<String>,
}

impl QuickStep {
    /// The command with `files` where it says `{changed}`, or nothing if it wants files and there
    /// are none.
    pub(crate) fn words(&self, files: &[PathBuf]) -> Option<Vec<OsString>> {
        let mut words = Vec::new();
        for word in &self.command {
            if word != CHANGED {
                words.push(word.into());
            } else if files.is_empty() {
                return None;
            } else {
                words.extend(files.iter().map(OsString::from));
            }
        }
        Some(words)
    }
}

/// Where what the reasons of one step's plants name is to be found.
#[derive(Debug)]
pub(crate) struct NamedIn {
    pub(crate) step: String,
    /// git pathspecs.
    pub(crate) files: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Table {
    pub(crate) gate: Vec<String>,
    pub(crate) ceiling: Duration,
    /// Lines that report something passing, beyond those every Rust project prints.
    pub(crate) passing: Vec<String>,
    pub(crate) quick_steps: Vec<QuickStep>,
    pub(crate) named_in: Vec<NamedIn>,
    /// git pathspecs of the files whose changes are not counted as places.
    pub(crate) uncounted: Vec<String>,
    /// How many places a plant changes, where that is not one.
    places: BTreeMap<String, usize>,
    /// (the plant in place, a plant it leaves nothing to match)
    strands: Vec<(String, String)>,
    pub(crate) plants: Vec<Plant>,
}

impl Table {
    pub(crate) fn parse(text: &str) -> Result<Self, Stop> {
        let mut table = Self {
            gate: vec!["./check".to_owned()],
            ceiling: DEFAULT_CEILING,
            passing: Vec::new(),
            quick_steps: Vec::new(),
            named_in: Vec::new(),
            uncounted: Vec::new(),
            places: BTreeMap::new(),
            strands: Vec::new(),
            plants: Vec::new(),
        };
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            table.line(line).map_err(|stop| {
                Stop::new(format!("tools/plants.txt:{}: {stop}", index.saturating_add(1)))
            })?;
        }
        table.check_names()?;
        Ok(table)
    }

    fn line(&mut self, line: &str) -> Result<(), Stop> {
        let word = line.split(|c: char| !is_name_char(c) && c != '-').next().unwrap_or_default();
        let rest = line.strip_prefix(word).unwrap_or_default();
        if let Some(rest) = rest.strip_prefix('|') {
            // The reason keeps every further `|`: it is a regular expression.
            let Some((step, reason)) = rest.split_once('|') else {
                return Err(Stop::new("a plant is `name|gate step|reason`"));
            };
            if word.is_empty() || !word.chars().all(is_name_char) || step.is_empty() {
                return Err(Stop::new("a plant needs a name of [a-z0-9_] and a gate step"));
            }
            self.plants.push(Plant {
                name: word.to_owned(),
                step: step.to_owned(),
                reason: reason.to_owned(),
            });
            return Ok(());
        }
        let Some(value) = rest.strip_prefix(": ") else {
            return Err(Stop::new("neither `name|gate step|reason` nor `setting: value`"));
        };
        match word {
            "gate" => {
                self.gate = value.split_whitespace().map(str::to_owned).collect();
                if self.gate.is_empty() {
                    return Err(Stop::new("gate: needs a command"));
                }
            }
            "ceiling-seconds" => {
                self.ceiling = match value.parse() {
                    Ok(seconds @ 1..) => Duration::from_secs(seconds),
                    Ok(0) | Err(_) => {
                        return Err(Stop::new("ceiling-seconds: needs a whole number above 0"));
                    }
                };
            }
            "passing" => self.passing.push(value.to_owned()),
            "quick-step" => {
                let words =
                    |text: &str| text.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
                let (step, rest) = value.split_once(" > ").unwrap_or_default();
                let (files, command) = match rest.split_once(" > ") {
                    Some((files, command)) => (Some(words(files)), words(command)),
                    None => (None, words(rest)),
                };
                if step.is_empty()
                    || command.first().is_none_or(|program| program == CHANGED)
                    || files.as_ref().is_some_and(Vec::is_empty)
                {
                    return Err(Stop::new(
                        "a quick step is `quick-step: gate step > command`, \
                         or `gate step > files > command`",
                    ));
                }
                self.quick_steps.push(QuickStep {
                    step: step.to_owned(),
                    files: files.unwrap_or_default(),
                    command,
                });
            }
            "named-in" => {
                let (step, files) = value.split_once(" > ").unwrap_or_default();
                let files: Vec<String> = files.split_whitespace().map(str::to_owned).collect();
                if step.is_empty() || files.is_empty() {
                    return Err(Stop::new("where names are is `named-in: gate step > files`"));
                }
                self.named_in.push(NamedIn { step: step.to_owned(), files });
            }
            "places" => {
                let (name, count) = value.split_once(" > ").unwrap_or_default();
                let Ok(count) = count.parse() else {
                    return Err(Stop::new("a plant's places are `places: plant > whole number`"));
                };
                if self.places.insert(name.to_owned(), count).is_some() {
                    return Err(Stop::new(format!("a second count of places for {name}")));
                }
            }
            "uncounted" => {
                self.uncounted.extend(value.split_whitespace().map(str::to_owned));
            }
            "strand" => {
                let Some((planted, stranded)) = value.split_once(" > ") else {
                    return Err(Stop::new("a strand is `strand: planted > stranded`"));
                };
                self.strands.push((planted.to_owned(), stranded.to_owned()));
            }
            _ => return Err(Stop::new(format!("no such setting: {word}"))),
        }
        Ok(())
    }

    fn check_names(&self) -> Result<(), Stop> {
        let mut names = BTreeSet::new();
        for plant in &self.plants {
            if !names.insert(plant.name.as_str()) {
                return Err(Stop::new(format!(
                    "tools/plants.txt: two plants named {}",
                    plant.name
                )));
            }
        }
        for name in self.strands.iter().flat_map(|(planted, stranded)| [planted, stranded]) {
            if !names.contains(name.as_str()) {
                return Err(Stop::new(format!("tools/plants.txt: strand of no plant: {name}")));
            }
        }
        if let Some(name) = self.places.keys().find(|name| !names.contains(name.as_str())) {
            return Err(Stop::new(format!("tools/plants.txt: places of no plant: {name}")));
        }
        for NamedIn { step, .. } in &self.named_in {
            if !self.plants.iter().any(|plant| plant.step == *step) {
                return Err(Stop::new(format!("tools/plants.txt: no plant is for \"{step}\"")));
            }
        }
        Ok(())
    }

    /// How many places the plant is to change.
    pub(crate) fn places(&self, name: &str) -> usize {
        self.places.get(name).copied().unwrap_or(1)
    }

    /// Whether `name` cannot be planted while `planted` is in place: it is the same plant, or
    /// the one in place rewrites what it matches.
    pub(crate) fn displaced(&self, planted: &str, name: &str) -> bool {
        planted == name || self.strands.iter().any(|(by, lost)| by == planted && lost == name)
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(text: &str) -> String {
        Table::parse(text).unwrap_err().to_string()
    }

    #[test]
    fn a_reason_keeps_its_bars_and_a_step_its_brackets() {
        let table = Table::parse("# c\n\na_1|tests (all)|x|y\\(|z\n").unwrap();
        assert_eq!(table.plants[0].name, "a_1");
        assert_eq!(table.plants[0].step, "tests (all)");
        assert_eq!(table.plants[0].reason, "x|y\\(|z");
        assert_eq!(table.gate, ["./check"]);
        assert_eq!(table.ceiling, Duration::from_mins(20));
    }

    #[test]
    fn settings_are_read() {
        let text = "gate: ./go --all\nceiling-seconds: 7\npassing: ^fine: \n\
                    quick-step: a (b) > c --d\nstrand: a > b\n\
                    quick-step: f > *.rs x.toml > g -h\nuncounted: Cargo.lock corpus/*\n\
                    named-in: s > *.rs x/*.sh\nplaces: b > 3\na|s|r\nb|s|r\n";
        let table = Table::parse(text).unwrap();
        assert_eq!(table.gate, ["./go", "--all"]);
        assert_eq!(table.ceiling, Duration::from_secs(7));
        assert_eq!(table.passing, ["^fine: "]);
        assert_eq!(table.quick_steps[0].step, "a (b)");
        assert_eq!(table.quick_steps[0].command, ["c", "--d"]);
        assert_eq!(table.quick_steps[0].files, Vec::<String>::new());
        assert_eq!(table.quick_steps[1].files, ["*.rs", "x.toml"]);
        assert_eq!(table.quick_steps[1].command, ["g", "-h"]);
        assert_eq!(table.uncounted, ["Cargo.lock", "corpus/*"]);
        assert_eq!(table.named_in[0].step, "s");
        assert_eq!(table.named_in[0].files, ["*.rs", "x/*.sh"]);
        assert_eq!((table.places("a"), table.places("b")), (1, 3));
        assert!(table.displaced("a", "b") && table.displaced("a", "a"));
        assert!(!table.displaced("b", "a"), "a strand runs one way");
    }

    #[test]
    fn a_line_it_cannot_read_is_refused_by_number() {
        assert!(refusal("a|s|r\na|only step").starts_with("tools/plants.txt:2: "));
        assert!(refusal("A|s|r").contains("neither"));
        assert!(refusal("a||r").contains("needs a name"));
        assert!(refusal("a-b|s|r").contains("needs a name"));
        assert!(refusal("cieling-seconds: 5").contains("no such setting"));
        assert!(refusal("ceiling-seconds: 0").contains("above 0"));
        assert!(refusal("ceiling-seconds: soon").contains("above 0"));
        assert!(refusal("quick-step: format").contains("gate step > command"));
        assert!(refusal("quick-step: a > {changed} b").contains("gate step > command"));
        assert!(refusal("quick-step: format > ").contains("gate step > command"));
        assert!(refusal("named-in: tests").contains("gate step > files"));
        assert!(refusal("named-in: tests > ").contains("gate step > files"));
        assert!(refusal("quick-step: format >  > c").contains("gate step > command"));
        assert!(refusal("places: a > -1").contains("whole number"));
        assert!(refusal("places: a").contains("whole number"));
        assert!(refusal("places: a > 2\nplaces: a > 3").contains("second count"));
        assert!(refusal("strand: a b").contains("planted > stranded"));
    }

    #[test]
    fn names_are_unique_and_strands_name_plants() {
        assert!(refusal("a|s|r\na|s|q").contains("two plants named a"));
        assert!(refusal("strand: a > b\na|s|r").contains("no plant: b"));
        assert!(refusal("places: b > 2\na|s|r").contains("no plant: b"));
        assert!(refusal("named-in: t > *.rs\na|s|r").contains("no plant is for \"t\""));
    }
}

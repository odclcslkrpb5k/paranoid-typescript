//! TS-8: no test binary has fewer tests than its committed floor.

use std::collections::{BTreeMap, BTreeSet};

/// Tests by binary, as `cargo nextest list -T oneline` prints them: `binary-id test::name`.
pub(crate) fn counts(listed: &str) -> BTreeMap<&str, usize> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (binary, _) in listed.lines().filter_map(|line| line.split_once(' ')) {
        let count = counts.entry(binary).or_default();
        *count = count.saturating_add(1);
    }
    counts
}

/// The floor file: `binary-id number` lines, comments and blank lines apart.
fn floors(text: &str) -> BTreeMap<&str, &str> {
    entries(text).map(|line| line.trim().split_once(' ').unwrap_or((line, ""))).collect()
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.starts_with('#') && !line.trim().is_empty())
}

/// Where the tests listed fall short of the floors.
pub(crate) fn problems(listed: &str, floor: &str) -> Vec<String> {
    let counts = counts(listed);
    let floors = floors(floor);
    let binaries: BTreeSet<&str> = counts.keys().chain(floors.keys()).copied().collect();
    let judge = |binary: &str| {
        let count = counts.get(binary).copied().unwrap_or_default();
        let Some(floor) = floors.get(binary) else {
            return Some(format!("{binary} has {count} tests and no floor"));
        };
        match floor.trim().parse::<usize>() {
            // A floor of 0 checks nothing.
            Err(_) | Ok(0) => Some(format!("{binary}'s floor is \"{floor}\", not a count above 0")),
            Ok(floor) if count < floor => {
                Some(format!("{binary} has {count} tests and a floor of {floor}"))
            }
            Ok(_) => None,
        }
    };
    binaries.into_iter().filter_map(judge).collect()
}

/// The floor file for the tests listed, under the comment at the top of the old one.
pub(crate) fn record(listed: &str, old: &str) -> String {
    let mut lines: Vec<String> =
        old.lines().take_while(|line| line.starts_with('#')).map(str::to_owned).collect();
    lines.extend(counts(listed).iter().map(|(binary, count)| format!("{binary} {count}")));
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "a tests::one\na tests::two\na::it three\n";

    #[test]
    fn a_binary_below_its_floor_or_without_one_is_a_problem() {
        assert_eq!(problems(LISTED, "# why\na 2\n\na::it 1\n"), [""; 0]);
        assert_eq!(problems(LISTED, "a 1\na::it 1"), [""; 0]);
        for (floor, problem) in [
            ("a 3\na::it 1", "a has 2 tests and a floor of 3"),
            ("a 2", "a::it has 1 tests and no floor"),
            ("a 2\na::it 0", "a::it's floor is \"0\", not a count above 0"),
            ("a 2\na::it", "a::it's floor is \"\", not a count above 0"),
            ("a 2\na::it 1\ngone 4", "gone has 0 tests and a floor of 4"),
        ] {
            assert_eq!(problems(LISTED, floor), [problem]);
        }
    }

    #[test]
    fn a_record_keeps_the_comment_and_passes() {
        let text = record(LISTED, "# why\nold 9\n");
        assert_eq!(text, "# why\na 2\na::it 1\n");
        assert_eq!(problems(LISTED, &text), [""; 0]);
    }
}

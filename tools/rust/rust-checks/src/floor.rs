//! TS-6: every test binary has as many tests as its committed floor says.

use std::collections::{BTreeMap, BTreeSet};

/// What `cargo nextest list -T oneline` prints.
pub(crate) struct Listing {
    /// With `--list-type binaries-only`: every binary's id, one to a line.
    pub(crate) binaries: String,
    /// Without it: `binary-id test::name`, and nothing for a binary with no test to run.
    pub(crate) tests: String,
}

/// Tests by binary, 0 for one whose every test is ignored or compiled out.
pub(crate) fn counts(listing: &Listing) -> BTreeMap<&str, usize> {
    let mut counts: BTreeMap<&str, usize> =
        listing.binaries.lines().filter(|line| !line.is_empty()).map(|line| (line, 0)).collect();
    for (binary, _) in listing.tests.lines().filter_map(|line| line.split_once(' ')) {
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

/// Where the tests listed are not as many as the floors say.
pub(crate) fn problems(listing: &Listing, floor: &str) -> Vec<String> {
    let counts = counts(listing);
    let floors = floors(floor);
    let binaries: BTreeSet<&str> = counts.keys().chain(floors.keys()).copied().collect();
    let judge = |binary: &str| {
        let count = counts.get(binary).copied().unwrap_or_default();
        let Some(floor) = floors.get(binary) else {
            return Some(format!("{binary} has {count} tests and no floor"));
        };
        match floor.trim().parse::<usize>() {
            Err(_) => Some(format!("{binary}'s floor is \"{floor}\", not a count")),
            Ok(floor) if count < floor => {
                Some(format!("{binary} has {count} tests and a floor of {floor}"))
            }
            // The tests above the floor could be lost again unseen.
            Ok(floor) if count > floor => {
                Some(format!("{binary} has {count} tests: raise its floor of {floor}"))
            }
            Ok(_) => None,
        }
    };
    binaries.into_iter().filter_map(judge).collect()
}

/// The floor file for the tests listed, under the comment at the top of the old one.
pub(crate) fn record(listing: &Listing, old: &str) -> String {
    let mut lines: Vec<String> =
        old.lines().take_while(|line| line.starts_with('#')).map(str::to_owned).collect();
    lines.extend(counts(listing).iter().map(|(binary, count)| format!("{binary} {count}")));
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing() -> Listing {
        Listing {
            binaries: "a\na::it\na::none\n\n".to_owned(),
            tests: "a tests::one\na tests::two\na::it three\n".to_owned(),
        }
    }

    #[test]
    fn a_binary_off_its_floor_or_without_one_is_a_problem() {
        let listing = listing();
        assert_eq!(problems(&listing, "# why\na 2\n\na::it 1\na::none 0\n"), [""; 0]);
        for (floor, problem) in [
            ("a 3\na::it 1\na::none 0", "a has 2 tests and a floor of 3"),
            ("a 2\na::none 0", "a::it has 1 tests and no floor"),
            ("a 2\na::it 0\na::none 0", "a::it has 1 tests: raise its floor of 0"),
            ("a 1\na::it 1\na::none 0", "a has 2 tests: raise its floor of 1"),
            ("a 2\na::it 1", "a::none has 0 tests and no floor"),
            ("a 2\na::it 1\na::none 1", "a::none has 0 tests and a floor of 1"),
            ("a 2\na::it\na::none 0", "a::it's floor is \"\", not a count"),
            ("a 2\na::it 1\na::none 0\ngone 4", "gone has 0 tests and a floor of 4"),
        ] {
            assert_eq!(problems(&listing, floor), [problem]);
        }
    }

    #[test]
    fn a_record_keeps_the_comment_and_passes() {
        let text = record(&listing(), "# why\nold 9\n");
        assert_eq!(text, "# why\na 2\na::it 1\na::none 0\n");
        assert_eq!(problems(&listing(), &text), [""; 0]);
    }
}

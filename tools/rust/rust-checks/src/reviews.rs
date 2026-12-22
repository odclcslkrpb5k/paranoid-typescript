//! AD-7: the commit a shared tool is pinned at has a review on record.

/// What a review says, each on a line of its own.
const FIELDS: [&str; 3] = ["From:", "Ran:", "Found:"];

/// The commits that stand right after `marker` in a file. A marker with no full commit after it is
/// returned as it stands, since a branch or a short hash can move (TC-3).
pub(crate) fn pins<'a>(text: &'a str, marker: &str) -> Vec<Result<&'a str, &'a str>> {
    let after = text.split(marker).skip(1);
    after
        .map(|rest| {
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
            let word = rest.get(..end).unwrap_or_default();
            if is_commit(word) { Ok(word) } else { Err(word) }
        })
        .collect()
}

fn is_commit(word: &str) -> bool {
    // SHA-1, or git's SHA-256 repositories.
    [40, 64].contains(&word.len()) && word.chars().all(|c| c.is_ascii_hexdigit())
}

/// What the record lacks for a commit: the review itself, or one of its fields.
pub(crate) fn missing(record: &str, commit: &str) -> Option<String> {
    let heading = format!("## {commit}");
    let mut lines = record.lines().skip_while(|line| line.trim_end() != heading);
    if lines.next().is_none() {
        return Some(format!("has no \"{heading}\""));
    }
    let review: Vec<&str> =
        lines.take_while(|line| !line.starts_with("## ")).map(str::trim).collect();
    let is_given = |field: &&str| {
        review.iter().any(|line| line.strip_prefix(*field).is_some_and(|said| !said.is_empty()))
    };
    let field = FIELDS.iter().find(|field| !is_given(field))?;
    Some(format!("has no \"{field}\" line, or an empty one, under \"{heading}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_pin_is_a_full_commit() {
        let text = format!("ARG REV={A}\nARG REV=main\nARG REV=\"{A}\"\nARG REV={A}0");
        let longer = format!("{A}0");
        assert_eq!(pins(&text, "REV="), [Ok(A), Err("main"), Err(""), Err(longer.as_str())]);
    }

    #[test]
    fn a_review_has_every_field() {
        let whole = format!("# Reviews\n\n## {A}\n\nFrom: none\nRan: the plants\nFound: nothing\n");
        assert_eq!(missing(&whole, A), None);
        assert!(missing(&whole, "other").is_some());
        assert!(missing(&whole.replace("Ran: the plants", "Ran:"), A).is_some());
        let next = whole.replace("Found:", "## other\nFound:");
        assert!(missing(&next, A).is_some_and(|text| text.contains("Found:")));
    }
}

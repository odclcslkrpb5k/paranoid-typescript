# rust-checks

Small checks that every Rust project's gate needs, in one program. Each is a step of its own:

    rust-checks constants [--strict] [pathspec...]
    rust-checks hidden-chars [--binary <pathspec>]... [pathspec...]
    rust-checks workspace-lints
    rust-checks test-floor [--record] [nextest argument...]
    rust-checks tool-reviews <file> <text before the commit>

Run them at the project's root, inside the container the gate runs in. Each exits 0 when it finds
nothing, 1 on findings, one per line, and 2 when the check could not be made, which includes
finding nothing to read. The last line of a pass begins with the check's name and `finished:`.

`constants` and `hidden-chars` read the files git tracks and the new ones it does not ignore, and
follow no symbolic link. A pathspec is git's own, so `':!crates/generated'` leaves a directory out.
Say why beside it in the gate script.

## `constants` (CD-9)

A `const` or `static` whose value holds a numeric, string or byte literal, other than `0`, `1` and
`""`, needs a comment. These count:

- a comment directly above it or its attributes, between the two, or after it on its last line;
- a comment above a run of constants with no blank line between them, which covers the run.

A comment above the enclosing `mod` or `impl` does not count: put it inside the block, above the
constants. A string of three words or more is prose, which explains itself, and is passed over
unless you pass `--strict`. Test code always is: `#[cfg(test)]` items and the files their `mod
name;` brings in, `tests/` and `benches/`. Whether a comment answers what the value is and why is a
reader's question.

## `hidden-chars` (CD-7)

A character no reader can see or tell from another, standing in a file as itself: no-break and
zero-width spaces, directional marks, line and paragraph separators, the byte-order mark, invisible
operators, variation selectors, tag characters, the Hangul fillers, and control characters, which
can make a terminal hide what follows. Tabs and line ends are none of these; a carriage return with
no line feed after it is. Of the NULs in a file, only the first is listed. In Rust source, write it
as an escape such as `\u{200b}`.

No file is passed over as binary, since one NUL in a comment would then hide the rest of a source
file. One that is not UTF-8 is a finding. Name images, fonts and the like:

    rust-checks hidden-chars --binary '*.png' --binary '*.woff2' ':!fuzz/corpus'

A file that a `--binary` pathspec matches is passed over only if it holds a NUL and is not UTF-8,
so source code called `notes.png` is still read. A plain exclusion such as `':!fuzz/corpus'` leaves
out whatever is there; keep it for files that must hold such characters.

An emoji drawn in colour often carries U+FE0F, and is then a finding too.

## `workspace-lints` (LN-1)

Cargo applies `[workspace.lints]` only to members that ask, and ignores a `[profile]` outside the
workspace's root, with at most a warning. Every member must hold `[lints] workspace = true`, and
none but the root a profile. A crate outside the workspace, such as a fuzz crate, is not looked at.

## `test-floor` (TS-6)

Needs `cargo-nextest`. Each test binary must hold as many tests, ignored ones apart, as its line in
`tools/test-floor.txt`, so that a test that stops being compiled is noticed. More is a finding too:
the tests above a floor nobody raised could be lost again unseen. A binary with no floor and a
floor with no binary are findings. A binary with nothing to run, its tests all ignored or compiled
out, needs a line too: `0`.

    my-decoder 18
    my-decoder::conformance 6
    my-tool::bin/my-tool 0

Arguments go to `cargo nextest list`: pass the ones the gate's test step uses, `--workspace` or
`--features` for instance. After adding tests, `--record` writes the counts as they are and keeps
the comment at the file's top. Read a `0` it writes before you commit it. Lowering a floor is a
decision for the commit message.

## `tool-reviews` (AD-7)

    rust-checks tool-reviews Dockerfile 'PARANOID_TOOLS_REV='

Every commit that follows the text in the file must be a full hash, and have a review in
`docs/tool-reviews.md` with all three fields filled in:

```
## <the full commit adopted>

From: <the full commit before it, or none>
Ran: the tool beside our own script on every plant; its own tests
Found: nothing
```

A moved pin so fails the gate until its review is committed with it. The check cannot tell a
careful review from a careless one.

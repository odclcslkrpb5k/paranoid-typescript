# prove-checks

A check that has stopped working looks exactly like one with nothing to report. `prove-checks`
plants one bug per check in a copy of the tree, runs the project's gate there, and requires it to
fail at that check's step, for that check's reason (TS-5, CP-3).

    prove-checks [--applies-only] [--shard K/N] [plant...]

Run it at the directory that holds the gate, inside the container the gate runs in. It needs `git`,
`bash` and GNU `grep`. It exits 0 when every plant was caught, 1 when one was not, and 2 when the
run could not finish. Its last line begins `prove-checks finished:`, which only a finished run
prints (SH-11).

## What the project supplies

**A gate**, `./check` unless the table says otherwise, that stops at its first failure and prints
`== <name>` before each step.

**`tools/plants.txt`**, the table: `name|gate step|reason`. The reason is an extended regular
expression (`grep -E`) and may hold further bars. A line starting with `#` is a comment.

```
# Optional settings, with their defaults:
gate: ./check
ceiling-seconds: 1200
# No default:
quick-step: format > cargo fmt --all --check

unwrap_in_parser|clippy|used `unwrap\(\)` on
length_unchecked|tests|a_length_past_the_end_is_refused
```

**`tools/plants.sh`**, the bugs: one bash function per name, run at the top of the copy in strict
mode. It is sourced, so it holds definitions and nothing that acts.

```bash
# shellcheck shell=bash
# shellcheck disable=SC2329 # prove-checks calls each function by its name
plant_unwrap_in_parser() { sed -i 's/\.ok_or(Error::Short)?/.unwrap()/' src/parser.rs; }
plant_length_unchecked() { sed -i 's/if len > rest.len()/if false/' src/parser.rs; }
```

**`.cache/` in `.gitignore`.** Everything written goes under `.cache/plants`. Between plants the
copy keeps only its own `.cache`, so a gate that builds anywhere else starts that build afresh each
time.

**A step in the gate** that runs `prove-checks --applies-only`. It takes seconds, runs no gate, and
finds the plant whose pattern stopped matching in the change that broke it. The full run belongs in
CI, in shards if it is long (`--shard 1/4`), and by name while a plant is being written.

`quick-step: <gate step> > <command>` has `--applies-only` run that command on every planted tree
too, and report a plant that fails it and is meant for another step. The formatter is the one to
name: a plant that makes a line too long stops there, and the step it is for goes unproved. The
command is split at spaces and run without a shell, and must pass with nothing planted. The runner
does not know the gate's order, so a plant for a step before that one has to pass it as well.
`cargo fmt --all --check` took 0.09 seconds on these tools, about 7 seconds for their 81 plants.

Schedule the full run as well, or run it whenever the gate changes. `--applies-only` cannot see a
plant that still applies and now fails at any other earlier step than the one it is for, which
leaves that step unproved. One project's full run found six of those among 112.

## How a plant is judged

It is caught only when the gate exits non-zero, its last `== ` line names the step wanted, and a
line that step printed matches the reason. Lines that report a test passing are not read: those of
`cargo nextest` and `cargo test` are known, and `passing: <regex>` adds a project's own. Without
that, a plant whose own test passed would count as caught whenever some other test failed.

Refused before any plant runs:

- a reason that would match any failure (`error`, `.`, `FAILED`, `panicked at`);
- a reason the gate already prints in that step with nothing planted;
- a tree whose gate fails with nothing planted. That gate runs once for each state of the tree;
- a plant with no function, a function with no plant, a name used twice.

Reported as not caught: a plant that changed nothing, one that itself failed, and a gate that ran
past its ceiling or was killed, which is inconclusive.

## Plants that get in each other's way

The gate of a planted copy runs `--applies-only` too, with `PROVE_CHECKS_PLANTED` naming the plant
in place, which is passed over there since it cannot apply twice. A plant that also rewrites what a
second one matches says so, and the second is then passed over as well:

```
strand: misspelled_lint > lint_without_canary
```

A gate that starts a container of its own passes that variable in.

## A plant that an earlier step stops

Where the two steps look at different builds, put the bug only in the build its own step looks at.
With `cfg!(debug_assertions) &&` in its condition the release build is as it was, so a check of
that build passes and the tests, which run the development build, get their turn.
`!cfg!(debug_assertions)` does the reverse, for a step that checks the release build.

## The copy

The files git tracks, as they are when the run begins, uncommitted edits included. A later edit
does not reach a run under way. Between plants git puts back what changed and nothing else, so
times stay and cargo rebuilds little. Of the files git ignores, only `.cache` stays.
`CARGO_TARGET_DIR` is set to the copy's own `.cache/target` (TS-8). A tree with submodules is
refused.

The copy's build directory is as large as the project's own: 13 GB in one project of 14 crates.

Outside a container, Ctrl-C ends the runner and not the gate it started, which has a process group
of its own so that it can be ended whole.

Nothing confines a plant to the copy: it is the project's own code, run as the user.

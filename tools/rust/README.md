# Tools for Rust projects

Programs that enforce rules of this standard in a Rust project, for the project's own gate to run.
MIT licensed (`LICENSE`), one dependency
(`rustc-demangle`, the Rust project's own), built and tested on Rust 1.99.1.

| Tool | What it enforces |
| --- | --- |
| [`prove-checks`](prove-checks/README.md) | TS-5, CP-3: every check in the gate still catches the bug it is there for |
| [`panic-sites`](panic-sites/README.md) | AD-2: every panic a release build keeps in a crate that reads outside data is in a reviewed list |
| [`rust-checks`](rust-checks/README.md) | CD-9, CD-7, LN-1, TS-6, AD-7: unexplained constants, hidden characters, members outside the workspace's lints, lost tests, and a tool adopted without a review |

## Installing one

A new project starts from [`starters/rust`](../../starters/rust/README.md), which installs all
three. In an existing one, add this to the image build, at a full commit hash (TC-3), so that the
gate needs no network and the tool stays out of the project's own manifest and lockfile:

```dockerfile
RUN cargo install --locked --root /usr/local \
      --git https://github.com/odclcslkrpb5k/paranoid-typescript --rev <40 hex digits> prove-checks
```

Review the tool before adopting it, and each change before moving the hash (AD-7). A flaw found is
corrected here first. A commit that can newly fail a project's gate says so in its message.

What stays in the project: its gate script, its order of steps, its planted bugs and its settings.

## Working on them

```sh
docker compose run --build --rm check          # format, clippy, tests, scripts
docker compose run --build --rm prove-checks   # every planted bug, about ten minutes
```

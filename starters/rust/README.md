# A new Rust project

A small project that already meets the Paranoid standard's rules for its tooling: copy it, rename
it, and replace the example code. MIT licensed (`LICENSE`), like everything in it.

It is a workspace of two crates. `frame` decodes a message from bytes and reads nothing else
(CD-10), and `app` is the program around it. They are there so that every check has something to
check. Keep the split, and put your own code in it.

## Starting

```sh
git clone https://github.com/odclcslkrpb5k/paranoid-typescript
cp -a paranoid-typescript/starters/rust my-project
cd my-project && git init -b main && git add .
docker compose run --build --rm check
```

A workstation needs only Docker (TC-9), on x86-64. If your user is not number 1000, set `HOST_UID`
and `HOST_GID` as `compose.yaml` shows.

**The first run stops at "tool reviews", on purpose.** The image installs three programs from the
standard, and nothing is adopted blindly (AD-7). Read them, at the commit the Dockerfile pins, and
record what you found in `docs/tool-reviews.md`:

```markdown
## <the full commit>

From: none
Ran: what you ran
Found: what you found
```

Then `git add` it and run the gate again.

## What the gate checks

`./check`, in this order, stopping at the first failure:

| Step | What it refuses |
| --- | --- |
| tool reviews | a pinned tool commit with no review (AD-7) |
| structure | a version that is not an exact pin, or not inherited from the workspace (TC-3); a crate missing from the panic list |
| workspace lints | a crate that never opted in to the workspace's lints (LN-1) |
| hidden characters | an invisible character in a source file (CD-7) |
| constants | a constant with no comment saying why it has that value (CD-9) |
| secrets | anything shaped like a credential (SH-12) |
| shell scripts | what ShellCheck reports, and a script that is not executable (SH-14) |
| plants still apply | a planted bug that no longer matches the code, or names a test that is gone (TS-5) |
| format, clippy | unformatted code, any lint in `Cargo.toml`, any warning |
| dependencies | a licence or a source nobody has allowed, tests' dependencies included (TC-11) |
| release build | code that builds only for development |
| tests, test floor | a failing test, one that runs for a minute, or not as many tests as last recorded (TS-6) |
| panic sites | a new way for a release build to panic (AD-2) |

The gate has no network. A pass is recorded for the exact tree, and the `pre-push` hook, which the
gate switches on, refuses a commit whose tree has no such record. The other services are listed at
the top of `compose.yaml`. CI runs the gate, the planted bugs and the advisories on every push, and
again each day.

## Making it yours

- Rename the crates `frame` and `app`: their directories and manifests, `Cargo.toml`,
  `tools/panic-crates.txt`, `tools/test-floor.txt` and `tools/plants.sh`.
- Change `name` and `image` in `compose.yaml`, and `LICENSE` with the `license` in `Cargo.toml`.
- Replace this file.
- As the code changes, move each planted bug to code of your own. Every check keeps at least one.

Two lists are written by their tools, once you have read what changed:

```sh
docker compose run --rm shell panic-sites --record
docker compose run --rm shell rust-checks test-floor --record --workspace
```

`panic-sites` puts `unreviewed: ` before each line it adds, and the gate fails until you have read
the line and taken that away.

## What it leaves out

These depend on the project, and the [Rust appendix] covers each: fuzzing every decoder, which
needs a nightly compiler; the list of types and functions a decoder may not name; mutation testing;
and `unsafe` code, which is forbidden here until a named adapter needs it. Tests of a user
interface are not covered anywhere yet.

[Rust appendix]: https://github.com/odclcslkrpb5k/paranoid-typescript/blob/main/appendices/rust.md

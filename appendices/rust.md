# Appendix: Paranoid Rust

How the core standard carries into Rust. Like every appendix it defines no rules of its own: each
item names the core rule it serves and says what meets it in Rust, where Rust leaves a gap, and
where a tool falls short of its documentation. A core rule not mentioned here applies as written,
wherever it applies.

Rust brings much of the core's chapter 04 and 05 as the language: `Result` and `panic!` are the
model ER-1 and ER-2 describe, an exhaustive `match` is LN-3 without a lint, `#[must_use]` is LN-6,
and a newtype is a brand (BD-5). What the language does not settle is what a panic costs. One
hazard comes first for that reason, judged on the ladder like a rule.

**Status.** Drawn from the projects adopting the controls: a desktop daemon that parses clipboard
data from local applications and messages from the network, with a GTK user interface in a separate
process, and, from 2026-12, two decoders of hostile image bytes and an image viewer. Each plants a
bug against each control and asserts the gate fails at that control's step, for the reason the
control gives. Each setting below was checked on 2026-10-23 against rustc 1.99.1, clippy 0.1.99,
cargo-deny 0.20.2, cargo-mutants 27.1.0 and cargo-fuzz 0.13.2 on nightly-2026-10-15; the panic
strategy and `overflow-checks` were checked on 2026-11-02 against rustc 1.99.1 and tokio 1.54.1,
and the items the later projects brought on 2026-12-20 against rustc 1.99.1, clippy 0.1.99 and
cargo-deny 0.20.2. Read every item as (PROPOSED) until a project has run it for a while. Tool
options change between versions; check each against the version you install.

**Starting a project.** [`starters/rust`](../starters/rust/README.md) is a small workspace to copy,
with a gate, a planted bug for each of its steps, and the settings below that suit any project.

## Panics: a hazard the core never meets

Safe Rust turns an out-of-bounds read into a panic. That eliminates corruption and disclosure, but
not the defect: in a service that parses what strangers send, a panic it does not contain is a
denial of service anyone can trigger. CVE-2026-41476 shows the shape. In Deskflow, a C++ keyboard
and clipboard sharing tool, the clipboard's chunk assembly checked only the outer transfer size, so
malformed inner lengths reached the decoder, which read past its buffer and disclosed memory. The
same decoder in safe Rust panics instead. In ladder order:

- **Eliminate** memory unsafety: `unsafe_code = "forbid"` in every crate but a named adapter for
  foreign code (ER-3). See [Unsafe code](#unsafe-code-chapter-03).
- **Engineer** a decoder that cannot panic. Deny the restriction lints at the top of each crate
  that decodes untrusted bytes:

        #![deny(
            clippy::indexing_slicing,
            clippy::arithmetic_side_effects,
            clippy::unwrap_used,
            clippy::expect_used,
            clippy::panic,
            clippy::string_slice,
            clippy::unreachable,
            clippy::todo,
            clippy::unimplemented
        )]

  The attribute goes in the crate's source because a crate that takes its lints from the workspace
  (`[lints] workspace = true`) cannot add its own in its manifest. A 250-line frame and payload
  decoder met them with no suppressions. They forced one bounds-checked reader that every read goes
  through (`split_at_checked`), slices turned into arrays by `try_into`, lengths kept in their wire
  types from construction so the encoder never narrows, `saturating_add` in size sums and
  `checked_add` for a frame's length. Check an inner length against what remains to read, never
  only against the outer total (BD-1).
- **Plant against them with care (TS-5).** `arithmetic_side_effects` knows ranges: on clippy
  0.1.99, `usize::from(n) + 1` with `n: u8` is not flagged, since it cannot overflow, while
  `usize::from(n) + p.len()` is. A plant for it needs two unbounded operands; the first one tried
  used the bounded form and was caught only by a test, as a logic bug. The reverse trap is
  commoner: a plant meant for a test that fails at the lint or format step proves nothing about the
  test (TS-5). Change a value with arithmetic the lints accept (on clippy 0.1.99,
  `x.saturating_mul(1 << 20)`, `x >> 20` and `!x` passed where `x * y` was refused), keep every
  binding used and every line short, and prove a new plant on its own before the full gate.
- **The lints accept arithmetic that is safe and wrong (ER-7).** `arithmetic_side_effects` pushes
  towards `saturating_*`, which is right only where stopping at the limit is the answer meant.
  `3_u32.saturating_sub(5).saturating_add(4)` is 4, not 2: where a step may go below zero and come
  back, use a wider signed type. `|` for `+` is as quiet: `14 | 2` is 14. Clippy 0.1.99 said
  nothing of either. In one decoder the first left one file of a conformance suite wrong, and with
  the second, files with little data still decoded exactly.
- **Engineer** overflow into a panic in the release build too (ER-7). A release build wraps
  integer overflow by default: `200u8 + 100` gave 44 and exit 0. With `overflow-checks = true` in
  the root manifest's `[profile.release]` the same build panicked with exit 101, inside a
  dependency as well, since a profile reaches every crate in the build. The lints keep a decoder
  from leaning on it; everywhere else it turns a wrong number into a panic that can be contained.
- **Engineer an inventory of the panics the lints cannot see (AD-2).** The deny block leaves the
  standard library's own: a bounds check the optimizer kept, a `RefCell` borrowed twice, a capacity
  overflow, and, with `overflow-checks`, an iterator's counter. In a release build on rustc 1.99.1,
  `RangeFrom` (`(n..)`) and `enumerate()` over an iterator of unknown length each called
  `panic_const_add_overflow`, while `enumerate()` over a slice did not, its bound being known; a
  counter kept by hand with `wrapping_add` removes it. `count()` after a `filter` and `0..` in a
  `zip` called it too. With or without `overflow-checks`, `chunks(n)` keeps a panic for an `n` of 0
  that the compiler cannot rule out, which `chunks(n.max(1))` removed, and `sort`, `sort_unstable`
  and `sort_by_key` each keep one for an inconsistent order, even on a slice of `u32`. A tool
  builds each decoder crate to LLVM IR (`cargo rustc --release -- --emit=llvm-ir`), lists every
  call from the crate's functions to a panic entry point, and compares the list with a committed,
  reviewed file: a new line fails the gate. Cargo emits nothing for a crate it holds fresh, and
  `cargo clean -p` without `--release` removed nothing from the release profile, so the tool runs
  `cargo clean --release -p` first. Symbols are v0-mangled; demangled with `{:#}` (rustc-demangle
  0.1.28) they carry no crate hash, which the plain form prints as hex of 1 to 16 digits. One
  project stripped that hash with a pattern loose enough to eat the slice type `[f64]` too, and a
  planted bug caught it. [`panic-sites`](../tools/rust/panic-sites/README.md) is this tool, ready
  to install. These details decide what the list holds:
  - Find the entry points by the `noreturn` attribute, not by a list of names. Three projects
    shared a list, and on rustc 1.99.1 it missed four kinds in two of them: `copy_from_slice` of
    unequal lengths, `Vec::remove` past the end, a sort whose comparison is inconsistent, and
    `resume_unwind`.
  - Build with `-Cincremental` and one codegen unit. An optimized build of a library emits no
    code for a small public function, leaving it to the callers: on rustc 1.99.1
    `pub fn index(v: &[u8], i: usize) -> u8 { v[i] }` alone gave an IR file with no function in
    it. Incremental builds do not do that. A function marked `#[inline]` is still left out.
  - The IR also defines the generic code of the standard library and of dependencies: 2,009 of
    2,320 lines in one project. Follow the calls from the crate's own functions through it, and
    list what is reached under the function of the crate that starts there. Keeping only
    functions with the crate's name in their path or a type argument hides real panics: on rustc
    1.99.1 a decoder's `copy_within` on a `[u8]`, and an interpreter's `Vec<f64>::remove`, stayed
    out of line under names with no crate of the project's in them. Following them gave one
    project 147 lines instead of 171, each under a name its reviewer knows, and those no longer
    move with what the compiler inlines.
  - Name the function each call was written in, and the one it calls there, from debug information
    (`-Cdebuginfo=line-tables-only`), whose locations keep every inlined function. The IR's own
    functions show only what was left after inlining. One project put an unchecked `vec![0; n]` in
    place of a reserved buffer, and its list did not change: the function already had a reviewed
    `handle_error` line, from pushes into reserved space. Another line moved from a helper to its
    caller after an unrelated edit. With the locations the `vec!` is a new line, through
    `alloc::vec::from_elem`, and forcing or forbidding the helper's inlining changes no line. On
    rustc 1.99.1 the option left the number of functions, and of calls to `handle_error`, as they
    were in a small crate.
  - Count an `invoke` as well as a `call`: LLVM writes a call that may unwind into a cleanup as an
    `invoke`. On rustc 1.99.1 `std::thread::spawn`, inlined, reached `unwrap_failed` ("failed to
    spawn thread") only through one. That is a panic the lints do not see, and a helper under an
    address-space cap meets it when no thread can be had; `thread::Builder::spawn` returns the
    error instead.
  - List the allocation-failure entries too, `alloc::raw_vec::handle_error` and
    `alloc::alloc::handle_alloc_error`. A failed allocation aborts: on rustc 1.99.1
    `vec![0u8; len]` for 1 GiB under a 256 MiB `ulimit -v` ended the process with exit 134 inside
    `catch_unwind`. One project had filtered both out as being everywhere, and a 1.8 KB JPEG
    aborted its capped helper through a `vec!`. `try_reserve_exact` returns the error instead. On
    rustc 1.99.1 no line was left for a `push`, an `extend_from_slice` or a new vector's `resize`
    straight after the reservation that covers it; one stayed where the compiler could not see
    that it does, as for `resize(v.len() + n, 0)`.
    One stays for pushes in a loop too, whether the reservation is just before the loop or in a
    loop of its own. On rustc 1.99.1 a helper that calls `try_reserve(1)?` right before each `push`
    left none.
    `Cow::to_mut` copies borrowed data with an allocation that cannot return an error, so a
    `try_reserve` on the line after it comes too late, and a review that looks for a `push` without
    a reservation passes it. On rustc 1.99.1 it left a `handle_error` line; matching on
    `Cow::Borrowed` and copying into a `Vec` reserved with `try_reserve_exact` left none.
    `slice::sort` and `sort_by` allocate too, once the elements take more than 4,096 bytes: on
    rustc 1.99.1 1,024 `u32` were sorted without an allocation and 1,025 with one, and when that
    one failed the process ended with exit 134. `sort_unstable` allocated at no size tried, up to
    5,000. Where equal elements must keep their order, add their position to the key.
    `Arc::new`, `Box::new` and a derived `Clone` of a struct that holds a `Vec` abort the same way:
    on rustc 1.99.1 each ended a process under `ulimit -v` with exit 134, and `Arc::try_new` and
    `Box::try_new` are unstable (E0658). One decoder did without shared ownership instead, keeping
    its frames in a fixed set of places and passing indexes (Eliminate).
    Dropping a `OnceLock` adds a line for `panic_fmt`, even for a `OnceLock<u32>` and in every type
    that holds one: on rustc 1.99.1 the drop checks the lock's state, and panics with "invalid Once
    state" for a value only the standard library writes. The review can say so.
  - That limits the control: a function that already has such a line gets no second one for a
    `push` with no reservation. A test that decodes in a child process under `ulimit -v`, raised
    in 256 KiB steps from too little to enough, and requires success or an out-of-memory error at
    every step, covers part of it (BD-10).
    Its failure prints the child's stdout and stderr beside the exit status (SH-14): one such test
    gave the status alone, and a child that could not read its own input looked like a bug in the
    decoder.
  - Build every feature set the crate ships. An inventory built without one project's optional
    `threads` feature missed `thread::Scope::spawn`, which panics when no thread can be had;
    `thread::Builder::spawn_scoped` returns the error.
    The same holds for clippy, the tests and the fuzz targets: code behind a feature is not
    compiled, so not checked, until a step turns the feature on. A structure test reads the
    features from each `Cargo.toml` and fails when one is missing from the gate's list or the
    inventory's (TS-6), with a planted bug to prove it, and each fuzz target also calls the entry
    points a feature adds (BD-10).
- **Protect** what the lints miss with `panic = "unwind"`, and decide at each boundary whether a
  panic costs one stranger's work (ER-5) or the process (ER-9). Measured in a release build:
  - A panic on a spawned thread ended only that thread. The process carried on and exited 0, and
    the message on stderr was the only trace. Every thread is joined or watched, and a `join()`
    that returns `Err` ends the process non-zero; a thread nobody joins loses its work silently.
  - A `tokio::spawn` task's panic stayed in the task: awaiting its handle gave a `JoinError` whose
    `is_panic()` was true, and a task never awaited panicked without stopping the runtime. Every
    handle is awaited, and a panic is recorded and counted like any caught failure (ER-5).
  - A `std::sync::Mutex` held across a panic is poisoned: the next `lock()` returned `Err`, whose
    `into_inner()` hands over the data as the panic left it. Taking it resumes in an unknown state
    (ER-9), so a poisoned lock ends whatever owns it.
  - Containment is not total. A `Drop` that panicked while another panic unwound aborted the
    process (exit 134) even inside `catch_unwind`.
  - Under `panic = "abort"` the same thread's panic aborted the whole process (exit 134), and
    `catch_unwind` caught nothing.
- **Prove the profile the release runs (CP-3).** Profiles count only in the workspace's root
  manifest. On cargo 1.99.1 a member's `[profile.release]` with `overflow-checks = true` built a
  release that wrapped, with nothing but a warning ("profiles for the non root package will be
  ignored"). Tests cannot show the panic strategy either: `cargo test --release` built its tests
  to unwind under `panic = "abort"`, and a test that caught a panic passed. So the gate fails on
  that warning, and runs release-built fixtures that overflow and that panic on a thread,
  asserting the exit status each must give.

## Toolchain (chapter 01)

- **Frozen install (TC-3).** Every cargo command in the gate passes `--locked`. A manifest's
  version requirement changed without the lockfile fails the first such command, on cargo 1.99.1
  with "cannot update the lock file ... because --locked was passed to prevent this" (exit 101).
- **Check the age of every locked version, not only of what was asked for (TC-4).** Cargo resolves
  what lies under a pinned crate to the newest version its requirements allow. In one project an
  exact pin 15 days old brought in packages published 1, 3, 5 and 7 days before. The registry's
  index gives each version's publish time as `pubtime` (`https://index.crates.io/se/rd/serde`), and
  that project's gate refuses any version in `Cargo.lock` younger than its minimum.
- **A git dependency is pinned by its full commit (TC-3, TC-11).** Cargo 1.99.1 accepted a
  seven-character `rev`, and a branch or tag moves, so the gate requires 40 hex digits. Nothing in
  cargo stops two revs of one crate in one build: two members pinning different revs built with
  exit 0 and two entries for the crate in `Cargo.lock`, so the gate refuses a second. cargo-deny
  0.20.2 with `[sources] unknown-git = "deny"` refused the source (`source-not-allowed`, exit 8)
  until `allow-git` named that one repository. Tools that read a crate's files, the `unsafe` scan
  and the licence notices among them, find them through `cargo metadata`, never the registry's
  folder, which holds no git checkout.
- **cargo-deny does not check what it does not list (TS-6, TC-11).** cargo-deny 0.20.2 leaves out
  every dev-dependency from outside the workspace when it builds its graph, and neither
  `--workspace` nor `[graph] exclude-dev = false` changes that. With
  `[licenses] allow = ["Apache-2.0", "MIT"]`, a dev-dependency licensed MPL-2.0 passed
  `cargo deny --locked check licenses` (exit 0), and `cargo deny list` named only the workspace's
  own crates while `cargo tree` showed the dev-dependency. The only sign was a
  `license-not-encountered` warning for each allowed licence. The advisory check is not affected:
  it failed on RUSTSEC-2020-0071 in `time` 0.1.45 held as a dev-dependency (exit 1). Run the
  licence check on a copy of the manifests in which `[dev-dependencies]` is renamed
  `[target.'cfg(all())'.dependencies]` (that copy then failed with `error[rejected]`, exit 4), and
  have the gate compare deny's set of `name@version` with the set from
  `cargo tree --workspace --locked --edges normal,build,dev`, for the build's target. Compare sets,
  not counts: `Cargo.lock` also lists dependencies of other platforms.

## Unsafe code (chapter 03)

- **Workspace lints reach only the crates that ask (LN-1, ER-3).**
  `[workspace.lints.rust] unsafe_code = "forbid"` applies to a member only when its own manifest
  says `[lints]` with `workspace = true`. On clippy 0.1.99, a member without it compiled an
  `unsafe fn` and an `unsafe` block under `-D warnings` with exit 0; with it, both were refused.
  The gate refuses any member manifest without the opt-in, since nothing in cargo does.
- **A dependency's lints do not reach the build (ER-3, TC-7).** Cargo caps the lints of every
  dependency outside the workspace: on cargo 1.99.1 a git dependency carrying both
  `#![forbid(unsafe_code)]` and `unsafe_code = "forbid"` in its manifest compiled an `unsafe` block
  that the same crate refused as a path dependency. A crate reviewed as free of `unsafe` is scanned
  again at every pin change. Its features count as well: jpeg-decoder 0.3.2 with
  `default-features = false` still compiles its SSSE3 and NEON `unsafe` code, chosen at run time,
  and its own worker threads; only the non-default `platform_independent` feature forbids `unsafe`.
  The dependency's justification lists each feature that turns `unsafe` or threads off and whether
  it is on, and a benchmark against such a crate says which build it ran: against the default
  build, one safe decoder read as 1.3 times slower, and like for like it was faster.
- **An optional dependency stays out of the default build, and a check says so (TC-7).** Ask for
  the tree of one package at a time, since that of the workspace also shows what other members turn
  on: on cargo 1.99.1 `cargo tree -p film -e normal` left the optional crate out, and `cargo tree
  --workspace` listed it, for an application that asks for it. In the crate itself, let an enum
  with no variants stand in for the dependency's type where the feature is off, with a `new` that
  returns `None` and `match *self {}` as the body of each method. No value of it can be made, so no
  code can use the missing part by mistake (Eliminate), and callers need no `cfg`. One project
  keeps a patented format out of its default build in this way.
- **Plant necessary unsafe (TS-5).** An empty `unsafe {}` fails under `-D warnings` through
  `unused_unsafe` whether or not `forbid` reaches the crate, so judged by its step alone it proves
  nothing. Plant an `unsafe` call to an `unsafe fn` instead, and assert the ban's own message,
  ``usage of an `unsafe` block``, which on clippy 0.1.99 appeared only with `unsafe_code` on.

## Code (chapter 06)

- **A decoder reaches nothing outside its bytes (CD-10).** With `clippy::disallowed_types` and
  `clippy::disallowed_methods` denied, `clippy.toml` turns ambient authority into a build error,
  where a consumer running the decoder under seccomp would meet it at run time. One project's list:
  `HashMap` and `HashSet` (their `RandomState` reads the system's randomness; `BTreeMap` does not),
  `Instant`, `SystemTime`, `env::var`, `fs::read`, `File::open`, `stdout`, `stderr`,
  `process::exit`, `process::abort` and `thread::spawn`. On clippy 0.1.99 each kind was refused at
  its use, and an exception is scoped the same way: one module started threads through
  `thread::scope` under `#[expect(clippy::disallowed_methods, reason = "...")]`, while
  `thread::scope` anywhere else was still refused. `expect`, unlike `allow`, fails the build once
  nothing needs it. Further entries:
  - A dependency's methods are listed by path, and were refused at their use the same way. One
    project lists `usvg::fontdb::Database::load_system_fonts`, `load_fonts_dir` and
    `load_font_file`, and `std::thread::available_parallelism`, since a core count is system state
    too.
  - The list is per crate, not per module. On clippy 0.1.99 a crate with a `clippy.toml` in its
    own folder was linted by that file alone: the workspace root's ban on `env::var` did not reach
    it, since clippy merges no files. So one decoder file, linked into each decoder crate's
    folder, gives the decoders their list without copies, and repeats every root setting they
    still need, such as the `allow-*-in-tests` ones. A structure check refuses a decoder crate
    without the link, since without it the crate is silently linted by the root's list. A copy of
    the tree keeps links as links: GNU `cp` copied a link named on its command line as a plain
    file, while `cp -r` kept it. The lint canary that proves `disallowed_types` fires (TS-5) is
    linted with the decoder file too.
- **A meter needs no `&mut` (BD-10).** A count in a `Cell<u64>` lets a function that takes `&self`
  charge for the slice it returns, so callers may hold several slices at once. For a total that
  nested items share, each item holds an `Rc<Cell<usize>>` and its own share, and gives the share
  back in `Drop`. In a trial on rustc 1.99.1 the total was 0 again after an early return, and after
  a panic that unwound. Neither type can be shared between threads.
- **A new option does not compile until something decides on it (LN-3).** The function that takes
  an options struct takes it apart with every field named and no `..`:

        let Options { width, theme } = options;

  A field added later is then refused there (E0027 on rustc 1.99.1), as a new variant is by an
  exhaustive `match`. One project had been accepting options and ignoring them.
- **A test of one variant needs no wildcard (LN-3).** `wildcard_enum_match_arm` applies in tests
  too. `let Shape::Circle(r) = shape else { panic!("{shape:?}") };` and `matches!` pass it on
  clippy 0.1.99, so there is no need to allow the lint or to compare `Debug` text.
- **A literal constant's comment is checked (CD-9).** One project's structure step flags each
  `const` or `static` set from a numeric, string or byte literal, other than `0`, `1` and `""`,
  outside `#[cfg(test)]` modules, with no comment above it; attributes between the comment and the
  constant are skipped, and a comment above a run of consecutive constants covers the run. Its
  plant is a `pub const` set to `12_345` with no comment. The shared
  [`rust-checks constants`](../tools/rust/rust-checks/README.md) does the same with a lexer of its
  own, and passes over prose strings. The same program checks hidden characters (CD-7), the
  workspace's lints (LN-1), test floors (TS-6) and the review of a moved tool pin (AD-7).
- **A secret's type never derives `Debug` (DP-3).** A derived `Debug` prints every field, those
  of the types inside included. Write it by hand on the secret's own type, printing the name alone,
  and a struct that holds one can derive its own: on rustc 1.99.1 it printed `Password { .. }` in
  the secret's place. Without any `Debug` there, a derive on the outer struct does not compile
  (E0277), and the quick way to satisfy that is a derived one. A copy of the secret, such as a key
  made from a password, needs such a type too.
- **Dropping a `File` hides a failed close (ER-6).** Some network file systems report a failed
  write only when the file is closed. `Drop` ignores that: with `close` made to fail with `EIO`, a
  program that wrote a file and dropped it had only `Ok(())` to report (rustc 1.99.1). Call
  `sync_all` before a written file is dropped or renamed, and return its error. In a port from C, a
  checked `close` is otherwise lost without a trace.
- **A lock is released by name, not by closing.** `File::lock` lasts until every copy of the
  descriptor is closed, and a child process that another thread has just forked holds a copy until
  it runs its program, close-on-exec or not. With such a child waiting, dropping the locked `File`
  left the lock held, and calling `unlock` first freed it (rustc 1.99.1, Linux). A type that holds
  a lock unlocks it in its own `Drop`. One project's tests found a lock held by nobody in about one
  run in three, and in none of twelve after the change.
- **A float constant keeps its value when shortened (CD-9).** For `excessive_precision`, take the
  number clippy prints. For `0.443_506_852_043_971_f32` clippy 0.1.99 gives `0.443_506_87`, the
  same float; cut by hand to `0.443_506_8` it is two floats away. One decoder had two of six
  constants off by one float this way, seen only as pixels one level out in some images. A test
  that parses the published digits and compares the bits holds it.
- **Check a constant table while compiling (TS-7).** A `const fn` that walks the table, called from
  `const _: () = assert!(is_whole(CODES), "...");`, makes a table that fails it a compile error:
  rustc 1.99.1 stops with E0080 and prints the message. No test has to be remembered or run. The
  loop is written `while let [first, rest @ ..]`, since a `const fn` cannot use `for` on a slice.
  One project checks each of its prefix codes so.

## Testing (chapter 07)

- **Fuzz every decoder (TS-16).** Keep the fuzz crate (cargo-fuzz, on a pinned nightly) outside the
  workspace with a lockfile of its own, and hold it to the same frozen install and dependency
  checks as the rest (TC-3): fetch with `cargo fetch --locked` before `cargo fuzz run`, which
  otherwise resolves the lockfile again, and run cargo-deny over its manifest too. The target
  asserts more than "no panic": what the decoder reports as incomplete really is short, and a
  decoded frame encodes back to exactly the bytes it consumed. A script that runs every target
  takes their names from `cargo fuzz list`, not from a pattern over the manifest (TS-6). Two
  libFuzzer options can quietly make the run weaker than it looks:
  - `-max_len` must reach past the largest limit the decoder enforces, or no input ever tests that
    limit.
  - `-max_total_time=0` means no limit: on nightly-2026-10-15 a run given it was still going when
    `timeout` stopped it at 25 seconds, while `-max_total_time=3` ended in about four. A script
    that takes the time as a setting refuses 0.

  Name the crate with `--fuzz-dir`, and have the script require the run's own count of inputs in
  its log (`Done 1000 runs`) and the path of the binary it started (TS-6). Without the option,
  `cargo fuzz run` started inside a copy of a fuzz crate, kept in a project with a `fuzz/` of its
  own, ran the project's target instead, and exited 0 with an ordinary count.

  That count includes the saved corpus, and `-max_total_time` is not looked at until the corpus has
  loaded. With 1,000 saved inputs of 10 ms each, a run given 3 seconds took 10, tried nothing new,
  printed `Done 1001 runs` and exited 0. The script compares the number on the `INITED` line with
  the one on `DONE`, and fails when they are equal. With `--jobs 2` neither line is printed. The
  count is then the last line that starts with `#` and a number; `fuzzed for N iterations` appears
  only where `-runs` ended the run, and a time limit prints seconds there.

  Planted against a copy of the decoder with its lints removed, an inner length trusted the way
  CVE-2026-41476's was (`payload[start..start + len]`) was found in under 2.1 seconds from an empty
  corpus in each of three runs, and while the saved corpus loaded. Replay the corpus as an ordinary
  test on the stable toolchain, and assert how many inputs it decoded, not how many files it read
  (TS-6): in that project only 3 of 42 decoded to a message.
- **Lower a size the fuzzer cannot reach with `cfg!(fuzzing)` (TS-5).** cargo-fuzz sets that name,
  so `if cfg!(fuzzing) { 64 } else { 32_768 }` lets a small input take the threaded path. rustc
  1.99.1 does not know the name and warns, which a gate that denies warnings refuses. Declare it:
  `unexpected_cfgs = { level = "warn", check-cfg = ['cfg(fuzzing)'] }` under the workspace's lints.
  Lower only a size that decides which way is taken, never a limit that protects.
- **Neither fuzzing nor conformance files show an unguarded bound (TS-5).** Conformance files are
  well formed, and a fuzz target with nothing to compare against sees panics, not wrong colours.
  One project removed the bound that keeps a bitmap's palette from running into its pixels, and the
  whole gate passed, with 65 conformance files and 40 seconds of fuzzing. Plant the loss of each
  bound the decoder relies on. Of eight new plants there, four first stopped at the formatter,
  clippy or the panic inventory. Edits that kept the length (`== 0` to `== 9`), swapped two
  branches or passed an empty list reached the test; `&& false` and a smaller constant did not.
  Neither does a plant that leaves a variable unused or makes two match arms the same
  (`unused_variables`, and `match_same_arms` under `pedantic`, on clippy 0.1.99). In one project 6
  of 20 new plants were stopped so. Change a value and keep every name in use: for a number,
  `b.min(1)` passed, and `b.min(0)` was refused.
- **Plant the bugs with a shared runner (TS-5, CP-3).**
  [`prove-checks`](../tools/rust/prove-checks/README.md) plants one bug per gate step or test in a
  copy of the tree and requires that step to fail for a named reason. It reads only the failing
  step's lines, less those of tests that passed: `cargo nextest` prints a `PASS` line for each, so
  a runner that searched the whole log took a plant as caught whose own test had passed.
- **cargo-mutants reports a hang as its own outcome, and its exit status hides a miss (TS-5).** A
  mutant that never ends is `TIMEOUT` under `--timeout`, listed in `mutants.out/timeout.txt`, not
  counted as caught. On cargo-mutants 27.1.0 the exit status was 2 with missed mutants only, 3 with
  timeouts only, and 3 with both, so a gate reads `missed.txt` and `timeout.txt` rather than the
  status. In a debug build an overflow panics, so a mutant turning `+=` into `-=` was caught by
  `overflow-checks` rather than by an assertion. On the project's decoder the first run missed 17
  of 71 mutants. Property tests that compared whole values never called a getter. Two methods were
  never used and were deleted. Neither size limit was tested at its boundary. `Display` was never
  checked. One project found the same in 8 of its crates. One test in each, over a table of errors
  and their texts, covers it.
- **Have nextest end the other tests at the first failure when it judges mutants (TS-5).** By
  default it starts no more, but waits for those that run, and one slow test then turns a caught
  mutant into a timeout. Give it a profile in `.config/nextest.toml`, `[profile.mutants]` with
  `fail-fast = { max-fail = 1, terminate = "immediate" }`, and run cargo-mutants with
  `NEXTEST_PROFILE=mutants` and `--test-tool=nextest`. In a trial with one quick test and one slow
  one (cargo-mutants 27.1.0, nextest 0.9.146), 5 of 5 mutants were timeouts without the profile, in
  28 seconds, and 5 of 5 were caught with it, in 4. `--timeout-multiplier` multiplies the time of
  one run made before the mutants, alone, so allow for `-j`: one project went from 3 to 10.
- **Give that profile a `slow-timeout` that ends nothing (TS-5).** One with `terminate-after` under
  `[profile.default]` holds in the new profile too, and cargo-mutants reports a mutant whose test
  was only slow as caught. Write `slow-timeout = "60s"` under `[profile.mutants]`: nextest then
  names a slow test and leaves it running, and cargo-mutants' `--timeout` is the only limit. In a
  trial (the same versions) a mutant that made a test slow and broke nothing was caught with the
  inherited limit and missed with this line; with `--timeout` below the test's time it was a
  timeout.
- **One of cargo-mutants' changes is often no change (TS-5).** Joining flags that share no bit, `|`
  and `^` give the same value, so `replace | with ^` survives any test: 9 of 24 survivors in one
  project. Record it as equivalent for the lines that only join such flags. Leaving out every one
  with `--exclude-re 'replace \| with \^'` also drops those whose bits overlap, where the change
  is real.
- **Testing one crate leaves out the tests of the crates that use it (TS-5).** On cargo-mutants
  27.1.0 a function in a crate `low`, tested only from a crate that depends on it, had 5 of 5
  mutants missed, and 5 of 5 caught with `--test-workspace=true`; by default only the mutated
  crate's tests run. `cargo test -p low` exits 0 there with no test run (cargo 1.99.1), where
  cargo-nextest 0.9.146 exits 4. For a quick run, `cargo nextest run --workspace -E 'rdeps(low)'`
  takes `low` and all that depend on it.
- **No library sets `test = false` (TS-6).** Under `[lib]`, it keeps the library's own unit tests
  from running, and nothing says so. With one failing test in `src/`, `cargo test` and `cargo
  nextest run` passed, and so did `cargo clippy --all-targets`, which compiles the test and does
  not run it (cargo 1.99.1, nextest 0.9.146). `test-floor` lists only what nextest does, so it
  missed it too. One project wrote six such tests in a crate whose tests were meant to live in
  `tests/`. Leave the setting out: a library with no unit tests is then a binary with a floor of
  `0`, and the first one added runs and fails the floor until it is counted.
- **A count of failures from nextest is more than its "failed" (AG-2).** On cargo-nextest 0.9.146,
  a run of four tests of which three fail ended with `1/4 tests run: 0 passed, 1 failed`, since it
  stops at the first; `--no-fail-fast` gave `3 failed`. A test ended by `terminate-after` is
  counted apart, as `1 timed out`, so a run with one of each read `1 failed`. A filter that matches
  nothing exits 4, and 0 under `--no-tests=pass`.
- **Peak memory needs a process per test (TS-6).** `VmHWM` is the whole process's high-water mark,
  and `cargo test` runs every test of a binary in one process: on cargo 1.99.1 two tests printed
  the same process id. Read that way, one project measured 22 to 31 bytes per pixel where the truth
  was 3 to 7. Run such tests one process each (cargo-nextest's model), and refuse them under any
  other runner.
- **A second caller can slow the first (SH-7).** The compiler builds a function with one caller
  into it, and may stop when it gains another. On rustc 1.99.1, at `opt-level=3`, a private
  function of 14 steps lost its place that way; `#[inline]` did not restore it, and
  `#[inline(always)]` did. For a feature most inputs do not use, a `const` generic parameter leaves
  its code out of the other form altogether (Eliminate).
- **A copy of the tree builds into its own target directory (TS-8).** Set `CARGO_TARGET_DIR` inside
  the tree from the gate, never in the image, and unset it for cargo-mutants, whose copies would
  all inherit the one path. A shared directory lets one copy's test binary run for another, and the
  verdicts are then wrong both ways: on cargo-mutants 27.1.0 with `-j4`, a crate with 6 of 17
  mutants uncaught was reported in three runs as 5, 9 and 9. Another such run called caught a
  mutant that no test can catch, and one mutant's log showed another's value failing the test. With
  `-j1` the count was right. One project's shared directory gave 226 of 300 as missed; its script
  now unsets the variable, and refuses a run in which a mutant known to be caught is not.
- **A tool installed from git builds in an empty target directory (TC-3).** In one that had built
  an older commit of a tool from a workspace, `cargo install --git --rev <new>` on cargo 1.99.1
  installed the old binary, byte for byte, reported `Replaced package` with the new hash and exited
  0. The version was the same in both. Install with `env -u CARGO_TARGET_DIR`, and cargo uses a
  temporary directory of its own. Repairing an install already made takes `--force` as well.
- **The interface (TS-15, TS-24).** `xdotool key F3` can press more than F3: under Xvfb, xdotool
  3.20160805.1 sent it with Alt held, having found the key's symbol on a level that needs Alt. A
  handler that ignores modifiers passes such a test and a correct one fails it. `xdotool key 69`,
  the keycode, sent F3 alone; `xev` shows what arrives. To show that a window does not wait for a
  slow read, give it a FIFO that nothing has opened to write: it blocks until the test writes,
  with no sleep to tune. One project checks painting by counting the pixels of the expected colours
  from another X client, which needs no reference image.
- **Test the failure paths inside the sandbox (TS-5).** A system-call filter applies to a program's
  own error handling too. The default panic message calls `gettid` (rustc 1.99.1, seen with
  `strace`), so under a filter that kills on it, a `catch_unwind` never gets to catch: the process
  is dead first. One project's fallback for a failing renderer was unreachable in this way, with
  every test of the normal path green. Panic, run out of memory and report an error under the
  filter. Its test that a filter was on also passed with the filter removed, since `Seccomp: 2` in
  `/proc/self/status` was the container's own. Compare `Seccomp_filters` with the count before.
- **Drawing, quitting and shared files (TS-24, TS-11).** An event loop can go to sleep with a
  change still undrawn: a test that draws 20 frames, each asked for by the one before, hangs when
  it does. A program that quits just after a dialog closes can lose what the dialog led it to save,
  so one test does that. A file other programs also read, such as the desktop's list of recent
  files, is read in a test by the library they use, and what that library writes is read back; for
  GLib it took one project about 20 lines.

## What it does not replace

The lints refuse a panic a decoder could reach, and fuzzing looks for the inputs that reach one
the lints were not there to refuse; neither shows that the decoder decodes correctly, or that its
size limits hold before it allocates. Those stay with property tests (TS-16), mutation testing
(TS-5), and review.

# 10 Shipping

How a change goes from an agent's working tree to the main branch. The cycle is the same whether a
person or an agent drives it; the rules exist because an agent drives it many times a day, and a
step that depends on someone remembering fails exactly when attention is elsewhere.

**Build the ship tooling as code, from day one.** The rules below were first written as prose and
copied into each project's scripts by hand; three rounds of prose patches in four days, each
hand-copied into four repositories, is the lowest rung of the ladder chasing the highest. Keep one
ship tool, owned by one repository, vendored (RP-4) and configured per project, with its own tests.
The detailed rules in this chapter are then requirements on that tool and the tests it must pass.

## The cycle

### SH-1 (SHOULD) An agent commits and pushes only when authorized, and an authorization covers one cycle.
Passing checks, an approved plan or "looks good" are not authorization. Where a person grants
standing permission to push, the project's agent instructions record it.

**Why:** passing checks and an approved plan say the work looks right, not that the person wants it
shipped now. A permission read as standing quietly covers changes the person never saw.

**Enforced by:** Administer — the ship skill or instructions. Missing Engineer control: the agent
harness's permission settings ask the person before every `git commit` and `git push`, unless
standing permission is recorded.

### SH-2 (MUST) The cycle is: test, review, harvest, commit and push, learn.
Time each step and report the timings. Review is the costly step and the least worth repeating:
give it the whole diff once, fix everything, then re-run the tests rather than review again —
unless a fix restructures control flow, touches authentication or credentials, or changes a release
or deploy script; then review that fix's delta alone. A rehearsal of a release script's affected
paths (DE-9) may stand in for that review.

**Why:** each step catches what the others miss, and a skipped step leaves no trace in the result.
A second full review after small fixes repeats the costliest step for the least return.

**Enforced by:** Administer — the ship skill. Engineer for the order of the final steps (SH-10).
Missing Engineer control: the ship tool records each step and refuses to commit until test, review
and harvest are recorded for the tree.

### SH-3 (MUST NOT) Ship unreviewed code.
Review has two parts every time: the coercion pass (BD-2), then a review agent given the whole
diff, the project's agent instructions, README and known hazards, asked for correctness bugs first,
each with a concrete failure scenario. Every finding is fixed, or disputed in the ship report with
a reason — never dropped silently. Real but out-of-scope findings go to the notes (RP-3). A
finding that rests on how a dependency behaves (a library, an action, an API's default) is settled
by reading that dependency's source or schema at the pinned version, in the file that actually
runs (an action's `action.yml` names it), before anything changes. One qualified "as I recall",
or with no citation, is read the same way; another reviewer agreeing is not a reading.

Where the code can be run, the reviewer runs what they suspect, in the sandbox the project uses for
untrusted input. A finding then comes with the smallest input that shows it and what was measured
(time, work counted, memory), and that input becomes its regression test.

**Why:** self-review misses what the author assumed. Nearly every ship's review has found at least
one real defect. Review is wrong too, most confidently about code the project does not own. One
finding said GitHub's GraphQL `rulesets` field leaves out an organization's rulesets by default;
its schema gives `includeParents` a default of `true`. Another, "as I recall", said an action's
post step fails the job when revoking its token fails, and asked for revocation to be turned off;
at the pinned v3.4.0 the revocation sits in a `try` whose `catch` only warns.

An interpreter for untrusted programs had passed tens of thousands of fuzzing runs, 800 tests and
about 250 planted bugs. A reviewer who had to run what they suspected then found 16 defects, as
that project reports. The fuzzer had given each input a small allowance, so it could not see cost.

**Enforced by:** Administer — the ship skill. Missing Engineer control: the ship tool refuses to
commit a tree without a review record for its diff that lists each finding as fixed or disputed,
and ties each finding about a dependency's behaviour to the source path and commit it was read at.

### SH-4 (SHOULD) Review with several agents, on different models, each with its own brief.
Three briefs matter: housekeeping (the comment rules, prose, debris); correctness (bugs first, each
with a failure scenario, plus the coercion pass); and coherence (where one artifact contradicts
another — a doc against the code, a test's name against what it asserts, a plan against its
implementation). A finding two reviewers raise independently is likely real; where two disagree,
measure rather than pick one.

**Why:** each brief finds what the others miss. On one ship the correctness review found a cached
clock refusal and the coherence review found a guide claiming every response was JSON; neither
found the other's.

**Enforced by:** Administer — the ship skill. Missing Engineer control: the ship tool records which
briefs and models reviewed the diff and refuses fewer than the three briefs.

**Prior art:** DO-178C's independence of verification: whoever verifies is not whoever wrote it.

### SH-5 (MUST) Harvest before committing: decide, every ship, what goes into the notes (RP-3).
"Nothing durable this ship" is a valid outcome if it is a decision, not a skipped step.

**Why:** a harvest left to memory is skipped when a ship is rushed, and what the session learned is
lost with it. A decision made every time makes a skipped step visible.

**Enforced by:** Administer; Engineer where the ship tool records the decision. Missing Engineer
control, where the ship tool does not yet record it: a required harvest argument to the commit
step, either a notes diff or an explicit "nothing durable".

### SH-6 (MUST NOT) Force-push, rewrite pushed history, or skip hooks.

**Why:** pushed history is what everyone else built on, and a skipped hook is a check that silently
did not run.

**Enforced by:** Engineer for force-pushes and history rewrites: branch protection on the remote,
where available, recorded and checked for drift (RP-8). Hooks cannot be made unskippable
(`--no-verify`), so SH-10's gate re-runs every check a hook makes.

### SH-7 (MUST) Report what was checked, not "it works".
Name the tests that ran, what was skipped and why, and which live systems were or were not
exercised. A service that cannot run end to end off its server is never reported as working.

A step that judges time (a long-task gate, a deadline, a benchmark) records the host's load beside
its result (the 1-minute load average and the core count). A failure at a load above the core count
is reported as contention, and the step runs again once the host is quiet; the ship waits for that
run; a failure on a quiet host is the code's. The gate is not loosened, and its threshold is not
raised to pass under load. A benchmark also names what it measured. Instruction counts and wall
time disagree when one side works on threads: under Callgrind a new image decoder matched the one
it replaced, while by wall time it was 17 to 28 ms slower, because the old one spread its work over
threads of its own; pinned to one core (`taskset`), wall time agreed with the counts. A comparison
reports both, or names the one it gates on and why.

Where a gate waits for a quiet host, it does so right before each timed step, with a deadline, and
reads the load again after it. A wait at the start of a long gate says nothing about the step that
runs twenty minutes later. Where a benchmark takes many turns, the script itself drops each turn in
which the machine was not otherwise idle, and prints how many it dropped.

Before correcting a step that fails under load, read it uncorrected on a quiet host and compare it
with its limit. If it nearly fails there too, load was only the last push: find what the time is
spent on, and measure again any limit that was taken on another machine.

A change made for one kind of input is measured on the others as well, in instructions (BD-10)
against a recorded count, since a slowdown of 1 or 2 percent is lost in the noise of a clock.

A gain is measured against the build that is landed, made from a named commit in the same run, and
the report gives both commits. A binary left over from earlier work is some older version, and the
gain then includes changes that landed long ago.

A benchmark of a faster path (a cache, a second instance handing over to the first) proves in the
measured run itself that the path was taken: a counter, a log line, a trace. That it was taken when
started by hand says nothing about the harness, which starts it in another environment. A time
taken in a container is a time for that container, so a claim about a user's desktop is measured on
one.

A step that fails from load again and again can measure the load's effect instead: time a fixed
piece of work just before and just after each sample, and divide the sample by how much slower than
its reference that work ran. Use the faster of the two runs, so that a hiccup in one cannot excuse
slow code, and never divide by less than 1, so that a machine faster than the reference does not
make the code look slow. Before believing a failure, sample again, up to a fixed number of times,
and judge the lowest. The threshold stays as it was, and a planted slowdown must still fail with
the host loaded (TS-5). The reference time holds for one machine, so it is recorded with the
machine it was taken on.

The fixed work must slow as the measured code does, so it is work of the same shape (the same mix
of branches, memory and arithmetic) on other data and through other code. Show that it does: run
both beside a busy loop pinned to the other hardware thread of their core, and compare how much
each slowed. Cap the correction, since the lowest of several corrected samples is the one corrected
the most; a sample that needs more than the cap is reported as contention, not as a pass.

A test that compares two costs on one thread reads the thread's own running time, not the wall
clock, so time spent waiting for a processor is not counted: `CLOCK_THREAD_CPUTIME_ID`, or where
that call is out of reach, the first field of Linux's `/proc/thread-self/schedstat`. Yield the
processor just before each reading of that file, since it is brought up to date only when the
scheduler runs. Running time leaves out sleep, I/O and other threads' work, so it cannot stand for
how long a user waits. Nor does it hold still under load, when threads share a core: a fixed limit
still needs the correction above. The ratio of two costs does without it only when their samples
are taken in turn.

Reading the clock takes time too, and the yield and the read of that file can cost more than a
short piece of work. Make each sample long enough that this cost is a small part of it. Where that
cannot be done, time an empty sample the same way and subtract it.

Where each input's best of N samples is compared with another's, take one sample of every input,
then go round again, N times. Samples of one input taken back to back share the same busy moment.
Ten identical inputs were timed, best of 5, beside a load that came and went on the other hardware
thread of the same core. Back to back, the dearest came out over 1.3 times the cheapest in 160 of
200 trials, by the wall clock and by the thread's running time alike; taken in turn, in 28 by the
wall clock and 30 by running time. Taking turns lowers the odds and does not remove them: with the
load on the same hardware thread it made no improvement (24 and 35 of 200 by the wall clock). So
the limit keeps a wide margin over what a clean tree measures.

**Why:** of the reporting rules, this is the one that most often separated a real result from a
plausible one. A browser gate that fails on any task over 50 ms failed three runs on tasks of 52 to
66 ms, in tests the change never touched, while another project's mutation run held the load
average near 28 on 12 cores. The same tree passed once the host was quiet. Read without the load,
those failures would have been reported as the code's. Another project's timed test failed twice
from load alone. Corrected as above, it reads as normal with 16 busy loops on 8 threads, and its
planted bug still fails by a factor of 17 or more, as that project reports it. A third project's
test of the ratio between two costs failed three times in two days on a busy machine. By the wall
clock the ratio had read 22; by running time it read 4.6 beside 24 busy loops and 4.8 alone. In a
trial for this rule, work of 0.31 ms read as 0.02 ms from `schedstat` without the yield, and as
0.31 ms with it; beside 24 busy loops on 12 processors the same work's running time doubled.

A project's gate waited for a low load before it began. The run takes 25 minutes, another project's
build started meanwhile, and a timed step failed falsely.

In a project that timed cases of about 10 microseconds this way, most of what it read was the clock
itself. In a trial for this rule, an empty sample read as 7 microseconds (the median of 2,001), and
work of 14 microseconds as 21. The empty sample was not steady either: its lowest reading was 3.6,
which is why a longer sample comes before subtracting.

A project that tried the correction used a chain of multiplications as its fixed work. With every
hardware thread busy the chain slowed by 6% and the measured code by 40 to 50%, because two threads
shared a core and the chain leaves most of a core idle. In a trial for this rule (Xeon E-2186G, a
busy loop on the core's other thread), code that parsed numbers into a list took 2.0 times as long,
a chain of multiplications 1.0, independent additions 1.6, and code that hashed words into a table
2.0.

The project with the chain then read its check on a quiet machine: 59.6 ns against a limit of 60,
set on another machine. Of that, 43 ns went on a list that grew by doubling. Reserving its room
once brought the check to 16.8 ns, with the limit unchanged and no correction needed.

Code added to an image decoder for films alone made still pictures cost 1.2% and 1.7% more
instructions, and the gate's counts showed it. An inner loop now looked up a feature that stills
never use, and a function that had gained a second caller was no longer compiled into its first.

A project reported a decoder as 20 to 25% faster, against an old binary. Against the landed build
it was 5 to 14%.

One project's times after a change matched those from before it, because its cache was never hit.
The benchmark was a Python script, the cache's key covered the environment, and Python adds
`LC_CTYPE=C.UTF-8` to its own environment, and so to its children's, when the locale is C, unset or
not installed (3.14.4). A system-call trace had shown the fast path working, started from a shell.

**Enforced by:** Administer. Missing Engineer control: the ship tool prints the report's list of
checks from the gate's record (SH-10), so it is not written from memory, and a timed step records
the load itself.

### SH-8 (MUST) The commit message carries the narration comments may not.
Subject in the imperative; the body says why, what it enables and what it rules out.

**Why:** the commit body is the one place narration stays true: it is fixed to the change it
describes. Without it the reason for a change survives only in a session that has ended.

**Enforced by:** Administer. Missing Engineer control: a commit-msg hook that refuses a message
with no body; whether the body says why needs a reader.

### SH-9 (SHOULD) After the push, decide what the standard could learn from the ship.
A trap any project could hit, a control that closes a gap in a rule, rule text the ship showed to
be wrong or ambiguous. If nothing qualifies, the report says so in one line; if something does, it
goes to whoever keeps the standard, with its evidence.

**Why:** lessons reached the standard only when someone asked for them.

**Enforced by:** Administer; Engineer where the ship tool refuses to start the next ship while the
last one's decision is unrecorded. Missing Engineer control, where the ship tool lacks it: that
refusal.

## The gate

### SH-10 (SHOULD) Ship only the tree the checks passed against, proven by its hash.
Every check runs through a wrapper that records the git tree it ran against, at its start and its
end. A check whose tree changed while it ran is stale. The commit step takes the tree hash as a
required argument, hashes the tree again itself, and refuses unless both match and the latest run
of the gate and of the full suite each passed against it from start to finish. It also refuses
unless HEAD is the remote's main branch (or, resuming after a failed push, its one non-merge child
already holding that tree). Every edit — the harvest and the review fixes included — comes before
those final runs. Requirements the tool must meet, each learned from a hole a review found:
- Compute the tree in a scratch index seeded with `git read-tree HEAD`, then `git add -A`, which
  takes every untracked file not ignored, so SH-15's path check judges that tree. Never seed it
  with a copy of the real index: git trusts a copied entry's size and modification time, so a
  same-size edit made in the same second hashes as the old content. Never export the scratch
  `GIT_INDEX_FILE` to anything else.
- Let one gate run at a time in a working copy: its entry point takes a lock on the output folder
  and refuses a second run. Two at once judge each other's half-built files, and either may pass.
  An agent that took a background run for finished started the next one beside it.
  The same goes for any helper that works in a copy or a build folder it shares with its next run,
  such as one that tries planted bugs.
- Name the remote ref in full (`refs/remotes/origin/main`): a local branch called `origin/main`
  resolves first.
- Run under `LC_ALL=C`, and read file names with `-z`: under a UTF-8 locale a `grep -z` over file
  names skips a Latin-1 one, and without `-z` git quotes a non-ASCII path so no pattern matches it.
- Where a pre-commit hook makes a check, refuse unless the hook is enabled and executable (git
  skips a non-executable hook with only a warning), and run every check the hook makes in the gate
  too, over everything added since the remote's main: a commit made with `--no-verify` was never
  judged.
- Judge the commit message with the secrets check (SH-12); no gate reads a message.
- Read any configuration that weakens or selects checks from the remote's main as well as from the
  tree, and hold the change to both: a commit that drops a check from the tree's config is still
  held to it.
- Guard the push itself: compare `url.*.insteadOf` configuration before and after the commit (a
  hook can redirect the push to a decoy), push `"$sha^{commit}"` (a tag named after the hash
  shadows it), set `GIT_NO_REPLACE_OBJECTS=1`, and refuse more than one push URL.
- A refusal after the commit never says nothing was committed or pushed: the commit may already be
  on the remote, and a person told otherwise may reset a public commit.
- Print the diff from the tree the review saw, so the report names what shipped unreviewed (SH-2
  allows fixes without a second review).

**Why:** a full suite ran while the agent edited the release script it tested; the run passed, and
only memory said it no longer counted.

Two runs of a helper that tries planted bugs shared one copy of the tree, and what they reported
was garbage. The helper now takes a lock (`flock --nonblock`) and refuses.

**Enforced by:** Engineer — the ship tool, with a test per requirement, mutation-tested. Known gap:
an edit made and undone during a run is not seen. The next rung, if that ever lets an unchecked
tree through, is Eliminate: run the final checks against a snapshot the agent cannot edit.

**Example:** [`tools/ship/commit-and-push`](../examples/tools/ship/commit-and-push),
[`tools/ship/tree-hash`](../examples/tools/ship/tree-hash).

### SH-11 (SHOULD) Judge every check by its exit status, and run commit, push and release as one script that stops at the first failure.
Never read a verdict from filtered output: `check | tail -1` replaces the status with `tail`'s.
Lint, formatting, type checking, the hook's checks and the host-only tests (TS-10) run from one
gate script. Commit, push and release run from another, which on a second run resumes from
whichever step already happened. The suites and rehearsals a ship calls for (SH-13) run from a
script too, after the gate and only once it has passed, never as a hand-typed chain. A finding
and a crash never share an exit status: a checker that exits 1 for a finding cannot be told from a
runtime that exits 1 on an uncaught exception, so findings get their own code. The exit status
is necessary, not sufficient: a test runner can exit 0 having failed (TS-3's top-level `after`
hook under `--test-isolation=none`), so the gate also refuses a run whose output lists a failure.
It reads failure lines, not counts: under the TAP reporter, Node 26.13.0 reports that case as
`# fail 0`, and the failure shows only as a top-level `not ok 3 - <file>` with
`failureType: 'hookFailed'`. Any `not ok` at column 0 fails the run unless a `# TODO` or `# SKIP`
directive follows it; node:test escapes a `#` in a test's name as `\#`, so match the directive
with `[^\\]# (TODO|SKIP)`.

A tool that leaves its results in a file deletes the last run's before anything that can make it
exit, its own argument and disk checks included, and ends with a line only a finished run prints.
Otherwise a run that refused to start leaves the old results to be read as its own.

The gate runs its quick checks first: formats, lists, counts and floors that need no test run come
before the suite, so that a slip in one costs seconds.

**Why:** `lint | tail -1` showed "Checked 247 files" with the error above it, twice in one session;
`gate | tail && git commit` shipped a failing test; a commit joined to a release with `;` was
refused by its hook while the release ran anyway, restarting a service for nothing; and a ship's
timed steps, chained by hand with `;`, ran a 22-minute rehearsal after the gate had already
failed. A mutation run stopped at once for lack of disk; its list of missed mutants still held the
run before's, which was read as the answer, and the `grep` that read it hid the refusal.

A wrong floor for a test count (TS-6) failed one project's gate only after all 925 tests had run.
It is now checked before the gate, in about a minute.

**Enforced by:** Engineer — the scripts.

**Example:** [`tools/ship/steps`](../examples/tools/ship/steps),
[`tools/ship/timed`](../examples/tools/ship/timed).

### SH-12 (MUST) Scan what is pushed for secrets and sensitive data.
Patterns for shaped secrets (cloud keys, private-key bodies, passwords in URLs, the project's own
token prefixes); and, for secrets with no recognisable shape, a committed list of SHA-256 digests
of known high-entropy values, matched against the hash of every run of token characters in an added
line. Never list a low-entropy value: a digest lets anyone confirm a guess at it. The scanner reads
the digest list from the base as well as the tree (so one change cannot delete a digest and add its
value), and reads an allow list the inverse way (an entry counts only when both base and tree hold
it). It scans the commit message too. Requirements the tool must meet:
- Follow each hunk's line counts in a unified diff: an added line that reads `++ token` appears as
  `+++ token`, and one taken for a file header is never scanned. Never take a file name from a
  `+++` header: git ends one whose path holds a space with a tab, and C-quotes one holding a quote,
  a backslash or a non-ASCII byte (`+++ "b/q\"x.md"`), so a reader that slices off `b/` carries the
  tab or the quotes into the name, or skips the file. Take names from `git diff --name-only -z`,
  diff each file alone, and pass `--literal-pathspecs` (or set `GIT_LITERAL_PATHSPECS=1`):
  otherwise a file named `*.md` diffs every Markdown file, and one named `:(glob)x.md` matches
  nothing and passes unscanned. Even a literal pathspec matches a directory's contents: a change
  that deletes the file `a.ts` and adds `a.ts/in.yml` lists both names, and the diff of `a.ts`
  alone prints `in.yml`'s added lines again, under the other file's name and kind. List the files
  to diff with `--diff-filter=d`, since a deleted file adds nothing and only a deleted file can
  share its name with a directory, and keep the full list for the check of forbidden paths. Test
  with planted names: a quote, a space, a non-ASCII byte, a glob, pathspec magic, a deleted file
  replaced by a directory, and a line beginning `++`.
- Diff with `--text` and grep with `-a`, under `LC_ALL=C`. Without them, git shows a file it judges
  binary (one with a NUL byte near its start) only as "Binary files differ", and GNU grep under a
  UTF-8 locale, meeting a byte that is not valid UTF-8, prints "binary file matches" and suppresses
  the matching lines. Either way the content passes unscanned while the gate reports clean.
- Fix every flag that lets configuration change what `git diff` prints: `--no-ext-diff`,
  `--no-textconv`, `--no-color` and explicit prefixes. A user's `diff.<driver>.textconv`, selected
  by a tracked `.gitattributes`, rewrites the added lines just as an external diff does: with one
  in place, an added `secret` printed as `SECRET`, and only `--no-textconv` showed the line as
  committed.
- Write a token's prefix rule as a lookbehind, not `\b`: no word boundary falls between `bot` and
  the digits of `bot<id>:<token>`, or after the `_` of `KEY_AKIA...`.
- Keep placeholder rules case-sensitive: `[A-Z_]+` under the `i` flag matches every word, so a
  letter-only password passes. Make the user part of a URL-password rule optional
  (`redis://:pw@host`).
- Match an exemption's key with the same case rule as the finding it drops. A password finding
  matched without regard to case, with its exemptions for references (`config.x`,
  `password: string`) matched case-sensitively, flags `ownerPassword: config.x`. Exempt a
  constant's name only in source files of a language that has named constants, never in YAML,
  `.env` or JSON, and only where the name is followed by characters that end a reference there
  (`;`, `,`, `)` or `}`) and then by a colon, white space or the end of the value
  (`[;,)}]+(:|[[:space:]]|$)`). A scanner that wanted the terminator last refused the default
  parameter `password = PASSPHRASE): Promise<void> {`; one that let any code follow it passed
  `password=AB}k8sXq29zz`. With the terminator optional, `OWNER_PASSWORD: K7QX9P2M` in YAML passed
  as a constant, and with the exemption allowed in YAML, so did the flow style
  `{password: K7QX9P2M, user: app}`. Test each exemption in every case form the finding accepts,
  and against an all-caps literal, and one holding a terminator, in each kind of file.
- Scan the message as git will store it. Without an editor, `git commit -F` and `-m` clean a
  message only of whitespace: `#` lines, and everything below a scissors line, are kept and pushed.
  A scanner that first strips them, as git would in an editor, never reads text that reaches the
  remote. Commit with `--cleanup=strip`, and scan the raw text wherever the scanner reads a
  message.
- Test that the scanner can fail: put the invalid byte inside the secret's value, under a UTF-8
  locale the script must override.

**Why:** a scan whose hits a person reads finds what that person notices. Each requirement above is
a hole a review found in a scanner that was already in use. Three repositories took names from
`+++` headers, and in one a staged file named `q"x.md` passed its hook unchecked; this standard's
own hook passed a file named `:(glob)zz.md`. A scanner that stripped `#` lines from a commit
message, to read it as git would, passed a message whose body was a commented-out cloud key, and
git stored that line.

**Enforced by:** Engineer — the scanner, in the hook and the gate. Patterns do not find personal
data; that stays with review (DP-1).

**Example:** [`tools/ship/secrets_check.sh`](../examples/tools/ship/secrets_check.sh).

### SH-13 (SHOULD) The steps a ship needs are read from the paths it changes, as data.
Which suites a change calls for — end-to-end tests for anything a screen depends on, a deploy
rehearsal for a change to deploy files — is kept as data: a pattern over changed paths, the step's
label and its exact command. The commit step diffs the remote's main against the shipped tree and
refuses unless the latest run of every matching step passed against that tree. It fails closed: an
invalid pattern or malformed line refuses the ship; the rules are read from the remote as well as
the tree, so one ship cannot drop the step it needs; a rename lists both names. The command a rule
names and the command a step's record holds are compared in one form: a timer that records a
script's path resolved to an absolute one resolves the rule's the same way, or a rule naming
`deploy/rehearse.sh` never matches a rehearsal that passed.

A gate that saves time by testing only the packages a change can affect needs more than their
declared dependencies. A test may read another package's files by path (a fixture, a fuzz seed, a
shared script), so a check finds each such path and requires that a change to it selects the
package that reads it. A path no pattern names selects everything, and a run of the whole gate
still judges the selection.

**Why:** a table of which suites to run, applied from an agent's memory, was skipped. Its first
encoding failed open four ways — an invalid regex counted as no match, a last line without a
newline was skipped, the file could edit away its own rule, a rename hid the old path.

One project's gate chose packages by their dependencies and by a table of paths. Two tests that
read other packages' files were missing from the table. A run of the full gate found one of them. A
check now looks for such paths, with a planted bug to prove it.

**Enforced by:** Engineer — the ship tool.

**Example:** [`tools/ship/required`](../examples/tools/ship/required),
[`tools/ship/required-steps`](../examples/tools/ship/required-steps).

### SH-15 (MUST) Every file a ship adds is one the change meant to add. (PROPOSED)
A fugitive file is one that reached the repository by accident: test output, an agent's planning
notes, a probe, a dump. It enters through a sweeping stage (`git add -A`, which SH-10's tree
computation uses) or a missing ignore entry, and once pushed it stays in history (SH-6).
- **Eliminate:** tools write generated output outside the work tree or into one ignored directory,
  and an agent keeps its scratch files outside the repository.
- **Engineer:** `.gitignore` ignores everything by default and re-admits the declared layout
  (`/*`, then `!/src/`, `!/test/` and the rest of RP-7), so an untracked fugitive is invisible to
  `git add -A`. The commit step lists every path added since the remote's main and refuses one
  that matches no pattern in a committed list of allowed paths, or exceeds a size limit. A new kind
  of file is then an edit to that list in the same change, where review sees it, and the list is
  RP-7's missing layout check.
- **Administer:** the ship report names every added file, apart from the diff.

**Why:** committed browser-test results grew repositories by hundreds of megabytes, and old agent
planning-session files were committed and stayed. Most fugitive files are harmless, as fugitive
dust is until it is disturbed; the same path carries a `.env`, a database dump or a core file. The
secrets scan (SH-12) judges only contents shaped like a secret; a file's path and size are the
cheaper signal, and they catch the dumb cases too.

**Enforced by:** Engineer — the default-deny ignore file and the commit step's path check. An
ignore file does not cover a file already tracked, so the path check is the one that holds. On an
existing repository, list every tracked path against the allowed list once: remove the fugitives
already there, and rotate anything they exposed, since history keeps them.

**Prior art:** fugitive emissions in industrial hygiene, releases that escape the designed stack or
vent, controlled by enclosing the source rather than cleaning up after it; allow lists over deny
lists.

**Example:** [`tools/ship/allowed-paths`](../examples/tools/ship/allowed-paths), read by
[`tools/ship/commit-and-push`](../examples/tools/ship/commit-and-push).

## Shell scripts

Ship and deploy tooling is often shell, and shell fails open in ways that look like success. These
were each met in a real script.

### SH-14 (SHOULD) Ship and deploy scripts run strict, isolated bash.
- `#!/usr/bin/env -S bash -p` and `set -eEuo pipefail`. `-p` imports no exported functions and
  reads no `BASH_ENV` or inherited `CDPATH` (a function named `command` outranks the builtin). `-E`
  makes an `ERR` trap apply inside functions too; without it, a trap that reports or translates
  failures never runs for an error in a function, and the script exits with whatever status that
  command had, which its caller may read as a finding rather than a crash.
- Under `set -e`, a command whose failure must stop the script never sits left of `&&` or `||`,
  where bash exempts it: in `git read-tree HEAD && git add -A`, a failed `read-tree` skips `git
  add` and the script carries on to hash a stale index. Group the chain and end it with an explicit
  `die`.
- Set `shopt -s inherit_errexit` too. Without it bash turns `set -e` off inside `$(...)`: in
  `dir=$(release)`, where `release` runs a gate and then prints a folder, a failed gate is passed
  over and the script exits 0 (bash 5.3). The option does not help `dir=$(release) || exit 1`,
  since the `||` still switches `set -e` off for everything `release` runs. Write the plain
  assignment, with `local dir` on a line of its own, or end each command inside with its own `||
  return 1`. One project set the option after finding the first form, and its release script used
  the second: with the install test failing, the function still returned the build as good to
  publish. ShellCheck's optional `check-set-e-suppressed` reports the second form (SC2310), and
  each deliberate test of a function with it. `# shellcheck enable=check-set-e-suppressed` at the
  top of one script turns it on there alone, so start with the scripts that release or deploy. Its
  report of the first (SC2311) is silent on ShellCheck 0.11.0 when the options are set as `set -euo
  pipefail` on one line, so do not wait for it.
- A time limit around a tool that has a limit of its own is the longer of the two, and the script
  prints the exit status. `timeout 60` around a tool that waits 60 seconds for something it needs
  ends it before it can say what was missing, and all that is left is status 124.
- A command kept quiet writes its output to a file, and the script prints the file when it fails.
  It does not run the command again, louder, to show why: the second run can pass, or fail for a
  reason of its own. One script built its image again with `--progress=plain`, which Docker's old
  builder refuses as an unknown flag, so that message would have stood in place of the real one.
  Nor does it send errors to `/dev/null`: a listing that failed that way was read as an empty one,
  and a check reported that every package had 0 tests.
- Never test membership by joining an array into a string. With `IFS=$'\n\t'`, a common strict
  setting, `" ${names[*]} "` joins with newlines, so `[[ $s == *" two "* ]]` is false for a name
  that is there (bash 5.3): a runner given two plants by name ran none and exited 0. Loop over the
  array, and fail when the selection matched nothing (TS-6).
- Under `pipefail`, read a log to its end (`grep >/dev/null`, not `grep -q`), or write it to a
  file and grep the file: `grep -q` quits at the first match, the writer upstream dies of SIGPIPE
  (141), and a real failure reads as something else. It fails whenever the writer writes again
  after the match: on bash 5.3, a single 300 KB write failed in 50 of 50 runs and a single 60 KB
  write in none, while any separate write after the match failed every time, even an empty line. A
  test with a short log in one write passes, and a mutation script then reported real kills on
  full-suite logs as inconclusive. `head -1` quits early in the same way. Test the filter with a
  log larger than the pipe buffer (64 KiB).
- Tee a step's output with `tee -i`. Ctrl-C reaches the whole process group, so a plain `tee` dies
  with the step, and what the step writes while it cleans up meets a closed pipe: on bash 5.2 and
  coreutils 9.7, a step that wrote three lines from its `INT` trap died of SIGPIPE (141) with none
  of them in the log and its own exit status (7) lost, while under `tee -i` all three were logged
  and the status kept. In one ship, a step killed that way left its container behind.
- `unset CDPATH` as well, in case the script is ever run without `-p`: with it set, `cd` may print
  the directory it chose, and `$(cd "$d" && pwd)` returns two lines. Test by the relative path the
  ship uses, since `cd` ignores CDPATH for an absolute one.
- Resolve paths physically (`cd -P`), and keep a command substitution's trailing newline when it
  matters (`pwd; printf x`): a directory name ending in a newline forged a ledger entry.
- Change to the repository's top before using git pathspecs, which are relative to the working
  directory: a helper run from its own directory listed nothing and reported clean.
- Run commands that come from configuration through `env --`, and give each gate step `</dev/null`,
  so a step that reads stdin cannot swallow the rest of a `while read` loop.
- A check typed into an agent's interactive shell is not the check a script runs: there `grep` may
  be an alias or function with other defaults (skipping binary files, obeying gitignore).
- Wrap the whole body in one compound command, `{` on the first line after the shebang and
  `exit "$status"` then `}` on the last, so bash reads all of it before running any. Bash reads a
  script as it runs it, so an edit made in place while it runs changes what it runs: on bash
  5.3.9, a line inserted near the top of a running script was executed, while the wrapped script
  ran exactly what it had started with and ignored a line appended after its closing brace. A run
  that plants a bug per control, hours long, died at the 124th of 125 plants with "syntax error
  near unexpected token" after a plant was added to its file; a shifted read that lands on valid
  commands runs them silently instead. A `main` function called on the last line, followed by
  `exit`, does the same. A check refuses a script under `tools/` that does neither.
- Lint every script with ShellCheck, at a pinned version and its default severity, finding the
  scripts by their first line so that a new one is not missed. Rewrite what it reports rather than
  suppress it (LN-8). `bash -n` checks syntax alone, and most shell defects are valid syntax: a
  planted-bug runner held its patterns in double quotes, and the backticks in one ran
  `std::env::var` as a command. ShellCheck 0.11.0 reports that (SC2006), as it does an unquoted
  variable (SC2086). Its first run over this standard's own 16 scripts gave nine findings in five
  of them, none a defect, and each was rewritten in a line or two.

**Why:** bash's defaults let a failed command pass silently and let the caller's environment change
what a command means. A ship script run that way can report a check as passed that never ran.

**Enforced by:** Engineer — each item has a test in the tool's suite, mutation-tested (TS-5).

**Example:** [`tools/ship/`](../examples/tools/ship/), and its test in
[`test/ship/hardening.test.ts`](../examples/test/ship/hardening.test.ts); ShellCheck runs from
[`test/shell.test.ts`](../examples/test/shell.test.ts).

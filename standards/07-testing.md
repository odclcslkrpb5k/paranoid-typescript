# 07 Testing

A test an agent writes from its own reading of a problem shares the agent's blind spots: it
restates the happy path the agent already believed. Most of this chapter is about making tests
prove something anyway.

## What a test may touch

### TS-1 (MUST NOT) Let the default test suite reach a live system.
The everyday suite uses fakes, scripted transports and recorded responses. A test that must touch a
live system is a separately named task, run deliberately, and with the owner's agreement for
anything beyond a test account.

**Why:** some production APIs bill every call, failures included, and have no safe sandbox; others
hold real customer data. A test that reaches one does real damage or real spending.

**Enforced by:** Engineer, by making the network unreachable rather than asking tests not to use
it: run the suite in a container with no network at all (`network_mode: none`, where it needs no
other container), or on a network declared `internal` (the most portable controls), or under a
runtime permission set that allows only the test database and loopback (possible in Deno; Node's
permission model grants network access only as all or nothing), or with a test browser that
resolves no hostname but its fakes' (`--host-resolver-rules`), with a test proving the block holds.

### TS-2 (MUST) Test anything whose meaning depends on SQL semantics against the real database engine, at the production version.
A fake cannot show evaluation order inside an upsert, a constraint or type refusing a value, or
what the driver hands back for a column type. Prefer a test command that starts the database (in
Docker Compose, beside the suite), so the tests always run. Where that is not possible, the
database tests live in their own directory, run by a separate task that the check command (TC-5)
always runs; never as tests that quietly skip when a variable is unset (TS-10). Every place the
suite runs uses that engine: a fork is another engine, and so is the same engine at another major
version.

Keep a throwaway database's files in memory (`--tmpfs /var/lib/mysql` for MariaDB). Its image
declares that folder a volume, so otherwise every run makes one, and `docker rm -f` leaves it
behind; `docker rm -fv` removes it, but not after a run that was killed.

**Why:** a 64-bit id that rounded to a different record (BD-4) was found in review; only a test
against the real engine could pin the fix. One application ran MySQL on developers' machines and
MariaDB in CI, and wrote `CAST(... AS JSON)`, which MySQL accepts and MariaDB refuses as a syntax
error (MariaDB 11.8).

One project's test script left a volume of about 200 MB on each run. When the disk was full there
were 256 of them, 50 GB in all. With the files in memory, neither a finished run nor one killed
with `kill -9` left any (MariaDB 10.5.23).

**Enforced by:** Engineer — the test command starts the database, and a test compares the
version the server reports with the production version pinned in the repository (TS-7).

### TS-3 (SHOULD) The suite fails a test that leaks a timer, a socket or a pool connection. (PROPOSED)
An `afterEach` asserts that every database pool is drained, no timer or interval is pending and no
server is listening. Not an `after` hook: on Node 26.13.0, `node:test` counts no failed test when
an `after` hook throws inside a `describe`, though it exits 1, and when a file's top-level `after`
throws under `--test-isolation=none` it counts none and exits 0, printing the error only under
"failing tests". A throw from `afterEach` or `before` failed every test in both modes. In Node,
compare `process.getActiveResourcesInfo()` before and after each test, and prove the check can fail
with fixtures that leak on purpose. Judge timeouts at once — a cleared timer is gone immediately,
so a settling window only lets a short leak through — and give sockets and servers a short window,
both to finish closing and to appear: a server is listed only once its `listen` completes. Judge
Immediates after one turn of the event loop: Node's `fetch` schedules one as each response
completes, so over a kept-alive connection a test whose last act is a request ended with
`Immediate (+1)` pending (Node 24.22.0 and 26.13.0), which gave 190 false failures in one suite of
604 tests. One turn still fails an Immediate that schedules itself again. What it cannot see: Node
reports only handles that keep the event loop alive, so an `unref()`'d timer or socket is
invisible, and counts are per kind, so in that suite a pool's socket opened during a test was
usually cancelled out by one of `fetch`'s kept-alive sockets closing. What it sees that is not a
leak: Node's `fetch` keeps connections open for reuse, and a test server in the same process holds
its side of each, so a server under test closes its connections (`Connection: close`) rather than
have the pool read as the test's leak.

Open every connection a pool may hold in `before`, so their timers are in every test's baseline. A
pool that connects lazily starts them in whichever test first uses it: postgres.js 3.4.9 starts a
30-to-60-minute `setTimeout` per connection (`max_lifetime`), read as that test's `Timeout` leak,
and the check then fails a file that forgets. One first query is not enough: the driver takes an
idle connection, then one not yet opened, and a busy one only after both, so two queries in flight
at once open a second connection mid-test. Reserve `max` connections together and release them all.
A test that reserves connections gets a pool of its own, ended in `finally`. A pool ended inside a
test can leave a timer for a turn: postgres.js 4.1.1, ended with `{ timeout: 0 }` while a
connection was still connecting, left its 30-second connect timer active when `end()` resolved,
cleared on the next turn (20 of 20 runs), so such a test waits, bounded, for its timers to return
to the count it started with. A meta-test that starts `node --test` on a fixture removes
`NODE_TEST_CONTEXT` from the child's environment: inherited, it made the child run nothing and exit
0 with a failing fixture (Node 24.22.0 and 26.13.0). Remove `FORCE_COLOR` too, which the runner
sets under a terminal, and set `NO_COLOR=1`, or its escapes break the patterns matched against the
output.

A test cut off by its timeout runs none of its `finally` blocks, so what it opened is released by
a hook. That hook is registered before the leak check's: `node:test` runs `afterEach` hooks in
order and skips the rest once one fails, so a cleanup registered after the check never runs when
the check finds a leak, and the handle it was to close keeps the run alive. One mutation batch sat
for four hours that way. On Node 26.13.0, a test file importing the check and then its own cleanup
hung until stopped, whether its test was cut off by the timeout or simply returned with a server
open; with the cleanup imported first, it failed in 2 seconds.

**Why:** a leaked handle is usually a missing `await` or a missing `finally`, and in production it
is a slow resource leak or a hang on shutdown. Neither `node:test` nor Vitest fails an individual
test for a leaked handle out of the box (check your version: runners add diagnostics over time).

**Enforced by:** Engineer — the teardown assertion.

**Prior art:** Deno's test sanitizers (resource, op and exit sanitizers).

**Example:** [`test/support/leaks.ts`](../examples/test/support/leaks.ts),
[`test/meta.test.ts`](../examples/test/meta.test.ts).

## What a test must prove

### TS-4 (MUST) A change in behaviour comes with a test that fails without it.

**Why:** a change with no test that fails without it can be undone by the next change and nothing
goes red; a test that passes either way proves nothing about the change.

**Enforced by:** Administer — a finding in review (SH-3) when missing. TS-5 checks it was true.
Missing Engineer control: the gate runs the new and changed tests against the base commit's source
and refuses unless at least one fails there.

### TS-5 (SHOULD) Mutation-test every regression test written for a review finding, and every test of a guard or checker.
Put the bug back, watch the test fail, take it out again. A tool does it, not a hand edit, and the
tool:
- runs the test on the unmutated code first, and counts a mutant as caught only when that run
  passed (a test that is already red, or a filter that selects nothing, judges no mutant);
- type-checks the mutant with the tests that will judge it, and reports a mutant that does not
  compile as its own outcome — it fails every test and would otherwise score as caught. Under
  `noUnusedLocals` and `noUnusedParameters` (CP-1), deleting the only use of a constant or a
  parameter fails to compile (TS6133), so write such a mutant to keep every symbol in use
  (`x || false`, `n * 0`). Disable a guard with a falsifier no checker can fold,
  `cond && Math.random() < 0`, not `cond && false`: in one service 7 of 20 guard mutants written
  the second way were refused before any test ran, and all 7 compiled and were caught once written
  the first. The checker narrows nothing in code it proves unreachable, so a guarded block (or the
  code after `if (cond || true) return`) that reads a value narrowed outside it fails with TS2339
  on TypeScript 6.0.3 and Deno 2.9.6, as each of those 7 did; under `allowUnreachableCode: false`
  (CP-1) any such block fails, with TS7027. A guard whose branch narrows a type fails to compile
  with either form (TS18047 or TS2339): there the compiler is the guard;
- counts a mutant as caught only when a test fails, read from the test runner's own counts of tests
  that failed and tests it cancelled (`node:test` reports a test cut off by `--test-timeout` as
  cancelled, with a fail count of 0, and a mutant that makes code hang is a real kill), never from
  the exit status of a command that also formats or lints: two mutants once scored as caught while
  every test passed, one because it lengthened a line past the formatter's width and one because it
  tripped a lint rule;
- counts a check that fails for a reason other than the code (the container did not start, a
  dependency could not be fetched, a signal killed it) as inconclusive, and so judges a planted bug
  by a reason its log must show, not only by the step that failed: judged by step, a network
  failure at a dependency-audit step would have proved both the licence and the advisory controls.
  The reason names the failing test, or text only its failure prints, and is matched only against
  lines that report a failure. Lines that name a test without its having failed are not read: a
  test that passed (`✔`, `✓`, TAP's `ok 3`), TAP's `# Subtest:` header before every test, and a
  retrying runner's flaky list (a test that failed, then passed). Nor are lines every failure
  prints: the runner's counts and headings (`ℹ fail 2`, `# fail 2`, `✖ failing tests:`) and its
  boilerplate per failure (`failureType`, `ERR_TEST_FAILURE`, `1 subtest failed`, `AssertionError
  [ERR_ASSERTION]` on Node 24.22). A failing subtest also fails its parent (`not ok 2 - group`),
  so a reason naming a group is met by any test in it. A reason that matches such lines proves
  nothing and is refused, found by trying it on a sample of them and on lines of one character
  (each letter, digit and some marks: `.`, `.*`, `^`, `x?`, `e` and `[^x]` all match one);
- keeps a whole copy of each mutated file, keyed on its full path, and restores from the copy,
  never from version control, which discards uncommitted work; the restored file gets a new
  modification time (TS-8);
- proves that it planted something: it compares the planted copy with that copy as it was just
  before, never with the live tree, and a plant that changed nothing is an outcome of its own,
  neither caught nor missed;
- runs one mutant at a time, and nothing else reads the tree while a mutant is applied.

The outcome of a mutant that runs out of time is read from its log. If a test had failed before the
time was up, it was caught. The runner is told to end the other tests at the first failure, so that
a slow one cannot use up the time. If no test had failed, the mutant may hang, or the tests may
only have been slow: it is run again alone before it is counted. When it runs out of time again and
the log shows the same tests unfinished, it hangs or nearly does, and counts as caught. The time
allowed is several times what the tests take under the load the run itself makes, not what they
take by themselves.

A test runner's own limit on time also fails a test that is merely slow. A tool that judges mutants
by the command's exit status reads that failure as a catch, where no list of timeouts shows it.
Such false catches gather where the tests are weakest: a mutant that a test catches ends its run
early, while one that no test catches runs them all, and so is the likeliest to pass the limit.
Where the tool has a limit of its own, the runner's is switched off for the run. Where the runner's
is the only one, as with `--test-timeout`, a mutant whose log shows no failure but that limit's is
a timeout, and is judged as one. A test the runner stopped because another had failed is not a
failure either.

A test that times optimised code is left out of a mutation run that builds without optimizing. On a
busy machine it can fail there with nothing planted, and that failure too would count as a catch.

Judge a mutant by every test that exercises the guarded code, not only the file named after it. A
mutant behind an earlier guard that already rules its case out is equivalent and survives: record
it as equivalent, naming the guard, rather than count it caught. The guard rules the case out from
every state the code's inputs can hold, not only from those the code itself produces: rows already
written past their checks by a restore or a bulk load, or a session running beside it. A case
planted to kill a mutant is first shown to reach the guard it aims at, past every guard before it,
and the test keeps asserting evidence that it did: work spent beyond the earlier stage's cost, a
counter, an error only that code gives. A test that a decoder stops at its work allowance passed
with the allowance removed, because reading the hostile file used up the page's budget before the
decoder ran; raising the budget and requiring the reported work to exceed what reading costs made
the same plant fail. A fix to a check is planted against as hard as the check was. An equivalence
holds only for the code it was judged against: a lock removed as redundant once its mutant
survived had to come back
when a later change added another lock, which made it necessary. An equivalence names the files its
guard lives in as well as the mutated one, since the guard is usually elsewhere (in the caller, or
in another function's lock), and a change to any of them runs the mutant again. A guard that rests
on a dependency's behaviour (a driver that hands work to an idle connection before a busy one)
names the lockfile or vendored file among them, so an upgrade runs it again. A survivor is answered
only by a test that kills it or by a record of its equivalence; rewriting or removing the code it
mutated answers nothing. A survivor is either a missing test or code no input reaches, and which
one is found out before cases are added. A branch no input can reach is deleted, and the record
says so, unless it is a second guard kept on purpose against a change elsewhere, which is recorded
as equivalent. A branch that inputs reach only rarely, or only through input that is hard to write,
is exported and tested directly. A tool that can no longer apply a survivor keeps it due until
someone records what became of that code, and that record lapses at the mutant's next verdict, so a
survivor that returns and survives again is due again. A verdict holds only where the mutant ran: a
test copied into another project, or adapted to it, is judged again by planting its source's
mutants there. Two copied tests of a ship tool passed in a project whose suite was a path to a
script, and caught neither defect they were written for. One varied the suite command's words,
which turned the path into a command that could not run, so the step failed whether or not the
guard held; the other shadowed the command with a shell function, which cannot shadow a path. A
mutant must be able to fail the test at all: a locale fix tested in a harness that already clears
the locale, or a "connection refused" path aimed at a port the runtime refuses before connecting,
proves nothing; nor does a test runner started from inside a test to prove a check fails, if it
inherits the parent's `NODE_TEST_CONTEXT` and reports upward instead of failing. Nor does a long
task planted through the browser's debugging protocol: on Chromium 156 (Playwright 1.64.1), a 200
ms busy loop run by `page.evaluate` or `addInitScript` produced no `longtask` entry, while the same
loop in a page script, or on a timer `page.evaluate` scheduled, produced one. Plant it in the
page's own code. Performance entries are delivered after the frame that caused them, so a gate
waits a frame and a task (`requestAnimationFrame`, then `setTimeout`) and reads
`observer.takeRecords()` before it judges. Nor does an assertion on what a page draws during a
native drag, unless the page answers `dragenter` as it answers `dragover`. On Playwright 1.64.1,
each step of a `mouse.move` that crossed into another element, a child element included, delivered
`dragenter` alone; `dragover` came only from a later step over the same element, and none came in
a 1.5 s rest, where a browser repeats it (HTML's drag-and-drop processing model). A page whose
drop feedback hung on `dragover` showed none after a move ending on a card with children; a bare
card had hidden that, since every step stayed on one element. The page calls one handler, with
`preventDefault`, from both events, and the test's last step crosses into the target from just
outside, so the event that sets the feedback is a `dragenter` by construction.

A comment that says a line is needed for a behaviour is a claim, and is mutated like a guard:
remove the line and run the test of that behaviour. A survivor means the line goes, or the comment
does, and the test is strengthened if the behaviour is real.

What a test's own name or comment says it covers is a claim too. A bug planted in that very thing
shows whether the test ever reaches it. The same goes for a fixture named after a feature. One
project's plant went uncaught because the fixture did not use the feature in its name; another file
took its place.

A condition a script waits on is a check too. Run it once with the thing it waits for absent, and
see it go on waiting. The probe must also leave the thing as it found it: an X server resets when
its last client disconnects, and refuses connections meanwhile, so a loop that probes a test
display with `xdpyinfo` can make the next program fail. Start such a display with `Xvfb -noreset`.

A wait for a job looks for its end, not for the outcomes its author thought of: a line the job's
wrapper always writes last, whatever happened, or the exit of its process. The status is read after
that.

A fix that routes callers through a safe helper is mutated at each call site: one mutant per
caller restores the old call, or skips the helper. A helper whose own tests kill every mutant says
nothing about whether its callers use it. A caller whose old call no longer compiles in place is
not thereby tested; write the mutant so that it compiles.

A tool that saves time by running only the tests of the package a mutant is in also runs those of
every package that depends on it. Code moved into a shared package often leaves its tests behind in
the package that uses it, so each tool that picks tests by package is checked when code moves. A
mutant that only a dependent's tests catch still shows a gap where the package is published for
others: its public functions are tested in the package itself.

A test that two ways to one result agree (several threads and one, a fast path and a slow one) also
passes when the second way is never taken. Another test shows that it is taken, by a count the code
keeps in test builds, and a planted bug that always takes the first way makes that test fail. Where
the second way is used only above some size, tests and fuzz targets, whose inputs are small, run
with that size lowered.

A mutant that changes only speed or the work done, such as a shortcut never taken, survives every
test of the output. Where the speed is promised, or the work is limited to protect the machine, a
test counts the work and so catches it. Elsewhere it is recorded as changing speed only, apart from
the survivors that show a missing test. Two questions come before that record. Does the mutant
lower a count of work that a limit is held against? Then an input can cost more than the limit
allows (BD-10). Could it change the output on a path that no test takes? A yes to either is a
missing test.

A cache, or code that reads ahead, has such a test: it asks for items in the order real callers do,
and requires that none is made more often than expected.

Where a function takes few enough inputs, a mutant is shown to be equivalent by trying them all
with and without the change, not by reasoning about it. One project removed a rounding step on that
proof: no input came near the value where it would have mattered.

A bug planted to prove one step of a gate counts only when the gate stops at that step, for that
step's reason. A gate that fails somewhere earlier has said nothing about the step. The steps
before it change, so the whole set is run again on a schedule and whenever the gate changes, not
only when a plant is written.

A tolerance (a window, a margin, a slack, an epsilon) is a guard, and its mutant is the tolerance
widened, not only removed. Cases that all sit well inside it, or need none, kill the removal and
let a tolerance a hundred times wider survive, so a test keeps a case just outside it.

A file that passes is evidence only about the decisions its data depends on. Before a set of sample
files is trusted, plant a fault in each decision the code makes and see at least one file fail. A
fault that no file notices needs a file whose data makes the wrong value matter.

A bug planted to push a measurement past a limit is caught by a margin, not only by a verdict.
Record beside the limit what was measured with the bug and without it, and for the input meant to
show the bug, not only the worst of them all. If that input's own figure hardly moves, it does not
reach the planted code, and the plant was caught by chance: mend the input, not the limit.

A concurrency test names why nothing but its guard makes the second session wait, and its mutant is
the guard removed. Two administrators demoting each other was meant to test a lock on the tenant's
row; with that lock removed the test still passed, because the audit row's foreign key to the
actor took `KEY SHARE` on a membership row the other session held `FOR UPDATE`. Only each
administrator demoting themselves, on rows no other lock joins, needed the guard. Mutation found
this; review had not.

Such a test knows the second session is waiting by asking the server, never by sleeping. A row-lock
wait appears in `pg_locks` as a `transactionid` lock whose `database` is null, so filtering by
database counts none while one is in progress, and an unfiltered count includes other test files'
databases in a shared cluster. Join to `pg_stat_activity` on `pid` and filter on its `datname`
(Postgres 18.6).

**Why:** a test written from a report restates the report's happy path. In one ship, three of six
regression tests passed with their bug reinstated. Restoring from git once discarded eight
uncommitted fixes; a basename-keyed copy restored one file over another. Two lines in one ship were
"required" by their comments, a fetch that sent no `Accept` header so the browser would reuse a
preload, and a dialog closed rather than removed so focus would return; with each removed, the
tests of that behaviour still passed, and both lines went. In one service, three helpers (an exit
that waits for its output, an authorization check, a settings parser) each killed every mutant of
their own, and in each a caller turned back to the old call survived the whole suite; only a
reviewer mutating the caller found it, three times in three modules. An adapter paired a failure
with another within a 50 ms window; widened to 1.2 seconds, the window survived 55 tests, every one
of which paired failures in the same instant or had none to pair. A data tool's integrity check
after a bulk delete had two filter mutants recorded as equivalent, since no run of the tool could
break a key outside the filter; a reviewer killed both with rows a restore had left unchecked, and
the next two reviews each found a state the fix had not considered. Three projects ran their whole
sets of planted bugs again under a runner that checks the step: in each, some had come to fail at
an earlier step than their own, six of 112 in one, and in another nothing had proved the shell
linter since its scripts were wrapped.

A cost test allowed 6 times the ordinary cost for a unit of work. A bug planted in it was caught
when it was written, and passed a day later on the same code. Measured again, it came to about 5.5
times in one run and 2 in another, where the clean tree gave 1.6. The input meant to show it was
malformed and never reached the work. A well-formed one gave 23 times, with the clean tree
unchanged.

One plant tool compared its copy with the live tree to see whether a plant had applied. The tree
was being edited meanwhile, and the formatter had joined two lines the plant's pattern needed. The
difference it saw was the edit, so it tested a copy with no bug in it and reported that the tests
had missed one.

Another project moved code into a shared package, and its quick plant tool then called seven
planted bugs missed. It ran the tests of the changed package only, and the tests that catch those
bugs were in a package that uses it.

A video decoder read pictures ahead, threw them away and read them again. Its cache assumed that
pictures are asked for in the order they are stored, and some films show them in another. The
output was right, so no test failed, and only its running time showed the fault.

One project ran its mutants beside other work, and 34 ended in a timeout. Run again, 29 were
caught, 3 were missed, and 2 timed out once more: one hung, and in the other a test had already
failed. In its next run 67 of 87 timeouts had a failed test in their log. The runner had waited for
a slow test to finish. The limit was three times the 10 seconds that the tests take by themselves,
and beside the run's own copies they took up to 28 with nothing wrong. For another of its decoders
16 of 18 timeouts were timeouts again, with the same eight tests unfinished in every log, and the
other 2 were missed.

That project's test runner had a limit of 120 seconds a test. On a loaded machine 95 of 3,367
mutants reported as caught had no failing test in their log, only one that had passed that limit,
so about 3 in 100. It ran 195 mutants again, those and others of the same names, with that limit
off: 102 were caught and 82 missed. By its reading about 20 of the 82 were real gaps in the tests,
and most of the rest cannot change the output. None hid a fault in the decoder. The false catches
were noticed because a mutant had been "caught" on a line that counters showed could not matter.

An agent waited 19 minutes for a gate that had failed within seconds, because the pattern it waited
for did not include that kind of failure. The gate's wrapper now always writes one last line.

One project's decoder used threads for pictures of 32,768 pixels or more, and its fuzz target
refused any over 8,192, so the fuzzer never reached the threaded code.

In five files of that project's decoders 44 of 263 mutants survived. It first read 3 as gaps in the
tests and 41 as changing only speed. At least 4 of the 41 made hostile input count as less work
than it is: one replaced a function that counts pixels with 1. They had been judged by the names of
the functions they changed. One more made opaque pixels clear: the only test of that kind of
picture had a single layer, which takes a shortcut past the code. With the tests added since, 30
survive, and by reading, none of them lowers a count.

A decoder's test was meant for what one part of a picture hands on to the next frame. It decoded a
single frame, so nothing used what was handed on, and it passed.

A decoder computed the width of a selector from the wrong count, and 18 of 26 sample files still
passed. Each of those had one or two code tables, so a wrong selector landed on the same table as a
right one; the files with 3 or more failed. Once all 80 of its results passed, three faults were
planted before the figure was believed, and 24 results failed, some for each fault.

One project's wait for a window manager searched `xprop`'s answer for "window". With none running
the answer is "no such atom on any window", so the wait could not fail, and it hid that the window
manager had died at startup: in 6 of 133 starts under load, and in 0 of 404 with `-noreset`. In a
trial for this rule (Xvfb 21.1.16, 24 busy loops on 12 processors), 23 of 800 connections were
refused without the flag and 0 of 800 with it.

**Enforced by:** Engineer for the mechanics (the tool); Administer that it is run, in the ship
cycle. Missing Engineer control: the ship tool refuses to commit a new regression or checker test
without a mutation record for it; and `mutants` lists each call site of a newly exported helper as
owed until a mutant there is recorded.

**Prior art:** mutation testing (PIT, Stryker), applied selectively, to the tests that matter most,
rather than across the whole codebase. Boundary-value analysis, for a case just outside a
tolerance.

**Example:** [`tools/ship/mutate`](../examples/tools/ship/mutate),
[`tools/ship/mutants`](../examples/tools/ship/mutants); for the steps of a gate,
[`prove-checks`](../tools/rust/prove-checks/README.md).

### TS-6 (SHOULD) A check that selects its own subject asserts which subject it selected.
Name the tables, routes or files it found and compare them with the set it claims to cover, in both
directions. Make an ambiguous match fail (assert exactly one match, never `.find`). A floor on the
count goes after the assertions it protects, and a count above it fails too, until the floor is
raised. A gate that finds no tests to run fails. Names come from the tool that owns them, or from a
pattern that takes anything up to the separator, never from one that lists the letters a name may
have; the bug planted to prove the check has a digit in its name. A
third-party checker is such a check: its exit status says nothing about what it read, so the gate
parses its report and compares the files it says it checked with the build's own list. A check
whose evidence is an absence ("not found", "no differences") tells absent from refused. It names
the answers that mean absent (a 404, an empty list in a 200) and fails on every other answer,
rather than listing the refusals; and it first reads a subject known to be present, with the same
credential, as a positive control. Even a true "empty" holds only for a key known to exist (a
collection under a record that does not exist can answer empty too), only under the route's own
filter, and only as of the source's freshness (a replica lags); a consumer that acts on "none"
checks all three.

A comparison that leaves parts out (masked pixels, ignored fields, skipped rows) reports how much
it compared, and fails below a set share of the whole. The bug planted to prove it makes the mask
cover almost everything. Beside it, a coarser measure leaves nothing out (for pictures, the mean
colour of each 8-pixel box), and a second planted bug lies wholly inside the masked part.

A case that compared nothing, or skipped part of its work, has an outcome word of its own and never
prints "ok". The total that calls a run good requires the expected number of cases, none skipped
and none failed; it is not a count of the lines that say "ok".

A test of one feature first asserts that its input has that feature (the frame holds noise, the
page has a table), since two results agree easily about something neither contains.

**Why:** zero findings over zero subjects is the same green as zero findings over all of them. A
floor passed twice while three of four statements went unchecked. A floor nobody raises stops
protecting: one project's test count was held to a floor of 3 with 9 tests present, so six could
have vanished unseen. A fuzzing script that read its targets' names as letters and hyphens never
ran the one whose name ended in a digit, and a check that every parser was listed had the same
pattern. A static analyzer given a
directory where it expected a project file checked nothing and exited 0; another exited 0 with
findings whenever it was asked for machine-readable output; a template checker given `--strict`
before its file pattern took the pattern as the flag's value and checked its default directory
instead, which held none of the project's files, and exited 0 (lit-analyzer 2.0.3), while the
findings its strict mode adds were warnings that exited 0 unless `--maxWarnings 0` was passed; a
package index update that failed to download exited 0, and the install went ahead from stale
indexes. In CI, the same green came from an approval label that made an end-to-end gate skip its
four shards in fifteen seconds and report success, and from an advisory job whose steps were all
allowed to fail, which reported success for two days while dead. Review of a probe that compared
stored keys with a remote service found it never read the HTTP status: an expired token would have
answered "not found" for every key, and a refused request for the list of options would have read
as "no differences", each with exit 0. A list of refusals (401, 403, 5xx) written to fix it still
missed three of the client's own answers: status 0 when the service was unreachable or timed out
after retries, a 429 after its retries ran out, and a proxy's page in place of the body. In the
same client, a route's "open" meant one status only, so its empty answer said nothing about records
in the others.

A comparison of two renderers masked the pixels near an edge. On small images at low resolution
that was nearly every pixel, so it reported 0.0 difference for pages that plainly differed, one of
them in over 70% of its pixels. It was noticed because the same file failed at a higher resolution.
Small text is all edges too: a page of it in the wrong colour passed such a check with a perfect
score, until the mean colours were compared as well.

A decoder's comparison printed "ok: 0 frames compared, 60 not" for a file whose frames were all of
a kind it did not support yet. Counting the "ok" lines gave 80 of 80, and 22 of those had compared
nothing.

A sound decoder's test of the noise it puts in passed on frames that held none.

**Enforced by:** Administer, in review; Engineer where the gate compares a tool's report with the
build's file list, or the tests in each binary with a committed count (for Rust, [`rust-checks
test-floor`](../tools/rust/rust-checks/README.md)). Missing Engineer control: a lint rule refusing
`.find(` where a check selects its subjects, and a test runner setting that fails a run selecting
no tests; whether the claimed set is the right one needs review.

### TS-7 (MUST) Something fails when two files that have to agree stop agreeing.
Production permissions against the paths the container mounts; the environment variables the code
reads against `.env.example` and the README (RP-1, RP-2); SQL against the schema catalog; a
deploy's grace period against the longest unit of work a client's retries allow (DE-3). Write the
check.

A table of numbers copied from a reference is such a pair. A script compares each number with the
reference's own source, and is proved with one wrong digit planted (TS-5). Passing tests do not
stand in for it.

A file path named in a comment is another: a check looks for each one in the tree, leaving out
those inside a URL.

Where a table's numbers follow a rule, compute them by it instead of copying them: with no copy, no
digit can be mistyped (Eliminate). Before the table is deleted, compare the rule with every row of
the reference.

Where no reference can be copied or compared, check what must hold of the table as a whole. In a
prefix code that leaves no bits unused, no code begins another, and the shares of all codes (a half
for 1 bit, a quarter for 2) add up to exactly 1. That finds a code that is missing, doubled or of
the wrong length, though not two values that changed places.

The value a test expects is such a copy when it is taken from a published document. Nobody types it
from memory, an agent least of all: it is fetched from the document, or made by a second program,
and the test names which. Then a failing test speaks of the code, and nobody corrects code that was
right. Missing Engineer control: a script that fetches the document and compares the values, as for
a table.

**Why:** tests run with every permission, so they never see one the production command lacks. An
image once had no read permission for its own key; every test and the release check passed, and
only review caught it.

A decoder's tables held 1,085 numbers copied from a reference. Every conformance test passed, and a
script that compared them with the reference's source found one that was wrong in its last bit.

Another decoder had a mistyped row in a table of 32. Every number in it was a power of the
fifteenth root of 2, so one line of arithmetic, checked against all 32 rows, took the table's
place.

A third decoder's tables were measured from the output of another program, since nothing is
published of the format. Two of the longest codes were each two codes taken for one, which is heard
about once in ten thousand numbers. The project now checks each table when it compiles.

An agent typed the expected keys of two published key-derivation examples from memory, and got both
wrong. The code was right.

**Enforced by:** Engineer — a contract test per pair.

### TS-8 (MUST) The suite that passes is the tree being shipped.
Rebuild a test image in the same command that runs it (`docker compose run --build`), never run an
image built earlier. A suite that drives a long-running service recreates it in the same command.
- **A cache is an image too.** Every cache of build or test output (a test runner's transform
  cache, a bundler's persistent cache, a CI cache restored across runs) keys on every input that
  changes that output: the transform's configuration files, the transformer's own version
  (including a peer dependency its loader does not declare), and the lockfile. A CI cache with a
  bare fallback key restores output built from other inputs.
- **So does every path filter** that decides whether a check runs. A filter that misses a
  configuration file skips the check on a change to that file, and the check reports success.
- **A test enumerates the build's configuration files** and fails when one is missing from a cache
  key or a path filter, and a planted change to the configuration must change the output (CP-3).
- **Two trees never share a build cache.** A copy of the tree (a planted bug, a mutant, a second
  checkout) builds into a cache inside itself, and the gate sets that location rather than
  inheriting one from the environment: a cache that names its outputs by a relative path and judges
  them fresh by modification time takes a copy's output for the tree's own.
- **A file put back gets a new time.** A build tool that compares modification times takes a file
  restored with its old time as unchanged, and runs what was built from the version it replaced.
  `cp -p`, `rsync -a` and plain `tar x` keep the old time; `cp`, `tar xm` and a git checkout write
  a new one.
- **A script that builds and then runs** cannot run what the build did not just confirm. Let one
  command do both (`cargo run`), which leaves no old program to reach. Where they must be two, keep
  the build's output in a file, test the build's own exit status, and stop there if it failed
  (SH-14).
  An edit made by a script is a link in the same chain: it fails when its old text is not there
  exactly once (AG-5), and nothing is built or run after it.

**Why:** a stale image passes with the same count, colour and duration as a real run. Three green
suites in one ship ran a tree that was already red. One change that moved a frontend's compiler
settings into the transformer's own configuration file found four instances of the same hole:
- the test runner's transform cache ignored that file, so tests ran on output compiled under the
  old settings;
- the bundler's persistent cache tracked neither that file nor the transformer, and CI restored
  it from a key on the lockfile alone, so the build would have shipped modules compiled under the
  old settings;
- the unit tests' path filter omitted the file, so a change to it alone would have skipped the
  required check;
- the component catalogue's deploy filter listed only JavaScript and `package.json`, so it had
  never redeployed for a TypeScript-only change.

Review found all four; no check could have.

A project whose plant runner copied the tree for each planted bug shared one Rust build directory,
set by its image, between the copies and the tree. Cargo names a workspace member's outputs by its
path within the workspace, the same in every copy, and the tree's own test run reused a test binary
built from a plant: on cargo 1.99.1, with `CARGO_TARGET_DIR` shared, the tree's `cargo test` failed
on the copy's planted assertion, and passed with a directory of its own. The other direction, a
tree passing on a stale passing binary, is the one that ships. A mutation tool that copied the tree
inherited the same setting.

Another project's plant tool unpacked a fresh copy with `tar` for each planted bug, over one build
directory. Its first run with nothing planted failed on a test that was green, because cargo ran
the build of the last bug. Tried again on cargo 1.99.1 with `tar` and with `cp -p`, a bug planted
in one crate also took the credit for the next, planted in another; with `tar xm`, `cp` and `git
read-tree -u`, each failure was the planted crate's own. This standard's own example restored with
`cp -p` until then.

A wrapper ran `cargo build 2>&1 | grep '^error' | head`, then the program. The build failed, and
the program from the build before it printed 80 results, most of them "ok". Tried again on cargo
1.99.1, the old program ran and the script exited 0. `set -euo pipefail` is no repair: it stops the
failed build, and the clean one too, since `grep` exits 1 when it finds no error.

A comparison run after a failed build reported "0 of 84 the same", and that was the old program's
score. Later an edit did not apply, and the script gave the last result again as if it were new.

**Enforced by:** Engineer — the test command includes the rebuild; the enumeration test and the
planted change for caches and filters.

**Prior art:** hermetic builds (Bazel), whose action keys cover every declared input by
construction.

### TS-9 (SHOULD) Test an outbound HTTP client against a loopback server, not only through a fake of its own interface.
Start a server on port 0, with the base URL and time budget as parameters. Where a port must be
chosen before it is bound (two processes told of each other in advance), take it from below the
range the system hands out for port 0, 32768 to 60999 by default on Linux, and assert that bound
in the code. A handler that never
answers hangs shutdown, so answer late rather than never. Run the suite with a per-test timeout: a
deadline regression makes a test hang rather than fail, and without one the run waits for the CI
job's own limit. A broken stream that must deliver part of a body and then fail is built in the
stream's `pull()`; erroring in `start()` delivers nothing.

**Why:** a fake of the transport leaves the transport untested. A renamed header, a dropped timeout
and a widened URL pattern all passed until the client had a loopback test. In another project's
tests, a port from a range at 48300 was found free, then lost to a socket bound to port 0 before
the test bound it, so the test failed now and then with `AddrInUse`.

**Enforced by:** Administer, in review. Missing Engineer control: a test that fails when an adapter
calling `fetch` has no test that starts a loopback server.

**Example:** [`test/http.test.ts`](../examples/test/http.test.ts).

### TS-10 (SHOULD) The suite reports no skipped tests.
A test that cannot run where the suite runs — it needs git, a browser, a tool the test image lacks
— lives in its own directory, which the main run excludes and the gate runs where it can. A skip
for any other reason is folded into a test that always runs.

**Why:** "1 skipped" in every run is a test that guards nothing. One project's commit-gate test had
never run in any ship.

**Enforced by:** Engineer — the gate runs the separate directory and fails on a skip.

### TS-11 (SHOULD) A fake carries only what the real service has sent.
Record the member paths of real responses — names only, never values — and fail any fake that uses
a path outside that set, naming the path. Merge each recording into the last. A parser of a
document a vendor returns (HTML, PDF, CSV, XML) has at least one fixture shaped from a real one,
values masked or invented but structure kept: a published sample is a guess. A fixture meant to
check types holds every list non-empty and every nullable member a value, asserted. That proves
types, not nullability, so a second pass nulls each member the owner may send as null, one at a
time, in what the real service reads: wherever it still answers, the client must read the same
answer. Nulling some member must also change the answer, or the fixture never reached what it was
written for.

A stand-in for a program or service refuses a question it does not know, and the test fails on that
refusal. It never falls back to the answer to another question.

**Why:** a fake that carries a field the service never sends passes every test while production
reads nothing. One consumer's fakes still carried fields an upstream service had stopped sending;
in production it would have flagged every record as missing data. A parser tested only on a
vendor's sample letter matched no real letter for six days. A review made two members non-null in
a typed client that the server sends as null, one of them null on most records, and the
client-against-server test still passed, since its fixture filled every member; production would
have refused every such record. The nulling pass failed on each of five nullability mutants, and
its guard caught a fixture deliberately routed to the wrong query.

A comparison of two programs replaced `git` with a script that made up its answers. The programs
began to ask a new kind of question, the script gave it the old kind of answer, and the test went
on passing on most seeds while comparing nothing new. One seed, for which the two error texts
differed, gave it away.

**Enforced by:** Engineer — the shape check refuses a non-conforming fake. Higher, where possible:
the service that owns the contract publishes the recorded shape with its client (RP-5).

**Prior art:** consumer-driven contract testing (Pact), approached from the recorded side.

### TS-12 (SHOULD) Compare raw values, and classify a difference by kind.
A shadow comparison, a round trip or a migration parity check compares raw values and names each
difference's kind — outer whitespace (with both lengths), line endings, case only, null against
empty, value — without printing either value (DP-3). Then decide which kinds are accepted.

A comparison made to choose, replace or upgrade a dependency calls it the way the product does,
through the product's own adapter. Calling the libraries directly compares the libraries, and says
nothing of what the adapter makes of their answers.

Recorded results are matched by the name of the input each came from, never by position. An input
that only one side has is named as added or missing, a kind of its own.

A script that compares two programs makes both outputs afresh on every run, since one left from an
earlier run answers for code that has changed. It stops when an input or an output could not be
made, and where it prints only the first differences it says how many it left out.

**Why:** normalising both sides hides exactly the differences it normalises. A comparison that
trimmed both sides reported agreement, and a fix built on it moved one system away from the other
while three checks said they agreed.

A comparison of two renderers, called directly on 14,489 real files, found none that the new one
refused. Through the product's adapter 11 of those sound files would have been refused and 11 more
marked damaged, because the adapter misread one of the library's flags (BD-1).

A project compared its decoder's results over a fuzz corpus with a recorded list, line by line.
Twice the corpus gained a file, and everything after it looked different.

**Enforced by:** Engineer — the comparison classifies.

### TS-13 (SHOULD) Read every `Result` in a test through a helper that asserts it.
`succeeds(p)` returns the value or fails the test; `fails(p)` returns the error, to compare
exactly. Build fixtures through typed builders (`withFields(order, fields: Partial<Order>)`), not
untyped spreads or `Object.assign`.

**Why:** a test that awaited a call to see it not throw passes silently on a failed `Result`.

**Enforced by:** Engineer, once LN-6 exists (a discarded `Result` in a test is then an error).

**Example:** [`test/support/assert.ts`](../examples/test/support/assert.ts).

### TS-14 (SHOULD) A layout test measures at the worst size the layout allows.
Set the element to the narrowest the layout permits before measuring wraps and truncation, and
assert what a reader would misread: a label broken across lines, a value cut to an ellipsis.

**Why:** a test browser's window is wider than an operator's monitor; a status tile cut `false` to
`fa…`, and the test written for it passed until it pinned the tile to its minimum width.

**Enforced by:** Administer, in review. No practical Engineer control: the narrowest size a layout
permits is a fact of its design, which no generic check knows.

### TS-15 (SHOULD) A test that proves one cause fails a check runs with only that cause present.
When a shared fixture gains a new way to fail, each older "this cause makes the check fail" test
removes every other cause from its copy of the fixture.

**Why:** otherwise the older test passes because of the new cause, and no longer tests its own.

**Enforced by:** Administer, in review. Missing Engineer control: a fixture builder that makes a
clean fixture plus exactly one named cause, so a cause's test cannot inherit the others.

### TS-16 (SHOULD) Every parser and brand parse function has property-based tests. (PROPOSED)
Generate inputs rather than only writing them: arbitrary JSON, wrong types, extreme and special
numbers (`NaN`, `-0`, `2**53`), long and unusual strings (lone surrogates, control characters,
hidden characters), deep nesting. Assert the properties that must hold for every input: the parser
never throws and always returns a `Result` (ER-1); everything a generator of valid values produces
is accepted; and where there is a serializer, parsing what it wrote gives back the same value. Keep
each failing case the tool finds as an ordinary fixture.

Give a fuzz target at least one accepted input of every kind it handles, made by a generator, and
assert that each is accepted. Put each bad value in each place on purpose, beside the same input
with a good value there, which must be accepted: otherwise it may be refused for another reason.
Where a parser's output is handed on, the target also checks that the next step takes it.

A timed fuzz run first replays its saved inputs, and that alone can use up the time. The script
that starts it requires inputs beyond those replayed, and fails when there were none (TS-6): the
fuzzer's own exit status and closing line do not tell the two apart.

Read the target's runs per second too, since a slow target tries few inputs in the time it has.
What slows it is found and moved out of the target, or its inputs are made smaller. And have the
target assert what sane output is (sizes, ranges, order), since a parser can return nonsense
without crashing.

A generator has blind spots of its own. Draw each value from its whole range (every row of a table,
every code a field can hold), and write down beside the generator what it leaves out and why. Prove
its reach by planting faults in the parser (TS-5): a plant that survives in one row of a table is a
gap in the generator, however many inputs it makes.

Give the generator a switch for each feature it draws, such as a bit mask read from the
environment. When random inputs fail, run the same seeds with one feature off at a time and count
the failures: the feature whose absence ends them is where to look.

Where two functions answer about the same input (one reads the size, the other the whole picture),
the target runs both: whenever the second succeeds, so does the first, and what both report is
equal.

Where a parser takes its input in pieces (a stream, a socket, a file read in parts), a property
test cuts the same bytes in different places, one byte at a time among them, and requires the same
result as from the whole, refusals included. A decision that needs the first N bytes asks for more
until it has them or the input ends, and is made from exactly those N, never from however many the
first read gave. Where the parser says how many bytes it wants, the test also gives it more than
that, up to all there are: asking for larger pieces is not the same test.

A function that reads one part of a file is given that part's bytes and no others (Eliminate). It
then cannot read past the part's end, and its answer cannot depend on how much of the file is at
hand.

When an assertion fails in the very case that one beside it excepts, the cause is found before the
exception is copied: the two may share a case and not a reason.

Where a format can write one value in many ways, keep a suite that writes the same value through
each of its features: any file that decodes differently is wrong, with no reference decoder needed.
Check the licence of a published suite before committing it, since one may allow conformance
testing and nothing else (TC-11). Where a reference program is the judge and disagrees, compare
both with the original input before believing it.

Agreement with one reference program is evidence, not proof, since the reference has faults of its
own. Compare with a second source that does not share them, such as the checksums a published suite
carries, or for a transform its mathematical definition, computed in floating point. Where the
reference is the one at fault, the test holds the parser to the original input: a test that demands
the reference's answer writes its fault into the parser.

Before the parser is changed to match a reference, find the exact place where the two part, and try
a later release of the reference, which may have mended it.

What a reference program prints beside its output, such as a warning, is no verdict on the file
until real files have been held against it. Files made at random and real files each show what the
other hides, so one script runs both, and says so where the real ones are not at hand.

Where two references disagree, no vote settles it: the specification's text does, and the README
says which program departs from it, and on what kind of input.

Where output may differ from the reference's by rounding, compare the output itself, and hold the
largest difference in each small unit (a packet, a block) to a tight bound. An average over the
file hides one bad unit among many good ones, and a checksum of the parser's state shows only that
the input was read correctly, not what was made of it.

Whether a difference is rounding or a bug is measured, not guessed. Build the reference twice, with
different floating-point instructions, and compare it with itself on the same input: a difference
no larger than its own may be rounding, and a larger one is a bug until explained.

A file can also contradict itself, saying one thing in its container and another in the data
inside, and a reference program then shows only which one it chose. Look for a third opinion in the
file, such as the preview picture a camera stores beside the photo.

Of two such numbers, one may be only a rounded copy of the other, and rounding adds up: a time
worked out from a rounded rate drifts further the longer the file runs. Work from the exact
numbers, such as counts of samples, and take the rounded one only where the two differ by more than
rounding can explain. That bound is a named constant, with the largest difference measured in real
files beside it.

A comment that says a published file settles a disputed reading is a claim, and is tested: plant
the other reading (TS-5) and see that file fail. A reading no file settles rests on the
specification's text alone, and the README lists it as such.

The specification can be wrong too: a printed formula can hold a misprint. Leaving its text needs
evidence from real files, measured, and not only that a reference program leaves it as well. The
README names the clause, what is done instead, and the files and figures that show it.

A published suite seldom says what it leaves out. Measure which branches of the parser no file in
it reaches, make a file for each, and list in the README those that still have none. Where an
encoder makes the files, choose its options by that measure.

Such a suite seldom has pieces missing. Where the format is sent over a network, or its parser
promises to go on after a loss, leave out single pieces and runs of them, and give the reference
the same gaps.

Where a suite's licence keeps it out of the repository, tests can make files as they run, with an
encoder that writes a checksum of each picture or block into the file. The expected values then
come from the encoder, not from the parser under test, and none is stored.

Where no program at hand writes some feature of a compressed format, the decoder can make the files
itself. In test builds, each value it asks its entropy decoder for is chosen at random from a fixed
seed and written down by a matching encoder, so whatever the decoder can read becomes a file. A
reference program then says whether it reads the file the same way. Where the decoder misreads the
format, so do its files, and only the reference can show it.

Files made by an encoder hold only what the format allows, so they say nothing about where a parser
stops accepting. Each limit on validity has a test with numbers made for it, one on each side of
the limit, and a planted bug that moves the limit (TS-5). A mutant that survives at a limit is a
question for the specification: that only invalid input reaches the line does not answer it. The
limit is a named constant that cites the sentence it comes from. Where the check is deep in
compressed data, a valid header followed by random bytes from a fixed seed reaches it: the test
requires that some of many such files are refused for that reason, and none is with the check
planted off.

Real files and encoders leave most rarely used header fields untouched too. A small helper in the
tests writes a header field by field from a short text, each field with its width and value, and
puts a known marker after it, one that is not zero. The test checks the values, and that the marker
is what the parser reads next, so a field read at the wrong width fails even where its value is not
used. A test that compares only the fields misses a flag read where the format has none, when the
bits that follow happen to be 0.

Where a format has options and kinds of input (a colour picture, a grey one, one with
transparency), cross them: every pair of an option and a kind appears in at least one file. An
option tried on one kind says nothing about the others.

Code that works in blocks (strips of rows, chunks of a stream, pages) is tested with inputs just
below, at and just above the size of a block, and with a planted bug that breaks the seam between
two (TS-5).

Output never depends on what its memory held before. Where a parser fills memory that is used again
or was never cleared (in Node, `Buffer.allocUnsafe`), a test build fills it first with one value,
then with another, and requires the same output from both runs, on one thread. The inputs include
damaged ones, since a place that nothing writes to is most often in the part that was lost. Such a
place shows whatever was there before, which may be another user's data.

Memory handed on from one input to the next has a test of its own: first decode an item that is
larger, or has more parts, then the one under test, and require the same output as from new memory.
The fuzz target starts from such used memory as well.

**Why:** a fixture written by hand covers the cases its author thought of, and an agent thinks of
the same ones each time. Recorded fixtures (TS-11) cover what real systems send; mutation testing
(TS-5) measures whether the tests catch bugs. Generated inputs cover what neither does: the input
nobody imagined.

One image decoder's subtraction stopped at 0 where it should have gone below, and only one file of
the format's conformance suite showed it. The same project found suites of the one-picture kind for
two image formats published under a permissive licence, while the standard body's own allowed
conformance testing only. In another, a reference program misread icons that it had written itself,
wherever a row needed padding.

A decoder read a count three times where the format has it once, in a feature few files use. All 40
files of the format's official suite passed. Of about 173 files tried, one failed, and the project
had made that one itself.

The same decoder's tests tried one encoder option on RGB pictures only. It failed on RGB with
transparency, which came to light by accident, in a test of something else.

Its project's own test pictures were 70 rows high, and a decoder that worked in strips of 256 rows
never met the edge of a strip in them. Only the larger files of an outside suite did.

A limit in a video decoder was planted as 4 where the format says 7. All 33 films compared with a
reference decoder still matched it bit for bit, since no encoder writes a value past the limit. In
another decoder, a check of hostile input could be replaced by `true` with every conformance test
still passing. Of 256 files with a valid header and random data, 18 were refused, and none with the
check off. There too a mutant survived at a limit on a count of zero bits, and was set aside
because only invalid streams reach it. Read against the specification later, the limit itself was
off by one: the decoder took 20 where the text allows 19.

In a video decoder 93 of 1,193 mutants were missed, most of them in header fields that files seldom
use. With headers written by such a helper, 147 of 152 mutants run again there were caught, and the
project judges the other 5 to be equivalent. In another of its decoders 143 of 837 mutants were
missed, although it matched the reference to the last bit with every encoder option tried. With
such headers, a second run of those missed in 7 of its 11 files left 22, which the project reads as
changing nothing in the output.

That project then had its decoder for still pictures make its own files, for features its encoder
does not write, and compared 12,000 of them with the reference. It reports about nine places where
the reference departs from the specification's text as the project reads it. Eight came up while it
made the two agree on those files, and one on an official stream. It put the faults into copies of
its own decoder, and the official streams' checksums noticed two, although a comment already said
that the streams backed its reading.

In a sound decoder, one way of coding numbers came out with the wrong sign. Three real files agreed
with the reference to 130 dB all the same, because none of them uses it. Files made at random over
every feature of the format showed it at once.

A sound format's standard prints a factor of 2 in one formula. By that factor, two real streams
were 3 dB louder in each frame stored that way and softer again after it, as the project that
measured them reports. With the root of 2, which a reference program uses too, they did not. The
README of its decoder names the clause and the measurement.

A video decoder agreed with a reference program on all 292 streams at hand. Its project then made
1,000 random films and asked two reference programs. Both agreed with the decoder on 804, and at
least one did on all but 2. Each program was wrong on some kind of valid film, as the project reads
the specification, so either alone would have reported faults that were not there. The films also
found three faults in the decoder that the 292 streams had not.

A project writing an MP3 decoder compared it with two others. Each of the three differed from the
rest somewhere, and on two points its own decoder and one reference agreed while the other
reference was nearer to the standard. A vote of two to one would have kept both errors.

Another project traced two differences to faults in the release of the reference it used. Later
releases had mended both, as it reports, and test sounds published with them settled it.

One project's tests with random files took every warning of the reference for damage, and passed.
Its decoder then called all of 17 real films damaged. Comparing the real films again showed it, and
that comparison now runs in the same script as the tests.

In a decoder for another sound format, every packet of the official test streams left the reader's
state as the format's checksum wants it, and the sound of some was still wrong: a buffer was copied
before it was averaged and not after. Comparing the sound packet by packet, with a tight bound,
showed it. The project reports that an average error would have hidden it.

The same project had been guessing which of its differences were rounding, until it compared two
builds of the reference with each other.

Its official streams had no packet missing. Bursts of loss, made by the tests and given to the
reference too, showed two more differences: one was a bug, and one a quirk of the reference.

A video decoder's official streams could not be passed on with its code. Its tests have an encoder
make films with checksums of their pictures inside, and compare the decoded pictures with those.

Photos from one camera state one range of brightness in the container and another in the picture's
own data. The reference library follows the container. In the two photos measured, the preview the
camera had stored was closer to the other reading: a mean difference of 4 levels against 18 in one,
and 11 against 15 in the other.

A film container states the rate of its sound as a whole number of bytes a second. In most real
files with certain kinds of sound that is rounded, and times worked out from it were off by up to 5
seconds in an hour. The project now counts samples, unless the two rates are more than a hundredth
apart. The furthest in 69 real files was off by one part in 650.

A protocol's fuzz target held a check that had not followed a new kind of request, and would have
stopped on any valid one. In months of runs the fuzzer never made one; generated seeds met it at
once. In the same project 1,062 random inputs held no message whose only fault was a file name of
`..`, so a decoder that accepted that passed. Its check of the next step found, within seconds,
that one file name too long to send would have cost a whole folder its answer.

A project's 60-second runs of one decoder spent all their time loading 1,809 saved inputs. Not one
new input was tried, and each run ended as a success. Its script now fails such a run, which a run
of 5 seconds proves.

A sound decoder's tests made random streams with every feature on, and these found faults that real
files had not. Yet the generator used only 4 of the 32 rows of one table, and a fault planted in
another row was missed.

A video library's quick look at a file and its decoder disagreed about which frame came first when
two time markers stood before a frame. A fuzz target that ran both found it within 75 seconds.

In the same library, an assertion comparing the two failed on a file with something missing, a case
the assertion next to it left out. The same exception would have silenced it. The cause was a
picture that changed its format midway, which the two functions took differently; now one function
that both call decides it (Eliminate), and the assertion stands as it was.

Another project's reader decided what kind of file it had from whatever the first read returned, so
the answer changed with the size of that read. A fuzz target that cut the same bytes in different
places found it.

A test written for such a fault compared two sizes of piece, and missed the fault when it was
planted again: both readings began with the same 64 bytes. Giving all the rest of the file at each
request caught it.

In a reader for a film container, a header that stated a size too small for its own fields was read
past that size. Whether it was accepted depended on how much of the file was at hand. The reader
now gets only the bytes of the stated size.

One project compared its video decoder on several threads with the same on one, over damaged films,
and found three places in the picture that nothing had written to. Threads show such a place only
by luck, when the memory happens to differ; two fills show it each time it is reached.

Two decoders of another project could decode into the memory of an earlier picture. A picture of
three planes, decoded after one of four, kept the old fourth plane. A fuzz target found it, and the
targets of both now start with the memory of a picture of four.

**Enforced by:** Engineer — the property tests, with a fixed seed in CI and a varying one in a
scheduled run that records its seed, so any failure reproduces. Missing Engineer control: a test
that fails when an exported parse function has no property test.

**Prior art:** QuickCheck (Koen Claessen and John Hughes, 2000); fast-check for TypeScript.

**Example:** [`test/builtins.test.ts`](../examples/test/builtins.test.ts),
[`test/ids.test.ts`](../examples/test/ids.test.ts).

### TS-17 (SHOULD) An end-to-end assertion on a value the UI derives from server state also reads that value from the server. (PROPOSED)
The test asserts the value through the API as well as on screen, and its expected value comes from
the server's rule, not from what the UI happened to show when the test was written.

A test that saves waits for the server's answer (Playwright's `waitForResponse`, with its status),
or for something only a success shows, and then reads the result back from the server before it
asserts. A busy state proves only that the request was sent: a button disabled while a save was in
flight let the test reload before the server answered, and the reload aborted the save. Asserting
the editor's own state instead passed with a save that did nothing.

**Why:** an end-to-end test demoted a project lead and expected that person's task count to stay at
one. The server had always unassigned a demoted member's tasks, so the true count was zero. The
test passed for months only because the table never refetched after the change and kept showing a
stale count. When an unrelated backend change made the table refetch, the test failed on every
change, against the main branch's own frontend and backend. The test had been certifying a stale
cache as correct behaviour. The server's own responses in the trace showed the real state at every
step; an assertion against them would have caught it the day the test was written.

**Enforced by:** Administer — review of end-to-end tests. Missing Engineer control: a test helper
that pairs each assertion on server-derived text with an API read of the same value, so an
assertion on screen text alone stands out.

### TS-18 (SHOULD) The suite fails a test whose code emits a warning.
The test setup records every warning the runtime, a framework or a library emits (`console.warn`,
`console.error`, Node's `process.on("warning")`), and fails the test in `afterEach`, not by
throwing from the warning call. Deliberate warnings are allowed by exact text, in one list. A
self-test pins each recorded text, so a library that rewords a message cannot silently turn the
check off (TS-6).

**Why:**
- **A framework's development-mode warning is a defect report.** It reports a missing list key, a
  state update outside the test's control, an input switching from uncontrolled to controlled, or a
  selector returning a new object for the same input. On a large frontend, that selector warning
  was the only sign of a fallback (`state.x?.[id] ?? []`) that re-rendered on every store change.
- **Fail afterwards, not from inside the call.** A throw from inside `console.warn` during a render
  is caught by the nearest error boundary, which renders its fallback, and the test passes (React
  19.3).
- **The same capture, earlier.** That codebase's end-to-end console capture found 279 plain-object
  throws (ER-3) and 48 floating promises (LN-4). Failing the unit suite on the same output moves
  such findings to the cheapest test.

**Enforced by:** Engineer — the test setup and its self-test.

**Prior art:** pytest's `filterwarnings = ["error"]`; compilers' warnings-as-errors.

### TS-19 (SHOULD) A wait that gives up keeps what it was waiting for. (PROPOSED)
A helper that races a read against a timeout (`Promise.race([reader.read(), timeout])`) leaves the
read pending when the timeout wins. The next wait's read queues behind it, and whatever the orphan
resolves with is lost. Keep the pending read with the stream's state and hand it to the next wait
(`seen.waiting ??= reader.read()`, cleared once it resolves). The alternative is to cancel the
read, which only works when nothing the stream sends afterwards matters. The same holds for any
pending operation that consumes what it receives: a queue pop, a socket read, a lock request.

Its mirror image is a wait for an event that has already happened. An event is not a state, so a
listener added after it fired waits forever: on Node 26.13.0, `child.once("exit")` attached to a
child that had already exited (`exitCode` was 0) was still waiting two seconds later. Check the
state first (`exitCode`, `signalCode`, a stream's `closed`), and listen only when it is not yet
settled.

**Why:** a test that waited for a live feed's first message, gave up, and then waited for the next
timed out on data that had already arrived. It looked like an intermittent server bug: about one
full run in two failed, at the previous commit as well. On Node 24.22, a stream sent one chunk
after a 50 ms wait gave up; a second raced read then timed out, while a helper that kept the
pending read got the chunk.

**Enforced by:** Engineer — the helper, with a test that sends after one wait has given up and
asserts that the next wait sees it, mutation-tested against the racing form (TS-5).

**Prior art:** Tokio's "cancellation safety" of the operations `select!` may drop; Go's `select`,
whose receive takes nothing when another case wins.

### TS-20 (SHOULD) Each page entry's first load has a size budget, measured from the build, that only falls. (PROPOSED)
A test reads the bundler's build manifest and, for each entry a user loads first, sums the
compressed size of the entry chunk and every chunk it imports statically, followed through, but
not the chunks it imports lazily. It fails when the sum passes the entry's budget, and fails too
when the budget sits well above the sum (2% is enough), so that the budget is lowered as the
code shrinks (AD-2). A budget is raised only in the commit that says why.

**Why:** a change that added no code to the first load raised it from under its budget to 94,289
bytes against 93,600. A lazily loaded page imported one module the shared chunk held and not
another, and the bundler cut the chunk every entry loads in two: one more request and about 700
bytes, none of it the page's own code. The diff showed nothing a reviewer could have seen, and the
test failed before review.

**Enforced by:** Engineer — the budget test and its file of budgets.

**Prior art:** performance budgets (Lighthouse budgets, size-limit, bundlesize); AD-2's ratchet.

### TS-21 (SHOULD) The end-to-end suite fails a test in which a page it has shown is replaced by its loading state. (PROPOSED)
A page that has shown its content keeps it while more loads or while it reads its data again. A
fixture installed before the page's own scripts watches the document (a `MutationObserver` on
`childList`) and fails the test when the page's heading, credited to the address where that
heading appeared, is hidden or removed while a visible loading status shows at the same address.
Moving to another address is not a swap, and a loading line that only adds content below what is
kept does not trip it. Plant a swap, and a move to another address, to show which is caught.

**Why:** a page replaced by its loading line and then restored is not a layout shift. Cumulative
Layout Shift counts only elements present in both frames that moved, and a browser suite with a
layout-shift gate passed every test on a tree with two such swaps. Once added, the check found
both: a lazily loaded form under an already-shown list hid the whole page while its code arrived,
and saving a filter replaced the filter's page while it was read again. An early version credited
the previous page's heading to the next address during a move, and reported two swaps that were
not there.

**Enforced by:** Engineer — the fixture, mutation-tested by removing the fix for each swap it found
(TS-5).

**Prior art:** React's guidance on not hiding already-revealed content behind a fallback; Web
Vitals' Cumulative Layout Shift, which this covers where CLS cannot.

### TS-22 (SHOULD) A link the system sends out of band is tested by following it from the message as delivered. (PROPOSED)
For a link sent by mail, SMS or a webhook's callback, the end-to-end test reads the message from a
test server that receives it (a local mail catcher with an API), takes the link out of the message
as delivered, opens it in the browser and completes the flow. The test notes which messages existed
before the send and takes only one that arrived after it. A test of the endpoint the page calls,
and a test of the message's text, do not cover the link between them.

**Why:** a service mailed invitation, password reset and address verification links. The API that
spends each code was tested, and so was the mail text holding the link, but the web client had none
of the pages: every link answered "No such page", the README said the pages existed, and the suite
stayed green. The maintainer found it by following a reset link by hand.

**Enforced by:** Engineer — the end-to-end test, with the worker that sends mail running against
the test mail server.

**Prior art:** the practice of a local mail catcher (MailHog, Mailpit) in end-to-end tests.

### TS-23 (SHOULD) A deep-equality assertion refuses a value it cannot see into. (PROPOSED)
Node's `deepStrictEqual` compares own properties, prototypes and a few built-ins it knows. A value
that keeps its state in internal slots or `#private` fields has no own properties, so any two of
the same class compare equal, alone or nested in objects, arrays and Maps. Tests compare through
one project assertion that fails closed: it walks both values, compares a type it knows how to read
(a Temporal value by its class and `toString()`), and fails on any other object with no own
properties whose prototype is not a plain object's or a built-in Node already compares. Its own
tests show two different values of each known type failing, and an unknown opaque value refused.

**Why:** a repository moved its tests from an assertion library that compared Temporal values to
`node:assert`, and every date assertion became vacuous with no test failing. On Node 26.13.0,
`deepStrictEqual` passed for two different `PlainDate`s, `Instant`s, `ZonedDateTime`s and
`Duration`s, nested or in a Map, as did `util.isDeepStrictEqual`, `deepEqual` and
`partialDeepStrictEqual`. So did two instances of a class whose only state was a `#private`
field, and two different `URLSearchParams`, `Headers` and `Intl.Locale` values; a `PlainDate`
against a `PlainTime` failed only because their prototypes differ. Comparing Temporal by
`toString()` alone fixes the dates and leaves every other opaque class passing.

**Enforced by:** Administer. Missing Engineer control: the fail-closed assertion above, with a lint
rule refusing `node:assert`'s deep comparisons in tests outside it (`no-restricted-imports` or
`no-restricted-properties`).

### TS-24 (SHOULD) A fix for an occasional failure is proved by forcing the failure, not by counting runs. (PROPOSED)
Find what has to happen for it to fail, and make that happen every time: stop the other process at
the moment that matters (`SIGSTOP`), hold the lock, delay the reply. Then show the old code
failing and the new code passing under the same force. Check that the forced failure has the
symptom that was first reported, at the same place; forcing a theory of the fault proves only that
the fix answers the theory.

Where it cannot be forced, count, and work out first how many runs would mean something: for a
failure that comes once in n runs, 3n clean runs in a row still happen 5% of the time with nothing
fixed. Run
the old code as many times again beside the new, under the same load, since the rate moves with
the machine. Say in the report that the fix was counted, not forced.

**Why:** one project counted 2 failures in 60 runs before a fix and 0 in 60 after. At that rate 60
clean runs come up one time in eight with nothing fixed, and the old code then ran 260 times
without failing. Stopping the window manager as the program started gave 11 failures in 12 before
the fix and 0 in 12 after, and had already shown an earlier attempt at the fix to be useless. The
same project's first fix for another failure passed a forced test and was still wrong, because the
test forced what its author believed was happening; the next full run failed as before.

An occasional failure can be the product's. In one project's interface tests, one came from
background threads that saved settings out of order, so an old state could overwrite a new one.
Another was the tests' own: folders named after a process number were left behind, and 3 runs in
400 failed once the numbers came round again.

**Enforced by:** Administer, in review: the report names the force and gives both results. No
practical Engineer control for whether the forced failure is the reported one; the forced case
itself stays in the suite as an Engineer control against its return (TS-4).

**Prior art:** fault injection, and deterministic schedulers for concurrent code (loom for Rust,
CHESS); the "rule of three" in statistics, for the 3n.

### TS-25 (SHOULD) Code that writes what a user cannot get back is tested with each of its system calls failing once. (PROPOSED)

Count the system calls an operation makes, then run it once for each, with that call failing, and
once more with the process killed there. After every run the same things hold: nothing is lost,
nothing is half there under its final name, and no failure goes unreported. `strace` does this to
any program, with no hooks in it: `-e inject=getdents64:error=EIO:when=2` fails the second listing
call, and `signal=KILL` in place of `error=EIO` kills the process there. The same trace shows what
no result does, such as `fsync` before `rename`.

**Why:** a disk or a network share fails in the middle, and a test of the normal path never sees
it. One project ran 1,400 such faults in 18 seconds. They showed that its file manager took a
folder listing that failed half way for a complete one, and reported a copy with files missing as
done. That program had passed sanitizers, fuzzing and a review.

**Enforced by:** Engineer — the script, in the gate, which fails when it injected no fault (TS-6).

**Prior art:** SQLite's I/O error and crash tests, which fail the Nth operation for each N;
`strace`'s own fault injection.

## Open questions

- **Test runner:** `node:test` or Vitest. Either needs TS-3's leak check added. The examples use
  `node:test`: it ships with the runtime and needs no dependency (TC-7). Its cost is configuration:
  LN-4's `allowForKnownSafeCalls`, and wrappers for tools that expect callback-style hooks.

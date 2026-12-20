# 12 Services

How a long-running service behaves: a background worker that drains a queue, or an HTTP service
that answers requests. And how it treats the other systems it calls.

## Starting and stopping

### SV-1 (MUST) Read and validate all configuration at boot, and refuse to start on anything missing or malformed, naming every problem at once.
One schema for the whole configuration (BD-1), parsed before anything else runs. A mode or flag is
one of its exact values. A value is checked for what its use will need, and a refusal names the
setting, never the value:
- a token sent in a header is visible ASCII with no space (`/^[\x21-\x7e]+$/`);
- a base URL that routes are appended to is compared whole: its `href` equals `origin + pathname`,
  so it holds no credentials, query or fragment.
- a value is parsed into the type its use takes (a branded address, a `URL`), so the use has
  nothing left to check. A check that throws at the use turns one configuration fact into a
  failure of every call: addresses configured as `Name <addr>` would have failed a plain-address
  check at every send, not once at boot.

**Why:** a misconfigured deployment should stop, not degrade. A silent default is found weeks
later. Naming every problem at once saves a deploy-fix-deploy loop per problem. A value that
fails late fails worse. On Node 26.13.0 and Deno 2.9.6, a token holding a newline, a NUL or an
inner carriage return made `new Request()` throw a `TypeError` that quoted the whole header,
token included; inside an adapter it read as an outage, and outside one the token went to
whatever printed the error (ER-5). A trailing carriage return was dropped silently. A base URL of
`https://host?` or `https://host#` has pathname `/` and an empty search and hash, yet its `href`
keeps the `?` or `#`, so every route appended to it landed in the query or the fragment;
`https://user:pw@host/` passed the same pathname check.

**Enforced by:** Engineer — the configuration parser, with tests; and lint refusing `process.env`,
and an `env` import from `node:process`, everywhere but the configuration module, so no other code
reads the environment for itself and finds a missing setting on its first call instead of at boot.

**Example:** [`eslint.config.js`](../examples/eslint.config.js) (`processEnv`, `envImports`).

**Prior art:** the Twelve-Factor App's configuration in the environment, made strict.

### SV-2 (SHOULD) A new setting's default never stops a deployment that was valid before it.
When a new setting must agree with an existing one, derive its default from the existing one rather
than fixing a number, and refuse only what an operator set explicitly.

**Why:** a fixed default that contradicts a value someone already chose refuses to start on
upgrade, with a message about a setting they never touched. A new retention setting defaulting to
90 days, which had to outlast a log retention someone had set to 180, would have stopped that
deployment.

**Enforced by:** Engineer — configuration tests asserting each derived default.

### SV-3 (SHOULD) In production, refuse to start on a credential the repository publishes.
The development compose file and `.env.example` hold working development credentials; the boot
check refuses each of them, any fake identity provider, and a credential shorter than its minimum,
when running as production.

**Why:** a default is how a committed development password reaches a server.

**Enforced by:** Engineer — a contract test enumerates the credentials the repository's files
publish, so a new one cannot be missed by the boot check.

### SV-4 (MUST) SIGTERM finishes the unit of work in progress and exits.
Check for stopping between units, never in the middle of one. The deployment's grace period is
longer than the longest unit (DE-3). The stop handler is armed before anything announces that the
process is ready: a signal sent the moment a ready line is read can arrive before a handler
registered after it, and then takes the default action. Its test signals in the same turn it reads
the line, so a reordering fails every run rather than some.

For an HTTP server the unit is the request. Node's `server.close()` closes only the connections
idle at that moment; one busy then returns to keep-alive once its answer is sent, and holds the
close open for the whole `keepAliveTimeout`. So the drain calls `closeIdleConnections()` again on
a short interval until the close callback fires. The handler is registered with `process.on` and
ignores a repeat, never with `once`: with no listener left, a second SIGTERM, which a healthcheck
can send during a drain, takes the default action and ends the drain halfway.

The close callback means no connection is left, not that every request was answered. A client
that hangs up mid-request closes its socket, and the callback fires while the handler still runs,
holding a pool the stop closes next. So each handler's promise is held in a set until it settles,
and the stop waits for the set after the callback, bounded by the grace. Nor does `close()` stop a
request already on an open connection: one pipelined behind a request in flight still reaches the
handler. A flag set before `close()` makes any request arriving after it get `503` with
`Connection: close`, without starting its handler. A replaced `clientError` handler destroys the
socket once its answer is written, as Node's own does: with `socket.end(answer)` alone, a client
that never closes its side holds the connection open, and the stop with it.

**Why:** a deploy or reboot should never leave a record half written. On Node 24.22.0 and 26.13.0,
`close()` called during a request on a keep-alive connection, with a 20-second `keepAliveTimeout`,
called back after 21.5 seconds; re-closing idle connections every 200 ms brought it to 0.7. Under
`once`, a second SIGTERM 0.3 seconds after the first ended a drain of 1.5 seconds at once, with
exit 143; under `on` with a guard, the drain finished and exited 0. A child that wrote its ready
line and then registered its handler in the same turn, signalled as soon as the line was read, died
by the default action in 27 of 30 runs on both versions, and 0 of 30 with the handler registered
first; awaiting a promise before signalling still lost 26 of 30, and only a 5 ms timer hid it.
With a handler detached by `void`, a client that hung up 100 ms in got the close callback at
156 ms while the handler settled at 656 ms. A request pipelined behind one in flight reached the
handler after `close()`, and both answers still offered keep-alive. A `clientError` handler that
only ended the socket, against a client with `allowHalfOpen`, held `close()` for 400 seconds
before the run was stopped; destroying it, or Node's default, closed in under a millisecond.

**Enforced by:** Engineer — a test that sends the signal mid-unit. For an HTTP server, against a
real one: SIGTERM during a request, then the request completes, a new connection is refused, and
the process exits only after both; a mutant that exits at once and one with no repeated idle close
each fail it. A raw-socket test writes a held request, begins the stop, writes a second on the same
socket, and expects `200`, then `503` with `Connection: close`; another destroys the client socket
mid-request and expects the stop to wait for the handler; a third, from a half-open client, sends a
request the server cannot parse and expects the stop to finish.

## Working a queue

### SV-5 (MUST) Work that fails is left queued and retried with backoff; it is never marked done.
Keep failing items out of the way of newer work, and raise an alert when one keeps failing. A
refusal is not a failure to retry: a 4xx is a verdict on the request, except the ones the API
documents as transient (429 always; often 408, 423 and 425, and 409 in some APIs). Do not send a
verdict again — but it is not done either; park it for a person and raise an alert.

A worker that takes a batch never lets one item fail it. The batch selects only items it can
process, a job with nothing processable left is passed over for the next pending one, and an item
that cannot be processed holds only its own job open, until a later write supersedes it or a
person acts.

**Why:** a failure marked processed is a change the downstream system never receives; a failure
retried at the head of a queue every cycle starves everything behind it. One service's malformed
request cost five attempts and minutes of queue time each cycle before refusals were parked. In a
database-backed worker that takes the oldest pending job first, one issue that the job's map could
not place raised and rolled back the batch on every loop, so every later job of every tenant
stalled behind it.

**Enforced by:** Engineer — tests of each path, including one where an unprocessable item holds
only its own job and later jobs go on; its mutant drops the batch's filter (TS-5).

### SV-6 (SHOULD) A service replacing another starts in shadow mode.
It performs every read and records every write it would make, without making it, beside the system
it replaces, until the two have been compared. The mode defaults to shadow; live has to be asked
for by name. A shadow run is evidence only for what shadow exercises: it neither retries a failed
write nor raises the alerts writes would raise, so its silence proves nothing about retry, giving
up, alerting or any write path. Those are proven by rehearsal or in the first live days.

**Why:** one cut-over checklist ticked "no cycle fails repeatedly" because no alert had been raised
in shadow; review found shadow could not have raised one.

**Enforced by:** Engineer — the write facades (CD-6) record instead of writing in shadow mode.

**Prior art:** dark launching; GitHub's Scientist.

### SV-7 (MUST) One consumer per queue, unless every item is claimed under a lease (SV-8).
Never run two consumers of the same work at once without that claim: not the old and new versions
of a service, not copies on two hosts.

**Why:** two consumers that each believe an item is theirs both work it, and every write is made
twice — on a system that cannot deduplicate (SV-14), permanently.

**Enforced by:** Engineer for a deploy that stops the old container before starting the new;
Administer between hosts and during a cut-over. Missing Engineer control: a lock on the queue that
a consumer takes at startup, refusing to start while another holds it.

### SV-8 (MUST) Consumers that share a queue claim each item under a lease before working it.
A lease is exclusive and expires: acquired with a conditional write that succeeds only when the
item is unclaimed or its claim has expired, renewed while the item is worked, released in a
`finally`. Its store is one every consumer on every host reaches. Each grant carries a fencing
token that rises monotonically, recorded with every write made under it, so a write from a consumer
whose lease lapsed is detectable. Where an item needs several claims, every consumer takes them in
the same fixed order. Losing a lease mid-item stops work on it without committing. A report of
success is fenced like any other write: one that skips the check its failure report makes lets a
send that outlived its lease mark the item done, though the item has since been changed or claimed
again.

**Why:** a lock without expiry is held forever by a consumer that died holding it; a lock without
fencing cannot tell a live owner from one that woke after its lease ran out; a host-local lock is
no lock once a second host joins. A legacy fleet's record lock had none of the three.

**Enforced by:** Engineer, where built: a test runs two consumers against one queue with a short
lease and asserts no item is worked twice. Administer until then. Missing Engineer control, until
built: that test.

**Prior art:** Martin Kleppmann, "How to do distributed locking" (2016).

## Answering requests

### SV-9 (MUST) An HTTP service's errors are a registry of codes, and the registry is tested.
Every error body has one shape — a code, a message, optional detail — and the codes and their
statuses live in one table, which a test compares exactly, so renaming a code is a failing test
rather than a silent break in every caller. A missing record, a malformed request and an unmatched
route are different codes, even when all three are 404.

Each code also says whether the operation may have taken effect, since that decides whether a
caller may send it again (SV-21) or must settle it by reading (SV-14). A refusal, a statement the
server cancelled and rolled back (Postgres 57014), and a failure before anything was sent (no
connection to be had, a refused connection, 08001, 57P03, 53300) are retryable; a connection lost
after sending (the rest of class 08, a reset, 57P01) and a client deadline that passed after
sending are outcome-unknown. A test pins each code's class. The class belongs to a request, not to
its last statement: once a write of the same request has committed, any later failure answers the
may-have-taken-effect code, whatever the failing statement's own class, or the calls become one.
(PROPOSED)

**Why:** callers branch on codes (ER-8). A caller that treats any 404 as a deletion deletes real
data the day a path is built wrong. One registry's first review marked every database failure
retryable, which would have sent a write that had landed a second time. Its next review found a
handler that made two committing calls answer the second call's `busy`, retryable, after the first
had committed; the client's retry then found the invitation already spent.

**Enforced by:** Engineer — the registry test.

**Prior art:** RFC 9457 (Problem Details for HTTP APIs) solves the same problem with a different
body shape; either works if the codes are registered and tested.

### SV-10 (MUST) Health reports what was observed, and nothing records "reached" before the answer has been judged.
A `/health` endpoint reports each backend's reachability from what calls actually observed. A
backend that answers with a failure of its own is unavailable, not reached. A liveness check the
proxy polls touches no backend. When the service's own store is down, credentials cannot be
checked: answer 503, never 401, and never cache the outage as a refusal.

**Why:** recording "reached" first restarted the failure count on every call, so an outage never
aged on the health page. A 401 during an outage sends a caller to rotate a working credential.

**Enforced by:** Engineer — a test of a failure path makes two calls and asserts the count is two
and the outage start did not move; one call cannot tell the orders apart.

**Prior art:** liveness and readiness probes (Kubernetes).

## Alerting

### SV-11 (MUST) Something the operator must act on is an alert that is raised and cleared.
Raised when it starts, cleared when it resolves; the alerting system owns deduplication,
acknowledgement and notification. An alert belongs to the program, not one process: a restarted
process clears, on its next success, an alert an earlier one raised. Its subject names a record by
surrogate key, never by personal data (DP-3).

**Why:** an alert that is never cleared leaves the operator guessing whether the problem is over,
and one owned by a process stays raised after a restart, until the list of live alerts is mostly
stale and nobody reads it.

**Enforced by:** Engineer — the alerting client, with tests that a restart can clear.

**Prior art:** ISA-18.2 / IEC 62682 alarm management: an alarm has a defined state, owned by the
system, and returns to normal when its cause clears.

### SV-12 (MUST) One incident is one alert, however many items it affects.
Raise for the cause, not per record: a worker with hundreds of failing items raises one alert for
its queue, whose detail counts them and lists the first few by key. Update the detail when it
changes, not every cycle. Clear it only when the cause is gone, judged so that a restart, which may
forget what it counted, cannot clear a live incident: a cycle counts as complete for clearing only
if every row it read was run.

**Why:** an outage that fails every item would otherwise page someone hundreds of times, and teach
them to ignore alerts. One restarted process judged its queue from row counts alone and cleared an
alert while the stuck item's newest change sat filtered out.

**Enforced by:** Engineer for the completeness of a cycle (a test); Administer for the rest.
Missing Engineer control: a test against the alerting client's fake that one cause failing many
items raises one alert.

**Prior art:** ISA-18.2 / IEC 62682, alarm management in the process industries: every alarm
actionable, no floods. Google's SRE books on alert fatigue.

### SV-13 (MUST) Something outside the alerting system watches the alerting system.
An uptime monitor on other infrastructure polls its health endpoint and alerts through a separate
channel after consecutive failures.

**Why:** the watcher's own outage is the one thing it cannot report: the console goes quiet, and
quiet looks like nothing wrong.

**Enforced by:** Protect — the outside monitor.

## Calling other systems

### SV-14 (SHOULD) A write the other system cannot deduplicate is recorded as begun before it is sent, and one whose outcome is unknown is settled by reading that system, never by sending again.
Commit "sending" to your own store before the call. A timeout, a lost connection or a malformed
answer after sending is "unknown", not "failed": park the item, and after a settling interval look
for the write in the system of record itself. Found, record it done. Absent, it may be sent again a
bounded number of times, then left for a person. A replica cannot answer, because it lags. Only a
refusal raised before anything left the process is a plain retry; any other failure, an
unclassified throw included, may have landed — a client can throw after the remote answered, on a
response it cannot read.

**Why:** retry is right for idempotent work and wrong here. Against an API with no idempotency key
and no delete, a resent upload is a permanent duplicate. One design resent without a bound, and its
review found three plausible ways the search could miss a document that had landed.

**Enforced by:** Engineer — each state has a test that fails without it.

**Prior art:** idempotency keys (Stripe's API) are the fix when the other side offers them; the
transactional outbox pattern for the "begun" record.

### SV-15 (SHOULD) Read a change from a replicated feed only once it has settled.
Wait until a change is older than the replica's measured lag plus the source's stamp spread, and
leave younger rows for the next cycle; a cycle that leaves one has not read the whole queue
(SV-12).

**Why:** a read seconds after a change appears can see the change without the rest of it. One feed
stamped related changes up to five seconds apart on a replica fifteen seconds behind; a consumer
reading at once saw the previous state on about 3% of changes.

**Enforced by:** Engineer — the settle window, with a test. Higher: the feed itself withholds
changes younger than the window, so no consumer needs to know the numbers.

### SV-16 (MUST) Measure whether another system's update replaces the whole record.
Some update operations clear every member they are not sent; others keep or merge them, and the
same API can do each on different operations. Until measured, treat an update as a whole-record
replace: send the whole record you read, changed in place, never a fragment built from scratch.

**Why:** an update that omitted members cleared them in production.

**Enforced by:** Administer. A client that only offers read-modify-write makes it Engineer. Missing
Engineer control: that client, whose update takes only a record it returned from a read, so a
fragment does not compile.

### SV-17 (MUST) A 404 means "no such record" only when its code says so.
A missing version, a retired contract or a malformed path can also answer 404, and a 503 is "try
again later", never a verdict. A 200 with an empty list means nothing matched, not an error. This
is the caller's side of SV-9's registry, and an instance of ER-8.

**Why:** a caller that treats any 404 as "deleted" deletes real data when a version is retired.

**Enforced by:** Engineer — the client maps each code to a distinct `Result` error (ER-1), with a
test that a 404 carrying any other code is not read as "missing".

### SV-18 (MUST) Writes to a production system with no sandbox go only to records the owner designates, within a budget the owner states, and are put back.
Read each record first and restore it after; stop at the budget whether or not calls succeeded. The
budget covers the whole designation, shared across runs in one ledger, and admits a check only
while what is left covers it and its cleanup. Judge a create by the parent its body names, and
refuse every write type the owner has not named. Confirm which tenant the credentials reach by a
record kept beside them: an API's "who am I" names the user, and a test tenant cloned from
production carries production's users. This is the deliberate exception to TS-1.

**Why:** some systems have no test tenant for writes and bill every call; a write to a real
customer's record is a real change.

**Enforced by:** Engineer, where the client's write guard keeps the ledger; Administer otherwise.
Missing Engineer control, where the client has none: a write guard that keeps the ledger and
refuses a write outside the designation or past the budget.

### SV-19 (SHOULD) Every property name read from or written to another system is checked against its schema.
This complements BD-1 (which refuses a missing member only where the code parses it) and TS-11
(which holds fakes to what the service sends).

**Why:** some APIs do not refuse an unknown property in a read; they leave it out, so a wrong name
reads as empty forever. One importer read a field from the wrong object type; it had been empty in
production since before the rewrite.

**Enforced by:** Engineer — a test that reads the other system's schema (or a recorded copy) and
fails on a name the code uses that it lacks.

### SV-20 (MUST) Every outbound call has a deadline per attempt that covers the whole exchange, and the worst case of a unit of work fits inside the stop grace period.
What "deadline" means depends on what the call reaches:
- **HTTP and SDK calls:** a timeout signal per attempt, with the response body read inside the same
  signal and the same adapter `catch` (ER-3). `fetch` resolves when the headers arrive, so a
  deadline that ends there leaves the body unguarded. Build that signal from one `AbortController`
  per attempt, aborted by the attempt's own timer or by a listener forwarding the caller's abort,
  and remove both when the attempt ends; check the caller's `aborted` first, since an aborted
  signal fires no further event. Not `AbortSignal.any([caller, AbortSignal.timeout(ms)])` on a
  long-lived caller signal: on Node 24.22.0 and 26.13.0 it kept every attempt's signals alive
  until that attempt's timer fired, long after the attempt ended, and `getEventListeners` showed
  nothing; on Node 25.2.1 it kept them after the timers fired too. With the caller's signal still
  referenced, 100,000 attempts with 60-second deadlines held about 80 MB after 60 forced
  collections (217 MB on 25.2.1, and 182 MB there once every timer had fired); a controller per
  attempt held 0.2 MB on each.
- **Databases:** a client-side deadline on acquiring a connection from the pool, where nothing has
  reached the server yet; and a server-side bound on the statement itself (`statement_timeout` and
  `lock_timeout` in Postgres; `SET STATEMENT max_statement_time=N FOR ...` in MariaDB; or the
  engine's equivalent), with a test that a write blocked on a row lock is stopped and never
  commits. A client-side query timeout does not count. Measured with mysql2 on MariaDB, it only
  fires a callback: the statement runs on and can still commit, its connection stays checked out
  so draining the pool waits behind it, and a lock wait can last as long as the server allows
  (MariaDB's `lock_wait_timeout`, for metadata locks, defaults to a year). Keep a client timeout
  only to notice silence, and destroy the connection when it fires. Migrations taken under an
  advisory lock (DB-4) wait on purpose, so they have a bound of their own, not the request
  deadline, or a second migrate step started during a long migration fails instead of waiting.
- **A driver's cancel is foreign code too.** A deadline never ends a sent statement through the
  driver's cancel unless the adapter can check what that cancel did. In postgres.js 3.4.9 a cancel
  opens a socket of its own whose failure is discarded inside the driver and crashes the process;
  with pipelining it stops whatever the backend is running, which may be the statement ahead; and a
  cancelled statement queued on a connection can stall the statements behind it or lose the
  connection for good. Gate the connections in the adapter instead: one permit per connection, a
  statement waits in the adapter unsent, one still waiting at its deadline is never sent, one is
  sent only while enough of its deadline remains for the server's `statement_timeout` to end it in
  time, and its permit comes back only when the driver settles it. One adapter's six reviews each
  found another edge of the driver's cancel; the gate closed them all. (PROPOSED)
- **Subprocesses:** the child is killed when the deadline passes, and the caller checks the abort
  signal rather than the exit status, since an aborted child may report an ordinary exit (ER-10).
  A child made to die with its parent through Linux's `PR_SET_PDEATHSIG` dies with the thread that
  forked it, not the process: on kernel 7.0, a child forked from a worker thread got its SIGKILL
  as soon as that thread returned, while the process lived on. A decode helper spawned that way
  failed the next request as a crash, so helpers are spawned only from a thread that lives as
  long as the process.
- **Clients that take no signal:** the call can only be raced against the deadline and abandoned.
  It keeps running, and a paid API keeps billing it, so such calls are few and named, and the
  process exits explicitly at the end of the drain rather than waiting for them to settle.

A client's built-in default deadline counts only if a test pins that default.

A deadline turns a slow answer into an unknown outcome: the other side may have done the work and
answered late. A call that is retried after its deadline passes either carries the other side's
idempotency key, derived from the item and kept by that side for longer than the retry interval
(SV-21), or treats the timeout as unknown and settles it by reading the system of record (SV-14),
never as a failure to repeat.

A gate that replaces its pool when a call outlasts its deadline tells a dead connection from a busy
pool. Ending a pool with a timeout kills healthy transactions in flight: on postgres.js 4.1.1,
`end({ timeout: 0 })` rejected a running transaction with `CONNECTION_CLOSED`, uncommitted, where
a plain `end()` let it commit. So a pool that answered anything since the call began gives the
call one more deadline, and a test holds a healthy transaction while a short-deadline call waits.
The adapter cannot read a hung connection from its transaction callback, which postgres.js runs
only once the server has answered `BEGIN`; it reads time, since the driver ends a wait to connect
or for a free connection by its own `connect_timeout` and `queue_timeout`. A call with no time
left is refused before it begins, never sent with a server timeout of a millisecond: a 1 ms
`transaction_timeout` let 193 of 200 quick transactions commit and killed the connection in 4.
Connect failures are counted per attempt, not per call: the driver fails every call waiting on one
attempt with its `CONNECT_TIMEOUT`, then, while it backs off, fails each new call at once with a
copy, so a limit counts only a call that waited an attempt out, once per attempt. (PROPOSED)

The unit of work has one deadline of its own: a single abort signal created when the item is taken,
passed to every outbound call on its path and to every sleep between attempts, so each attempt runs
under whichever ends first, its own deadline or the item's. Once it passes, no call starts and no
read is waited for, but a write already in flight is always waited for, since abandoning it leaves
its outcome unknown. A test names every part of the exit budget and shows that

    item deadline + longest in-flight write + marking the item done + exit  ≤  stop grace period

(SV-4, DE-3), and fails on any part with no bound of its own. A call through a gate is counted at
the longest the gate lets it take, not at its deadline: with one more deadline for a busy pool, two
deadlines and the gate's margin. The adapter exports that bound beside the gate, and the test
computes from it, so a change to the gate moves the test. The budget covers every gated call the
stop waits for, not only the unit of work: the requests and health checks a server's drain waits
for too. The exit counts: flushing logs and sending to a monitoring service are outbound calls too.
The deadline is chosen from the measured duration of real items, with room to spare, and an item
that passes half of it is logged, so a deadline growing too tight shows up before items fail on it.

Until that signal exists, the worst case is a sum over the whole path of the unit of work, not over
one client at a time: for every outbound call, attempts × per-attempt deadline + backoff, counting
each client library's own retries and defaults, plus every deliberate sleep. One call without a
deadline makes the sum unbounded, and then no grace period is long enough. Either way, the design
absorbs a kill partway through an item: the item is not marked done, so it is retried (SV-5), and
its writes either replace whole records (SV-16) or are settled by reading the system of record
(SV-14).

**Why:** a call with no deadline holds its unit of work for as long as the other side chooses, and
a deploy's SIGTERM then kills it halfway. A client's defaults of 120 seconds a try and three tries
came to about six minutes against a four-minute grace, bringing back the kill the deadline was
meant to prevent. A loopback test caught a dropped timeout that fakes of the client's own interface
had passed (TS-9). Later, a worker whose contract test showed one client's worst case fitting its
four-minute grace turned out, summed over an item's real path, to spend about eleven minutes in
bounded calls across five services, and to make three calls with no deadline at all: two HTTP
adapters with no timeout and a database driver with no statement timeout. Checking clients one at
a time had hidden both the total and the gap. When the single deadline was built, its first draft
summed exactly to the grace and left nothing for the exit, which only review caught; and the exit
itself proved unbounded, because the monitoring client's sends had no timeout. The longest of about
17,000 measured items took 13 seconds, against the 90-second deadline chosen. A mail sender given
a 10-second deadline released a notice on any failure, to be claimed again an hour later; without
the vendor's idempotency key, a notice the vendor accepted after the deadline would have gone out
twice.

**Enforced by:** Engineer, partly: the exit-budget test above, or until the single signal exists, a
contract test that computes the worst case from the configured retry settings and compares it with
the deployment's grace period (TS-7); and a test against a real database that a lock-blocked write
is stopped by the server and never commits (TS-2). Missing Engineer control: a lint rule refusing a
call to `fetch` or a client method without a `signal` argument, outside tests. It would have caught
the two HTTP adapters, but not the database driver, whose bound is set on the server or in the
statement, where no call site shows it. Lint refuses `AbortSignal.timeout` and `AbortSignal.any` in
source, and a test asserts an attempt leaves no listener on the caller's signal.

A deadline test against a loopback server that never answers can only hang when the deadline is
broken: the open connection keeps the file's process alive past the runner's per-test timeout, and
a `finally` after the call never runs. On Node 26.13.0, with the signal removed, the run never
ended, and its summary when interrupted counted no failure. Something outside the call closes the
server's connections (`server.closeAllConnections()`): a backstop timer in the test, which fails a
broken deadline in seconds with a network error the test tells apart from the deadline's; or an
`after` hook, which runs only once the runner's per-test timeout cancels the test, and never if no
timeout is set (`node:test` sets none). With the example's deadline removed, its `after` hook ended
the file at the 30-second test timeout, and the mutant was killed.

**Example:** [`src/adapters/http.ts`](../examples/src/adapters/http.ts).

### SV-21 (SHOULD) Retry only what is transient and safe to repeat, a bounded number of times, with exponential backoff and jitter; use the other side's idempotency key wherever it offers one.
A retry is for a failure the other side calls transient (a network error before sending, 429, 503,
and the statuses its documentation names) on an operation that is safe to repeat: a read, or a
write carrying an idempotency key. Backoff grows exponentially and is randomized (full jitter), so
many clients that failed together do not retry together. The number of attempts is bounded, and the
bound counts toward SV-20's worst case. A write with no key and an unknown outcome is not retried
at all: it is settled by reading (SV-14). Only an error raised before anything left the process is
safe to retry for such a write; any other failure may have landed, including a client throwing
while parsing the reply. A 4xx other than those documented as transient is a verdict: never
retried, never marked done, parked for a person (SV-5). A 429 honours `Retry-After`.

**Why:** retries without jitter synchronize, and a recovering service is knocked over by its own
clients' second wave; retries of a non-repeatable write make duplicates. Bounded backoff for
failing work is field-tested (SV-5); jitter and idempotency keys are not yet proven in a project
under this standard, though both are long established elsewhere.

**Enforced by:** Engineer, where the retry policy lives in one adapter helper with tests for its
bound, its jitter and its refusal to retry a verdict. Missing Engineer control: a lint rule
refusing retry loops written outside that helper.

**Prior art:** Marc Brooker, "Timeouts, retries, and backoff with jitter" (Amazon Builders'
Library); Stripe's idempotency keys; Michael Nygard, *Release It!*

### SV-22 (MAY) Put a circuit breaker in an adapter whose callers would otherwise pile up on a failing dependency. (PROPOSED)
After a run of failures, the adapter fails fast for a cooling-off period without calling the
dependency, then lets a trial call through. It returns its own `Result` error for "breaker open",
so callers tell it from the dependency's failure, and it reports its state on the health endpoint
(SV-10). An open breaker records the dependency as unavailable; it never records an item as tried
and failed, or as done, or breaker state leaks into retry counts and parks healthy items.

**Why:** a synchronous service whose dependency is down spends every request waiting out a
deadline, and its own callers time out in turn. A queue worker rarely needs one: SV-5's backoff
already stops it hammering a failed dependency.

**Enforced by:** Engineer — the breaker and its tests (open, half-open, closed).

**Prior art:** Michael Nygard, *Release It!* (the circuit breaker pattern).

## Contracts that outlive a deploy

### SV-23 (SHOULD) A contract between services changes by expand and contract, never in one step. (PROPOSED)
Add a field as optional; deploy every consumer that reads it; only then make producers send it
always. Remove a field in the reverse order: stop reading, deploy, stop sending. A rename is an add
and a remove, in that order, never one change. The owner's client (RP-5) carries both shapes during
the change.

**Why:** in a rolling deploy, and after any rollback, an old and a new version run at once, and
each must understand the other. DB-4 applies the same discipline to tables, where it is
field-tested.

**Enforced by:** Administer. Missing Engineer control: a contract test in the owner's repository
that decodes recorded payloads of the previous release with the current client, and the current
client's output with the previous release's decoder.

**Prior art:** expand/contract ("parallel change").

### SV-24 (SHOULD) A payload that outlives the process that wrote it carries a version, and its reader accepts the current version and the one before. (PROPOSED)
Queue messages, stored JSON documents, cache entries and files written for a later run each carry a
schema version. The decoder (BD-1) accepts the current version and the previous one, mapping the
older into the current type, and refuses anything else by name. A new version is written only after
a release that can read it is everywhere, so a rollback never meets a payload it cannot read. A
change of meaning bumps the version as surely as a change of shape: a field whose shape stays the
same while what it holds changes is a new version, and the commit states what the previous release
does with payloads the new one writes (as DB-4 asks of a column).

**Why:** a queue holds work across a deploy. After a rollback, the previous image reads messages
the new one wrote; without a version it misreads them silently, and the kind of defect DB-4 records
for a column whose meaning changed reappears in the queue.

**Enforced by:** Engineer, where built: the decoder's tests include a recorded payload of each
accepted version. Missing Engineer control: a test that fails when the writer's version is higher
than any version the previous release's decoder accepts.

## Observability

### SV-25 (SHOULD) Correlation context travels implicitly, and the logger attaches it. (PROPOSED)
A request id or trace id, and the identity of the job or queue item being worked, are set once at
the entry point in an `AsyncLocalStorage` (available in Node, Deno and Bun), read by the one logger
the project uses, and forwarded by adapters as trace headers. No function signature carries them
for logging's sake. Code logs only through that logger. A correlation id is opaque and generated,
never derived from a record key or a person's identifier: the logger copies it into every line and
error, so whatever it is made of travels everywhere (DP-3).

**Why:** a `Result` error logged deep in a call chain is useless in a busy service unless it can be
tied to the request or item that caused it, and threading an id through every signature is noise
that an agent will get wrong somewhere.

**Enforced by:** Engineer — `no-console` outside the logger module, and a test per adapter proving
the context survives the adapter's callbacks and timers (context is lost across some callback-based
APIs).

**Prior art:** W3C Trace Context; OpenTelemetry context propagation.

### SV-26 (MUST) Implicit context never decides authorization. (PROPOSED)
Tenant, user and permission are explicit, branded parameters (BD-5) of every function that acts on
them. Ambient context may record who is acting, for logs, but no code reads it to decide what is
allowed.

**Why:** implicit context can be lost (a callback that drops it) or leak (a pooled resource that
keeps the last request's), and either fails silently. For a log line that costs a missing field;
for an authorization check it costs another tenant's data.

**Enforced by:** Engineer — `no-restricted-imports` allows the context module's getter only in the
logger and the entry points. That lint confinement is what makes the rule real; without it only
review would hold it. It is MUST while still proposed because the hazard is one that would hurt any
project.

## Serving browsers and strangers

### SV-27 (MUST) A code or token handed across origins in a URL is bound to the browser that started the flow. (PROPOSED)
Where one host sends the browser to another with a code in the URL (a sign-in handed from an auth
host to a tenant's host, an OAuth callback), the host that starts the flow sets a nonce in a cookie
only it can read (a `__Host-` cookie) and passes only the nonce's hash along. The code is stored
with that hash, and spending it requires the cookie whose hash matches, checked in the same
statement that spends the code, so a wrong nonce does not burn it.

**Why:** a code that is single-use, short-lived and kept out of the `Referer` is still a login CSRF
when nothing ties it to a browser. Any page can send a victim's browser to the accept URL with a
code the attacker minted for their own account, and the victim is signed in as the attacker, typing
their own data into the attacker's account. One service's review found exactly that in a handoff
that had all three of the other protections.

**Enforced by:** Engineer — a test that a code is spent only in the browser that asked for it,
mutation-tested by removing the nonce check (TS-5).

**Prior art:** OAuth 2.0's `state` parameter (RFC 6749, section 10.12) and PKCE (RFC 7636).

### SV-28 (MUST) A check skipped for requests that are not from a browser names the credential that proves it. (PROPOSED)
An Origin or CSRF check may be skipped only for a request carrying a well-formed credential of a
scheme a browser never sends by itself, such as `Authorization: Bearer <token>` in the token's own
format. Any other `Authorization` header is ignored, and the cookie and its Origin check decide.

**Why:** a browser attaches `Authorization: Basic` by itself once a user has signed in to a proxy
with Basic authentication, as staging hosts often have. A rule that read "any Authorization header
means not a browser form" opened a logout CSRF in one service's first version.

**Enforced by:** Engineer — a test that only a well-formed bearer token skips the Origin check,
with a Basic header and a malformed bearer among its cases.

### SV-29 (MUST) A decision about what a dependency verified is taken from that dependency's answer, at the call. (PROPOSED)
Where a request is trusted more because a backend accepted something (a token the database
recognized, a signature a service checked), the call site records the backend's own answer on the
request. Nothing later reconstructs it from the outer response's status.

**Why:** one service exempted a token "the database had accepted" from a hold on refused tokens,
judged by any response below 500 other than 401. A 404 for an unknown path, or a 403 from a
session-only route, gave such a response without any database call, so a forged token could vouch
for itself and reopen the unlimited database calls the hold existed to stop.

**Enforced by:** Engineer — the answer is a typed value the call returns, and a test sends a forged
token to a route that never consults the backend.

### SV-30 (MUST) A rate limit can be neither reset nor spent by someone it does not limit. (PROPOSED)
- **An in-memory limiter never evicts a partly spent bucket.** Bounded by a number of keys, a new
  key replaces only a full bucket among those used longest ago, and is refused when none is full:
  it fails closed, and the bound is chosen with that in mind.
- **A limit keyed by a shared resource (a tenant, an account) is spent only by requests authorised
  to act on it.** Check it before the call and debit it only on success; an unauthenticated or
  refused request is limited by the caller's own key. The overshoot is bounded by the number of
  concurrent requests.
- **Keys are what one caller cannot vary.** An IPv6 client is keyed by its /64, since a subscriber
  chooses freely within it; a proxy's client-address header counts only when it parses as exactly
  one address.

**Why:** a limiter that evicts the least recently used bucket lets an attacker flood new keys until
the target's spent bucket is gone, and the target's limit comes back full: keyed by account, that
undoes a limit on password guessing. In another service, a tenant's invitation allowance was spent
before the session was checked, so anyone with a well-shaped cookie could exhaust it for the
tenant's administrators.

**Enforced by:** Engineer — a test per bullet: a flood of new keys leaves a spent bucket spent; a
refused request spends nothing of the shared allowance; addresses within one /64 share a bucket.

### SV-31 (MUST) A check acted on in a later call is made again in that call, under a lock the operation it races also takes. (PROPOSED)
When a decision made in one call is acted on in another, or in the service between the two, the
acting call re-checks what was decided. In Postgres, the function that acts takes the value that
was checked and holds the row `for share` with a predicate on it
(`where password_hash = $checked`), refusing when no row matches; the operation it races updates
that row first, so under READ COMMITTED the re-check waits for it and then reads the new value.

The same holds inside one call that waits for a lock. Every check made before the wait is stale
once the lock is held: make each again after taking it, against what the lock now protects. That
is who may act, and also that what is acted on still exists and still qualifies. In plpgsql,
`select ... into` a row that has gone, and `update ... returning ... into` that matches none, leave
the variable null without an error (Postgres 18.6); write `into strict`, which raises
`no_data_found` (P0002), or test `found`, so the absence becomes a not-found answer, not nulls.

Take the weakest lock that still conflicts with the state change, so the guard serializes only the
race. Where a write uses a row that another operation may retire (an option being archived), the
use takes `for key share`, which its foreign key takes anyway, and re-reads the state under it
(`where archived_at is null`). Only the retiring change takes `for update` before it updates. An
ordinary update of the row (a rename, a reorder) takes `for no key update`, which conflicts with
`for share` but not with `for key share`. On Postgres 18.6, a rename waited behind an open
`for share` and not behind an open `for key share`. A use under `for key share` waited for an
archive that had taken `for update`, then found no row. Without that `for update`, the archive's
update alone did not make the use wait, and the use read the option as live.

A row that other rows reference is held `for no key update`, not `for update`, unless the change
must make the referencing writes wait, as retiring it must. `for update` conflicts with the
`for key share` every foreign key check takes, so it also stops writes that only reference the row,
and two transactions that take the same rows in opposite orders deadlock. Where `for update` is
needed, every transaction takes the rows in one order.

What a batch selects is a check too. A batch locks, at least `for share`, every row whose value
decides what it selects, not only the rows it writes (`for no key update of i skip locked for share
of pw`), and a writer that changes such a row locks it before reading anything it bases the change
on. On Postgres 18.6, while a change to a mapping row was uncommitted, a batch that joined the
mapping without locking it selected five items by the old mapping; with `for share of` the mapping,
it waited for the change and selected none.

**Why:** a service verified a password in its own code and then called the database to start a
session. A password reset that committed during the check had revoked every session, yet left one
alive: the one started from the stale check. Creating an API token raced the same reset the same
way. A function that changed a tenant's members checked that the caller was an administrator, then
waited for the tenant's row; an administrator demoted or deactivated by the change it waited behind
then acted anyway. A later change to a board waited behind the board's deletion, re-checked only
its caller, as this rule then said, and answered 200 with a board of nulls; given columns, it
answered a wrong 422, or a 500 from a NOT NULL violation. Holding an option `for share` while an
issue was written closed the race with its archiving, but made every rename and reorder of the
field's options wait behind open writes. A publish held a layout `for update` and then updated a
pending move, while a background worker held that move and wrote issues whose foreign key
referenced the layout: each waited on the other. On Postgres 18.6 that order deadlocked and the
worker's writes were lost; with the layout held `for no key update`, both committed. A batch that
moved issues selected them through a mapping of types to versions without locking it, and an
administrator's change to the mapping, validated against what the batch had not yet committed,
could leave issues no job would place.

**Enforced by:** Engineer — a sequential test can pin the re-check: call the acting step with a
value the race has since replaced, and assert it refuses. For a check after a lock, a test opens a
change that demotes the caller and holds its lock, starts the call so that it waits, then commits
the demotion and asserts the call changed nothing. For a retiring change, a test starts the archive
and holds it, starts the use so that it waits, commits the archive and asserts the use is refused;
one mutant drops the use's lock and another the archive's. Mutation-test the predicate and the
second check (TS-5).

**Prior art:** time-of-check to time-of-use (TOCTOU), CWE-367; the row-level lock conflict table
in the Postgres manual.

### SV-32 (MUST) An answer that is not a success never carries a long-lived cache. (PROPOSED)
A header set for a route lands on every answer the route gives, its errors included, unless the
server is told otherwise. Set a long or `immutable` cache only on a success, and give an error
answer `no-store`. Answers the server builds itself (its own 404, 502 or 503) can take a path the
site's header settings never reach, so a header the site removes (`Server`, a proxy's `Via`) is
removed there too. In Caddy, the site's `header` directive applies before the handler runs and
does not reach its own errors; a `handle_errors` block sets `Cache-Control no-store` and repeats
the removals.

**Why:** a release served its hashed assets with a year-long `immutable` cache set on the asset
route. A browser that asked a node mid-release for an asset not yet published there got a 404
under that cache, for a name that never changes, so the page stayed broken for that client. On
Caddy 2.11.7 the 404 carried the immutable header and `Server: Caddy` although the site removed
`Server`; a `handle_errors` block gave it `no-store` and no `Server`.

**Enforced by:** Engineer — a test that requests a missing hashed asset and asserts the 404 carries
`no-store` and none of the removed headers, and one that asserts the same of the proxy's answer
when the service is down.

**Prior art:** nginx's `add_header` applies only to success and redirect codes unless given
`always`; RFC 9111 lets a cache store a 404 for as long as its explicit freshness says.

### SV-33 (MUST) A redirect target taken from a request is a path on the same host, checked where it is used as well as where it is taken. (PROPOSED)
A return path (`?to=`, `next=`, a sign-in's "come back here") is accepted only as one slash
followed by visible ASCII with no backslash, never starting `//`, and of bounded length; anything
else falls back to `/`. One function makes that check, and every place that redirects to a stored
target calls it again: a cookie or a row holding the target can be set by another tool, by an older
release, or by the client itself. Keep the stored copy where the client cannot write it, a
host-only (`__Host-`) HttpOnly cookie or a server-side session, but do not rely on that alone.

**Why:** a deep link opened while signed out must come back after a sign-in on another host, so the
path is stored across the round trip. A check made only where it was stored would turn any other
way of setting that cookie into an open redirect. The character rule is the browser's, not the
server's: Node 24.22's WHATWG URL parser resolves `/\evil.com` and `/<tab>/evil.com` against
`https://app.example` to the host `evil.com`, as it does `//evil.com`, while `/%2F/evil.com` stays
on `app.example`.

**Enforced by:** Engineer — the one checking function, and a test that sends bad targets to the
first step and a forged stored target straight to the step that redirects. Mutation-test the check
at both places (TS-5).

**Prior art:** CWE-601, URL redirection to an untrusted site ("open redirect"); the WHATWG URL
standard's treatment of backslashes and stripped tabs and newlines in special schemes.

### SV-34 (SHOULD) A view that follows changes knows the feed position its data was read at, and the position each stream starts from. (PROPOSED)
A page reads its data and then opens a stream of changes; a change committed between the two is in
neither, and nothing says so. So every read a live view shows also answers the feed's head
position, taken before the data or in the same snapshot, and a stream's first message (its `ready`)
names the position it follows from. The view keeps the highest position it knows of, its data's or
the last change it heard, and reads again only when a stream starts past it, so a first load does
not read twice. Changes heard before the data arrives are kept and applied after it. A view whose
refresh fails stays marked stale until one succeeds.

**Why:** a project's first live page lost changes in that gap at first load, and again when another
browser tab took over the stream. The message meant to make the other tabs read again had a shape
the channel's own schema refused, so it never arrived, and a test passed only because a cursor
shared on the server delivered the change some other way; a mutant showed the test proved nothing.
Reading again on every connect closes the gap but doubles every first load.

**Enforced by:** Engineer — an end-to-end test that commits a change while the page's data is on
its way and asserts the page shows it once the data arrives, and one that closes the tab holding
the stream and asserts every other tab reads what it missed. Mutation-test both (TS-5).

**Prior art:** Kubernetes's list-then-watch, in which a list answers a `resourceVersion` and a
watch resumes from it.

### SV-35 (SHOULD) A page knows the release it was built from, and compares it with the release each answer names. (PROPOSED)
The page's shell carries its release, written in when the build is published; the publish step
refuses a shell with no place for it, and checks the release name against the pattern the
configuration allows before writing it into HTML. The client compares that stamp with the release
each answer names (a response header), and reloads or warns when they differ. It never takes the
first answer's release as its own.

**Why:** a page whose shell came from one release, and whose first answer came from the next, took
the newer release as its own and ran the older code against it for as long as it stayed open;
during a rolling deploy (DE-15) the same page could reload more than once.

**Enforced by:** Engineer — the publish step's refusal, and an end-to-end test in which every
answer, the first included, names a newer release; it killed a mutant that ignored the stamp.

### SV-36 (SHOULD) A page opened by a single-use link spends its code only on a person's action, and never needs its address again. (PROPOSED)
The page reads the code from its address once and removes it (`history.replaceState`), so it is
off the screen and out of the tab's history; from then on every state works from the code held in
memory:
- the code is spent when the person acts (a button), never on arrival, since mail security
  scanners and link previews open a link before its recipient does;
- a failed lookup, or a spend whose answer was lost, is retried with the code in memory;
- a reload, which no longer has the code, says to open the link again, not that it was used;
- a not-found after a try whose answer was lost (a network error, a timeout, a proxy's 5xx) says
  that the earlier try may have worked, not that the link was used.

**Why:** a review of pages that took the code out of their address found three states that misled:
a reload said "link used", a failed read-only lookup could not be retried, and a retried spend
whose first answer was lost got not-found and said "link used", though the first try may have
worked.

**Enforced by:** Engineer — end-to-end tests that follow the link from the delivered message
(TS-22): one opens it in a separate browser context first, as a scanner would, and spends it
afterwards; one reloads the page. Mutants that spend on arrival, and that report a missing code as
spent, were killed (TS-5).

**Prior art:** RFC 9110's safe methods (opening a link must not change state); the confirm step
common in sign-in links for the same scanners.

# 04 Errors

Exceptions are invisible in a function's type. A caller cannot see what a function throws, the
compiler cannot check that it was handled, and a `catch` receives `unknown`. This chapter makes
expected failures part of the type, and confines exceptions to the two places they belong: foreign
code, and bugs.

### ER-1 (MUST) Expected failures are values: `Result<T, E>`.
A function that can fail in a way its caller must handle returns a `Result`:

    type Result<T, E> =
      | { readonly ok: true; readonly value: T }
      | { readonly ok: false; readonly error: E };

`E` is a discriminated union built only from the program's own words — a kind, a status, a
registered code, a member path — never a message or a value from outside. A failure can then be
logged and recorded whole without leaking data (DP-3). Callers switch on `E` exhaustively (LN-3),
so a new kind of failure is a compile error at every handler. Convert a codebase whole, not module
by module: a seam where a `Result` is turned back into a `throw` loses its description.

**Why:** this is the largest practical gain of the whole standard. Error records that kept only an
exception's class name made a revoked credential, an outage, a schema change and a timeout look
identical; typed failures recorded which. The first conversion found a timeout reported as bad JSON
and 19 tests that passed on any error.

**Enforced by:** Engineer — the compiler forces narrowing on `ok`; LN-3 forces exhaustive handling;
LN-6 forces use; ER-2 to ER-4's lint rules confine `throw` and `catch`.

**Prior art:** Rust's `Result`; railway-oriented programming (Scott Wlaschin); neverthrow and
Effect in TypeScript. Whether to use a library or a type of about thirty lines is open; projects so
far have used their own, with a lint plugin.

**Example:** [`src/result.ts`](../examples/src/result.ts).

### ER-2 (MUST) `panic()` is the only `throw`, for what the types rule out.
A broken invariant — a bug in this program, never a failure of something it depends on — calls
`panic(message)`, which throws a `Panic`. The `default` of an exhaustive switch calls
`unreachable(x: never)`, which panics. Nothing else throws, and `Promise.reject(...)` is a throw in
every spelling (`Promise["reject"]`, `Promise?.reject`).

**Why:** a `throw` that is not a bug is an expected failure hiding from the type system (ER-1).

**Enforced by:** Engineer — `no-restricted-syntax` on `ThrowStatement` and on `Promise.reject`
calls, with the panic module and the adapters (ER-3) exempt by file.

**Prior art:** Rust's `panic!` and `unreachable!`.

### ER-3 (MUST) Foreign code is met only in adapters.
Every external package, every `node:` module and every SDK is imported only under `src/adapters/`.
The exceptions are listed by name in the lint configuration: libraries that never throw on their
documented path (the schema library's non-throwing parse, the project's `Result` module), and the
test runner and assertion library, in tests only. An adapter calls the foreign code, catches what
it throws, and returns a `Result`.
- **Classify by the foreign code's own marks** — its error class, a driver's error code, an errno —
  and call anything else unexpected, never the system's failure: a bug in your own row reader must
  not read as a database outage. An errno the runtime has no class for (`ENOSPC`, `EIO`) arrives as
  a plain `Error` whose `code` is the errno; a check limited to `instanceof` calls a full disk
  "unexpected". A class alone can mislead: `fetch` throws `TypeError` both for a network failure
  (with a `cause`) and for a request it refuses to send (credentials in the URL, a bad header — no
  `cause`), and only the first is an outage.
- **An adapter may throw where a framework needs it.** A database driver that rolls a transaction
  back only when its callback throws; a scheduler that records a cycle as failed only when its
  callback throws. There the adapter turns an error `Result` into a throw to get the behaviour, and
  hands the `Result` back. Write it once, test it once. Without it, every failed cycle is recorded
  as clean. What it throws is an `Error` subclass carrying the `Result`'s error as a field, never
  the error value itself: a framework that logs an uncaught rejection prints a plain object as
  `Object`, with no message and no stack.
- **`fetch()` resolving means only that the headers arrived.** Read the body inside the same catch
  as the request, with the same timeout signal, or a connection dropped mid-body escapes the
  adapter as a bare `TypeError`. A vendored client may wrap what `fetch` throws but not its body
  reads; check.
- **A foreign package's types are claims about it (BD-8).** In postgres.js 3.4.9, `ReservedSql`
  inherits a declared `begin()` from `Sql` and has none at run time; `reserve()` on a pool that has
  never connected never settles when `fetch_types` is `false`; a statement on a reserved connection
  whose backend has gone crashes the process with an uncaught `TypeError` inside the driver, and
  nothing tells the holder while the reservation sits idle; and a string bound to a `$n::jsonb`
  parameter is stored as a JSON string, so `${JSON.stringify(x)}` stores `"{\"a\":1}"`, whose
  `jsonb_typeof` is `string`. Test each adapter against the real library and a real server (TS-2),
  with a test that pins each such behaviour, and give every wait on foreign code a deadline
  (SV-20), so a promise that never settles fails the test instead of hanging it. Where the
  library's surface is the hazard, take it away: a service whose requests are each one call can
  have a pool type with no reservations or transactions at all, with a type-level test that
  `reserve` does not exist on it.
- **A failed statement fails its transaction scope, caught or not.** In postgres.js 4.1.1 the
  driver records each failed statement against the scope it ran in, and when the scope's callback
  returns, rejects with the first one, so the scope rolls back. A raw `SAVEPOINT` and `ROLLBACK TO
  SAVEPOINT` do not change that, though the server accepts them; recover only inside
  `tx.savepoint(...)`. A failing job run under raw savepoints in the transaction that claims it
  therefore rolls back the claim and its recorded attempt too, and comes back at once with its
  attempt count unchanged. When the session itself is lost inside a savepoint (the backend
  terminated), `sql.begin` rejects with the loss (`57P01`), sometimes before its callback has
  finished, while `tx.savepoint` often rejects with the work's own error: only `begin`'s rejection
  tells an outage from the work's failure. A test ends its own session with
  `pg_terminate_backend(pg_backend_pid())` from a second connection under the same role.

**Why:** libraries throw from wherever they are called, so they are called from one place. That
place is also the only one that knows the library's error marks, so it is the only place a failure
can be classified honestly. In one browser application, an error helper returned a plain object
that 279 call sites threw. Every rejection nothing caught reached the console as the bare word
`Object`. Once the helper returned an `Error` subclass, the console named the failure and the
action that raised it. LN-1's `only-throw-error` refuses that throw; the codebase was not yet
running it.

**Enforced by:** Engineer — `no-restricted-imports` allows foreign modules only under
`src/adapters/`; `no-restricted-syntax` allows `catch`, `.catch(...)` and a `.then(...)` rejection
handler only there and in ER-5's catch-alls. Test fakes that stand for foreign code live in
`test/fakes/` and may throw and reject as the real thing does; they do not `panic()`, which claims
a broken invariant.

**Prior art:** ports and adapters (hexagonal architecture, Alistair Cockburn); the anti-corruption
layer of Domain-Driven Design (Eric Evans).

**Example:** [`src/adapters/http.ts`](../examples/src/adapters/http.ts).

### ER-4 (MUST) Built-ins that throw are called through wrappers that return a `Result`.
`JSON.parse`, `new URL`, `BigInt(...)`, `decodeURIComponent`, `atob`, `structuredClone`,
`Response.prototype.json` and their kind live in one small module of wrappers, each returning a
`Result` (and, for parsing, taking a schema: BD-1). Prefer a built-in's own non-throwing form where
the runtime has one: `URL.parse` answers `null`, so its wrapper needs no `try`;
`import.meta.dirname` gives a module's directory without building a `URL`; and a lenient
`TextDecoder` whose output re-encodes to the same bytes tells valid UTF-8 without the throw of
`fatal: true`, provided it is built with `ignoreBOM: true`, since otherwise a leading byte-order
mark is stripped and never round-trips. An option that sounds forgiving may not cover every input:
`Temporal.PlainDate.from` with `overflow: "constrain"` clamps a day of 40 but throws a
`RangeError` on a month or day of 0, so the wrapper refuses those first.

**Why:** `JSON.parse` throwing on a malformed body looks, at the call site, exactly like a line
that cannot fail. A wrapper puts the failure in the type, where the caller must handle it.

**Enforced by:** Engineer — `no-restricted-globals` and `no-restricted-properties` outside the
wrapper module. The list is never complete; review adds to it when a new throwing built-in shows
up.

**Example:** [`src/adapters/builtins.ts`](../examples/src/adapters/builtins.ts).

### ER-5 (MUST) Every entry point keeps a counted catch-all.
"Returns a `Result`" does not mean "never throws": a bug, a `Panic`, or a throw from a library the
adapter did not anticipate still arrives. Every caller of a port — a request handler, a queue loop,
a scheduled job — catches what it does not expect in one function whose name says so, so lint can
find it (for example a `Net` suffix, for "safety net": `handleRequestNet`). It records the throw by
class name, and a `Panic`'s message (the program's own words, and the only diagnosis of the
invariant); counts it toward the run's failure limit, raising or feeding an alert (SV-11); and
never treats it as success. It never records a foreign error's message or the error object, which
may quote the input that failed, and records its `code` only when that matches
`^[A-Z][A-Z0-9_]{0,63}$`, or a SQL state only when it matches `^[0-9A-Z]{5}$` (most begin with a
digit: `23505`, `42P01`). Without the bound, an error body written wholly in capitals passes as a
code. A code withheld is recorded as a word the pattern refuses, such as `unprintable`; a
placeholder like `UNPRINTABLE_CODE` could be a code a server sent. It may record the first stack
frame, to find the program's own `TypeError` without its message, but only by skipping the stack's
header (`name: message`, as many lines as that holds, or the name alone when the message is empty),
and records none when the stack does not begin with that header: a message can hold a line that
looks like a frame. The header is written when `.stack` is first read, which is what lets it match
an error whose name or message a driver set after construction; a test pins both shapes, so a
runtime that writes it earlier fails the test instead of dropping those frames. A message changed
after `.stack` was read leaves the old message's lines under a header that still matches, so code
never assigns `message` to an error once its stack has been read.

A framework may catch a throw before the catch-all sees it. In Hono (4.13.23), a thrown `Error`
stops at the layer that threw: the framework passes it to its error handler, answers 500, and
sets `c.error`, so an outer middleware's `try { await next() } catch` never runs for it; only a
throw that is not an `Error` reaches that `catch`. A catch-all written as middleware reads the
framework's error slot after `next()` and keeps the `catch` for the rest. The framework's default
handler is replaced too: Hono's prints the whole error object. A test throws an `Error` from a
handler and asserts the catch-all recorded its class.

**Why:** the first draft of one conversion deleted every catch-all, reading "returns a `Result`" as
"never throws". Review found a bug would then leave no record and could never raise the alert. A
foreign error can carry a secret: a database driver that parses its connection string with
`new URL()` throws on a password with an unescaped `#`. On Deno 2.9.6 the `TypeError`'s message
quoted the whole string, password included; on Node 26.13.0 the message was only "Invalid URL",
but the error carried the string as `input`, and printing the object showed it (DP-6). A message
of `"bad value: hunter2\n    at secret (hunter2:1:1)"` made the first line of its stack that begins
`at` the forged one, on Node 26.13.0 and Deno 2.9.6. On both, an error whose name and message
were set before its stack was first read began `DbError: second`; one whose message was cut to
`"x"` after a read kept the forged frame under the header `Error: x`. One service's catch-all,
written as `try { await next() } catch` in Hono, recorded every crash as a bare 500 with no class
from the day it was written.

**Enforced by:** Engineer — the lint rule in ER-3 permits `catch` only in adapters and in functions
with the catch-all suffix. Administer that each entry point has one. Missing Engineer control: a
test that lists the entry points (routes, queue loops, scheduled jobs) and fails on one whose call
into a port is not inside a catch-all. For the message, Engineer in part: `no-restricted-syntax`
with `AssignmentExpression > MemberExpression.left:matches([property.name='message'],
[property.value='message'])` refused `e.message = ` and `e["message"] = ` on ESLint 10.13.0 and
passed a read; it does not see `Object.assign`.

### ER-6 (MUST NOT) Turn a failure into success.
No `catch` that neither records nor returns the failure; no unawaited promise (LN-4); no path that
marks work done after it failed. Where a failure is tolerated on purpose — a best-effort cleanup —
record it and say so in the code.

An operation that can be done, skipped or stopped returns those three cases, never a boolean that
means "carry on": some caller will read it as "it worked".

State kept from one call to the next carries a failure with it. When one item of a stream is lost
or damaged, everything held is marked as not whole, and so is each result built on it, until an
item that depends on nothing held replaces it.

An update that cannot be read is a loss too. What it would have replaced may no longer hold, so the
older value is not used in its place: whatever needs it is refused or marked, until a readable
update arrives. Where the damage hides which entry was meant, that goes for every entry it could
have been.

The code that keeps the state may have no way to see that an item is missing. Whoever holds the
list of items (a container's index, a sequence number) reports each one that is not there, and the
interface has a way to say so.

**Why:** of every defect class seen across the projects behind this standard, this one recurs most.

A file manager's copy returned true after an error the user had chosen to skip, and the move that
called it then deleted the original.

A video decoder that lost one frame decoded the next ones from the older frames it still held, with
no error, and handed them over as sound. Reading the code found it. Fuzzing could not, since
nothing crashed, nor could comparison with a reference decoder, which was only ever given sound
files.

The project then lost each frame of four 9-frame films in turn. With the lost frame replaced by a
broken or an empty one, the mended decoder handed over no wrong frame as sound, and with the
marking taken out again it handed over 8. With the frame removed and the decoder not told, the
mended decoder handed over 8 as well. Seven of those came from one film, encoded so that a frame
takes only its pixels from earlier ones; in most others the damage showed itself as an error.

The same project's decoder for still pictures met a header it could not read, sent to replace an
earlier one of the same number. It kept the earlier one, decoded a wrong picture with it, and
called the picture complete. The checksums in the format's official streams showed it.

**Enforced by:** Engineer for the promise half (LN-4) and the `catch` placement (ER-3); Administer
for the rest, in review. Missing Engineer control: a lint rule refusing a `catch` block or
rejection handler that neither returns a failure nor records one through the project's logger. No
practical Engineer control for a path that marks failed work done: judging it needs to know what
done means for that work.

Engineer for kept state: a property test loses each item of a sound stream in turn, reported as
missing and replaced by a broken one, and requires every later result to equal the whole stream's,
to be an error, or to be marked. Its streams include one whose items take as little as possible
from each other, where a loss causes no error of its own, and a planted bug that leaves out the
marking must make it fail (TS-5).

### ER-7 (MUST NOT) Answer an impossible case with a default.
A regex group the pattern requires is checked, and a missing one is a `panic()` or the function's
own "unparseable" result, never `?? 0`.

A guard that sorts another system's values into "blocks" and "permits" has the same default
hidden in its form: an allow-list of blocking statuses lets a status added later permit, and a
deny-list of permitting ones blocks it. Where the source's full set can be read (an enumeration
type, a lookup table, a published schema), a test pins the two lists against it, so a new value
fails the test before it falls either way. Where it cannot, the guard fails closed, or the code
says which way it fails and why, at the list.

**Why:** a default turns the impossible into a wrong value that passes, and is often dead code that
a reader still trusts. A guard that refused a write while some order was in a blocking status
listed those statuses (`status in (1, 2, 3, 5)`), so its empty answer would permit the write for
an order in any status the source added later.

**Enforced by:** Administer, in review. `noUncheckedIndexedAccess` (CP-1) forces the check; nothing
forces its answer to be honest. Missing Engineer control: `no-restricted-syntax` refusing `??` or
`||` with a literal right-hand side (`0`, `""`, `[]`, `{}`) on an indexed read, a regex group or a
member of outside data, each exception justified in place. For a guard over another system's
values, Engineer: the test pinning its lists against the source's set.

### ER-8 (MUST) Branch on error codes, never on message text.
Where another system offers only text, match it exactly, write down the dependency, and ask its
owner for a code. Checking the message as well as the code, to stay safe against an older version
of the other side, is allowed and recorded.

A driver's code is the driver's own naming, and it can be missing: branch on the server's number
where the driver may not know it, and take the server's own marks (a SQL state) as the sign that
the server answered. A failure counts as "no answer", to be retried, only when it is on a list
of transport failures; anything else is passed on as a failure or a bug. The list names codes, and
for a failure a driver raises with none (a pool's acquire timeout, a closed connection), its class
or the driver's own mark; a wrapper's code can hide the transport's, which then sits in the
wrapped error. That a code is printable (ER-5) bounds what is recorded, not what the code means.

**Why:** messages get reworded; codes are a contract. Against MariaDB 10.5.23, mysql2 3.11.5 left
`code` undefined on a statement stopped by `max_statement_time`, with errno 1969 and SQL state
70100, since it names a number only from a table taken from MySQL; a server error it knew carried
both a code and a SQL state, and a refused connection (`ECONNREFUSED`) or an unknown host
(`ENOTFOUND`) had a code and no SQL state. So did a configured port of 70000:
`ERR_SOCKET_BAD_PORT`, a `RangeError` from Node itself. An adapter that read "a code and no SQL
state" as "no answer" would retry a configuration error as an outage. A query on a closed mysql2
connection failed with no code at all ("Can't add new command when connection is in closed state").
A review of a service on three drivers found more of both kinds: a pool's acquire timeout and an
ended connection arrived with no code, so a hung server's queued requests would have answered 500
while its health check stayed green; and mssql 11.0.2 reported a socket lost mid-request as
`EREQUEST`, with tedious's `ESOCKET` only in the wrapped error.

**Enforced by:** Administer. SV-9 is the server side: a registry of codes, tested. Missing Engineer
control: `no-restricted-syntax` refusing a comparison, `includes`, `startsWith` or regex test on an
error's `message` property, with the recorded exceptions exempt by file.

### ER-9 (MUST) A process-level handler treats anything that reaches it as a bug.
`uncaughtException` and `unhandledRejection` handlers report the error (by class, and a `Panic`'s
message) and exit non-zero. They never resume. Both are installed: with only `unhandledRejection`,
an EventEmitter's unhandled `'error'` and a throw from a timer reach Node's default printer, which
writes the message and the stack (Node 24.22.0 and 26.13.0), and a message may quote data (DP-3).

Every exit the program chooses (settings refused at boot, a failure reaching these handlers, the
end of a stop under SV-4) goes through one exit point. It waits for standard output to take what
was written (`process.stdout.write("", callback)`), exits 1 if a short backstop passes first,
and joins an exit asked for while another waits: the worse code wins, and both lines go out.
`process.exit` straight after the last log line loses the end of the output, which is the line
that says why. Two exits that each flush on their own race, and a crash during a clean stop's
flush exits 0. At boot, `const settings = config.ok ? config.value : await refused(config.error)`,
with `refused(): Promise<never>`, narrows `config`; an `if` block that calls the exit and awaits
a promise that never settles does not (TypeScript 6.0.3).

**Why:** a process that carries on after an unknown failure is in an unknown state. A service
whose alarm matched a log line called `process.exit(1)` straight after it. A child writing 1 MiB
and a last line to a pipe its parent read 500 ms later delivered 0 bytes over Node's own pipe (a
socket pair) and 65,536 over a shell pipe; flushed first, all of it (Node 24.22.0 and 26.13.0). The
first fix flushed each exit on its own: a stop's `leave(0)` with output queued, then a crash's
`leave(1)` 1 ms later, exited 0 in every run; through one exit point, 1.

**Enforced by:** Engineer — the handlers, installed once at startup, with a test that each fires:
a rejected promise, an emitter's unhandled `'error'` and a timer's throw, each run in a child
process whose output is checked for the handler's text and for no part of the error's message.
For the exit point, a test at each entry point, not only of the helper: a module preloaded with
`--import` writes about 1 MiB of log lines on a signal, the child's stdout is paused, the stop or
a crash is triggered, and the exit code and last line are asserted. A 60 KiB fill let a
regression survive.

### ER-10 (MUST) Converting to `Result`s audits every abort and every count of failures.
Where a `throw` used to end a run, a returned failure does not: check every `throwIfAborted`, and
every caller of a function that threw on abort, so a run cut short is never carried into the next
stage or marked done. A subprocess API may report an abort as an ordinary exit rather than an
error: Node's `child_process` reports `signal: "SIGTERM"` with a null code, and shells and Deno
report exit code 143. Check the abort signal itself, or a timeout reads as a failed command.

A count of failures kept in a `catch` counts nothing once failures are returned. A run's failure
count and exit status are derived from each item's outcome, a closed union matched exhaustively
(LN-3), in which done is one variant and never the default, so an outcome added later cannot fall
into it.

**Why:** every step of the conversion changed production behaviour somewhere; aborts were where it
was least visible. A batch tool that counted only throws as failed would have printed "0 failed"
and exited 0 through an upstream outage: each of its 50 items ended on an error value, and nothing
threw.

**Enforced by:** Administer, in the conversion's review; a test per abort path. Missing Engineer
control: a test that fires the abort signal at each stage of a run in turn and asserts the run is
never carried into the next stage or marked done, and one that makes every call of each port
return an error in turn and asserts the run exits non-zero with every item counted as failed.

**Prior art:** STPA's unsafe control actions (Nancy Leveson): an action stopped too soon, or
carried on after it should have stopped.

### ER-11 (MUST) A status shown to a person is computed from the state it names, and one that cannot change is not shown. (PROPOSED)
A badge, a dot or a line that says `Live`, `Synced`, `Connected` or `Verified` reads the state it
names each time it renders, and has a form for every other value of that state, so a failure shows
(ER-6). It says so in text, not by colour or motion alone. A status with no other value, such as
`Active` on a profile only its signed-in owner can see, tells nobody anything: leave it out. Motion
means work in flight: an animation that says "in progress" is bound to that work and ends when the
work does, whether it succeeded or failed.

**Why:** agent-written interfaces show status as decoration. One pulsed a green `Active` badge on
a profile that is active whenever it can be seen; others carried `Live`, `Synced` and `Verified`
on pages with nothing behind them. A constant status cannot say it has stopped being true, which is
the moment a person needs it: a `Synced` label that stays when a sync fails turns a failure into
success on screen.

**Enforced by:** Administer, in review. Missing Engineer controls: a component test per status
that drives its state through every value and asserts the text follows, so that a status pinned to
one value fails it (TS-5); and a lint rule that allows a pulsing or spinning animation class only
inside the one component that takes the state it shows.

**Prior art:** WCAG 2.2 success criterion 1.4.1, Use of Color: information carried by colour is
also carried another way.

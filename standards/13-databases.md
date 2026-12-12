# 13 Databases

For a service that owns a database. Examples are Postgres; the principles carry. A service that
reads someone else's database goes through that service's API instead, where one exists.

### DB-1 (MUST) Declare the collation when the database is created, in every environment.
For Postgres 17 and later: `--locale-provider=builtin --builtin-locale=C.UTF-8 --encoding=UTF8` in
the init arguments, in development and production alike.

**Why:** otherwise the image's C library decides how text sorts and compares — byte order under
musl, linguistic under glibc — and a change of that library under existing indexes silently
corrupts their order. Postgres warns only after the fact, and only where the library reports a
collation version (glibc does; musl does not). Once there are rows, changing it is a data
migration.

**Enforced by:** Engineer — a contract test reads every compose file.

### DB-2 (SHOULD) A database image the repository builds has a name of its own.
`image: <service>-db:<version>-dev` beside the `build:`, never an upstream name such as
`postgres:18`.

**Why:** a build under an upstream name retags that image in the local Docker, and every other
project on the machine that asks for it gets this build.

**Enforced by:** Administer. Missing Engineer control: a contract test refusing an upstream tag on
a built service.

### DB-3 (SHOULD) Every surrogate key has one width, and a catalog test says so.
One width for every key in the schema, so a key's type in the code does not depend on which table
issued it: the common Node drivers hand back `int8` as a string and `int4` as a number. Choose
`integer` for every key unless some table will exhaust it; if one will, every key is `bigint`, ids
are opaque branded strings in the code (BD-4), and nothing else in the schema is `bigint`. A single
sequence shared by every table is also worth having: an id then never names two rows in different
tables, so one passed to the wrong table finds nothing rather than the wrong row. The test
enumerates every table from the catalog, partitioned ones included, and asserts each key's width
and default.
The same test refuses a column of the key's type, or named as a reference (`*_id`), that is neither
its table's own key nor a column of a foreign key: such a column passes the width check and is
invisible to every check that reads the catalog's constraints, a tenancy check among them.

**Why:** a `Number()` that hid an `int8`/`int4` split for months is where the coercion rules (BD-2)
came from. In another schema, a `*_id` column with no foreign key passed the width check and
escaped every tenancy check that read `pg_constraint`: a reference across tenants waiting to
happen.

**Enforced by:** Engineer — the catalog test.

### DB-4 (MUST) Migrations are numbered, checksummed and never edited once applied; they run under an advisory lock, and they are additive.
Additive, so the previous image runs against the new schema and a release can roll back (DE-4). One
that drops or renames says so in its commit, and its release is preceded by a backup. Additive is
not enough when a release changes what an existing column holds: its commit says what the previous
image would do with the rows the new one wrote.

The previous image's files stop at its own migrations, so the migrator tells a newer image's rows
from a removed file by number. Ledger rows numbered above its newest file belong to a newer image:
it starts, applies nothing, and names them. A number at or below its newest file with no file is a
removed migration, and it refuses. A migrator that refuses every row it has no file for makes every
rollback fail to start, which is the case additivity exists for.

A migration and its ledger row commit together, in one transaction the migrator opens. A file
that ends or opens a transaction itself (`commit`, `rollback`, `end`, `abort`, `begin`,
`start transaction`, `savepoint`, outside a function body) is refused before it runs: one that
commits halfway leaves its first part applied and no ledger row, so every later boot fails on
"already exists". Before writing the row, the migrator checks its transaction is still open (a
`SAVEPOINT` fails outside one) and stops if not, rather than catching that and writing the row
anyway. A test that a failing migration leaves nothing proves little: Postgres runs a
multi-statement query sent without parameters as one implicit transaction, so it passes with the
migrator's `BEGIN` removed. The test that does is a migration that installs a trigger refusing its
own ledger row.

A transaction holds every lock it takes until it ends, so one file never takes row locks across a
table and then a table lock: one file per lock profile. A backfill (an `update` of every row) is a
file of its own; `add constraint ... not valid`, which holds an `ACCESS EXCLUSIVE` lock only
briefly, another; `validate constraint`, under `SHARE UPDATE EXCLUSIVE`, which lets writes go on,
another; a concurrent index its own (DB-5). A backfill fires each row trigger once per row, a
change feed's among them. A column whose default is volatile (a sequence, a clock, a random value)
is added bare and given its default by `alter column ... set default`, which only new rows take:
`add column` with a volatile default rewrites every row under `ACCESS EXCLUSIVE`, where a constant
default changes only the catalog.

(PROPOSED) A running service never holds the credential of the role that owns its tables.
Migrations run before the services start, in a step that alone holds it: the services' own image
run with the migrate command, as a compose service the others wait on with
`condition: service_completed_successfully`, or a job before each deploy. One image for both means
the step cannot migrate from another tree than the services run. Each service checks at boot, as
its own role, that the ledger holds every migration it has a file for with the same checksum, and
refuses to start on one missing, one changed, or a ledger it cannot read; a newer image's rows
pass, as they do for the migrator. The check and the migrator share one planning function, so
the rule for a newer image's rows is written once, and the rollback test runs against both. A
migration grants the services' role `select` on the ledger and nothing more on it.

A test database that outlives a run belongs to the newest tree that migrated it. The test harness,
unlike the production migrator, refuses a database whose ledger holds a migration the tree has no
file for, since schema tests would then judge another tree's schema; a ship that moves the tree
back to an older commit, such as an aborted merge, resets the database first.

**Why:** an edited migration makes two databases that claim the same version differ; a destructive
one turns a failed release's rollback into an outage. A changed meaning fails without an error: one
migration only added columns, but changed what an existing column held, and the previous image
would have rendered the new rows wrongly and logged nothing. A file that backfilled a column and
then added `not null ... not valid` deadlocked (40P01) on Postgres 18.6 with a transaction of the
previous release that had read the table and then waited on a backfilled row. Which side died
depended on whose wait began first: in one run the old release's update, in the other the
migration, which took all 1,000 backfilled rows with it. A migrator that retries only a lock
timeout (55P03) does not retry that, and one that bounds the table lock by `lock_timeout` repeats
the whole backfill at each retry, blocking writes each time. Adding a column with a default
built from `nextval` gave a table of 100,000 rows a new file, a rewrite; a constant default, or
the column added bare and its default set after, left the file as it was.
A service that migrated at boot held its tables' owner's credential for its whole life, though it
used it for seconds; on Postgres 18.6 that owner can lift `force row level security` or disable it,
disable an audit trigger and grant on the table, where the services' role is refused. Migrating as
the owner and then switching roles leaves the credential in the process's environment or secret
file, where a compromise reads it. The gain is only the distance between where the step runs and
where the services run: a step reading the same environment file as the services gains nothing.

**Enforced by:** Engineer for the checksum and order: the migrator refuses a changed or misplaced
file, and each service's boot check refuses a schema missing one of its migrations. Administer
for additivity and for the owner's credential. Missing Engineer controls: a check that refuses a
migration holding `drop`, `rename` or a column type change unless its file carries an explicit
marker naming the backup; and a contract test that reads every compose file and refuses the
owner's credential in any service but the migrate step.

The check for destructive migrations reads the SQL with the database's own parser, never with
patterns. For Postgres that is libpg-query, with a test that its major version is the server's. A
hand-written scanner took six rounds of fixes in one project, each found by another way past it: an
apostrophe in a comment opened a "string" that swallowed a `drop`; block comments nest; a `--`
comment also ends at a lone `\r`; two literals with a line end between them are one; a dollar tag
may hold letters past ASCII. The parser has its own edges:
- a `do` block's or a function's body is a string in the tree, parsed again as plpgsql and then
  statement by statement (a nested `do` or a `call` comes back as `PLpgSQL_stmt_call`); a statement
  built at run time and run by `EXECUTE` stays invisible, so the check refuses one or flags it;
- a scanner token says only that a word is a keyword, even where the statement uses it as a name
  (`create table rename (drop int)`), so the check walks the tree, not the tokens;
- locations are UTF-8 byte offsets, so a slice of the JavaScript string misplaces every statement
  after a letter past ASCII;
- the backup marker is taken from a comment between statements, never by a pattern over the file:
  a marker-shaped line inside a dollar-quoted body, a string or a block comment matches one.

**Prior art:** expand/contract ("parallel change") migrations; libpg_query, which builds
Postgres's own parser as a library; least privilege (Saltzer and Schroeder, 1975), for the step
that alone holds the owner's credential.

### DB-5 (MUST) Migrations are plain SQL files, one per migration, never SQL held in TypeScript.
`db/migrations/NNN-description.sql`, applied in name order, each in its own transaction with its
record, recorded by file name and checksum. The migrator refuses a misnamed file, two files sharing
a number, and an applied file now missing at or below the image's highest number. An applied file
numbered above the image's highest belongs to a newer release and is left alone: that is the
previous image starting after a rollback, which must succeed.

One exception, for an index built without blocking writes. (PROPOSED) A file whose only statement
is `create index concurrently` runs outside a transaction, since Postgres refuses that statement
inside one; a file holding it beside any other statement is refused. The migrator takes over what
the transaction gave:
- **A failed build leaves an index behind.** A cancelled `create index concurrently` leaves an
  INVALID index, and a retry with `if not exists` skips it as present. Before building, drop
  (`drop index concurrently`) an invalid index of that name that no session is still building.
- **Ask who is building with `not exists`.** `pg_stat_progress_create_index` shows another role's
  build with a null `index_relid`, so `indexrelid not in (select index_relid ...)` matches no index
  at all, and `not exists` is needed.
- **Bound it by `statement_timeout`, not `lock_timeout`.** The build waits for every older
  transaction to end, and a `lock_timeout` cancels that wait and leaves the invalid index. Set
  `lock_timeout` to 0 under a `statement_timeout` for the build, and set both again before each
  later step, since they outlive the statement on that connection.
- **Record only a valid index.** Write the file's record after the build, and only once
  `pg_index.indisvalid` is true for it; a crash between the two reruns the file, which then finds
  the valid index and records it.

**Why:** a migration is read by people and tools other than the service — `psql` during an
incident, a reviewer reading the diff as SQL — and in a TypeScript string it serves none of them. A
plain `create index` holds a lock that blocks every write to the table until the build ends, which
on a large table is an outage, so the exception exists. Each of its traps was reproduced on
Postgres 18.6: a build under `lock_timeout` cancelled while an older transaction ran left an
INVALID index that `if not exists` then skipped, and, run as another role while a build was in
progress, the `not in` form matched none of 164 indexes where `not exists` matched all of them.

**Enforced by:** Engineer — the migrator, with a test per refusal. Testing the transaction: a
failing multi-statement migration leaves nothing behind even without one (Postgres runs a
multi-statement simple query as one implicit transaction), so test what the explicit transaction
adds — that a file and its record commit together — with a migration that makes its own record
unwritable. For the exception, a test cancels a build and asserts the next run drops the invalid
index, builds it and records it, and one asserts a file with any other statement beside the build
is refused.

### DB-6 (SHOULD) A cursor clients resume from is issued in commit order.
A sequence hands out values before the transaction commits, so two writers can commit in the
opposite order to their ids, and a reader resuming from `id > cursor` never sees the one that
committed late. Either serialize the writes that take such ids, and state the assumption where
they are written, or issue the cursor in transaction order (PROPOSED):
- each row records `pg_current_xact_id()` (a column default, or a trigger after the write);
- a reader takes only rows whose transaction is below the horizon,
  `xact < pg_snapshot_xmin(pg_current_snapshot())`, ordered by `(xact, id)`, and its cursor is
  that pair.

Every transaction below the horizon has ended, and a row not yet visible belongs to one at or above
it, so nothing can appear behind a cursor already handed out. The horizon is the whole server's:
one long transaction in any database, or a prepared transaction left behind, holds back every
reader until it ends. Keep `max_prepared_transactions` at 0, its default, and bound transaction
length (`idle_in_transaction_session_timeout`). A test that takes a starting cursor first waits
until its own earlier writes are below the horizon, since other tests' transactions hold it too.

The horizon a cursor is built from is read in the same snapshot as the rows, or before them and
then used to filter them; never in a later statement. A `volatile` function, Postgres's default,
takes a new snapshot for each statement under read committed, so a transaction that commits
between the read of the rows and the read of the horizon is missing from the rows yet already
below the cursor. A `stable` function's statements share one snapshot, and one that relies on
this says so where it is declared.

**Why:** the reader cannot tell a missed row from a row that does not exist. On Postgres 18.6, with
writer A inserting first and committing three seconds after writer B, a read by id showed only B
while A was open, so a reader resuming after B's id would never see A. The horizon read showed
nothing until both had ended, then A and B in transaction order. A transaction prepared in another
database held that read at no rows until it was committed. One project's feed test, which took its
starting cursor without waiting, failed one run in three. A writer that committed during a
volatile function, after it read the rows and before it read the horizon, was not returned and sat
below the cursor; declared `stable`, or reading the horizon first, the same function kept it.

**Enforced by:** Engineer, for the transaction-order cursor — a test on two connections in which
the first writer takes its transaction id first and commits last: a reader between the two commits
sees neither row, and after both sees both, in order. Administer for serialized writers. Missing
Engineer control for them: the same test. Missing Engineer control for the snapshot: a catalog
test that refuses a `volatile` function whose body reads the horizon, unless it does so in its
first statement. A test that commits between two statements of one call needs a pause placed
there, so the catalog test is the practical one.

**Prior art:** Postgres's snapshot information functions (`pg_current_snapshot`,
`pg_snapshot_xmin`, `pg_current_xact_id`).

### DB-7 (SHOULD) A page cursor carries the values its list is ordered by, not only the last row's id. (PROPOSED)
A cursor for a list ordered by a column that can change holds that column's value with the id,
and the next page is the rows after that pair: `where (updated_at, id) < ($at, $id)`, with an index
on `(updated_at, id)` in the same order. Read one row more than the page, so `next` is absent
exactly when nothing follows. Encode a timestamp as whole microseconds since the epoch:
`extract(epoch from ts)` is `numeric`, and `timestamptz 'epoch' + n * interval '1 microsecond'`
gives the same value back only while `n` is below 2^53, about the year 2255, since the
multiplication goes through `double precision`. A test changes the cursor's row between pages, in
each order the list offers.

**Why:** a cursor of only the last row's id, whose sort value was read again on the next request,
drifted as soon as that row changed. Newest first, editing the last row shown made the next page
repeat everything before it; oldest first, it ended the list early; a deleted cursor row ended it
silently. A review found it; no example-based test had. Reading exactly a page also offered an
empty page after every full last one.

**Enforced by:** Engineer — the test that edits the cursor's row between pages, mutation-tested by
widening `<` to `<=` and reading one row fewer (TS-5).

**Prior art:** key-set pagination ("seek method"), and Postgres's row-value comparison, which an
index on the same columns serves: on Postgres 18.6, `(updated_at, id) < (...)` ordered by both
descending ran as an index-only scan.

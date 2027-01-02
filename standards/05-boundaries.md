# 05 Boundaries

TypeScript's types disappear at run time. A value that crosses in from outside — a request body, a
database row, an environment variable, a file, a queue message, an SDK's response — has no type
until something has checked it. Casting it is lying to the compiler about it.

### BD-1 (MUST) Read outside data as `unknown`, and parse it once, where it enters, into a declared type.
- **One parse, at the boundary.** Nothing unsound downstream. A value that does not fit is refused
  loudly: `Number("eight")` is `NaN`, and `NaN` fails differently at every use.
- **A number read from text matches a pattern before it is converted.** `Number("")`,
  `Number(" ")` and `Number(null)` are 0, not `NaN`, and `Number("0x10")` is 16 (Node 26.13.0),
  so "`NaN` fails every comparison" guards no bound: a blank size read as 0 passed `<= 15`. Match
  the whole text first (`/^-?\d+$/`), and give a sentinel (-1 for "unbounded") its own named
  variant, not a number the bound compares.
- **A host name is lower-cased where it is parsed, whatever the scheme.** `new URL()` lower-cases
  the host only for the WHATWG special schemes (http, https, ws, wss, ftp, file); a `mysql://` or
  `postgres://` host is opaque and keeps its case (Node 24.22.0 and 26.13.0). A check that a
  database host equals its certificate's name, or is on a list, then differs by case alone: it
  refuses a valid host, or lets a blocked one through.
- **Into a declared type**, not field by field out of a `Record`. Where the source declares the
  type — a client's response type, the owning service's contract — parse into that type, so one
  definition serves every consumer, and use the owner's decoder where it ships one.
- **Parse only what you read.** A whole-record schema lets a change in a member nobody reads (a new
  enumeration value, a new timestamp format) stall every read. Cut the schema to the members the
  code uses. The exception is the read half of an update that replaces the whole record: decode the
  whole contract, or a member the cut schema skipped is written back empty. Stalling on a contract
  change is the safer failure there.
- **Ignore unknown extra members; refuse a missing member, a wrong type and an unknown enumeration
  value.** An added field should break nobody. A new enumeration value should arrive as a code
  change, because callers switch on it exhaustively. A schema whose members are all optional
  accepts any object, so it also requires the record itself: decode the envelope the answer comes
  in, and refuse one without the record, or with a record under a key other than the one asked for.
  `response.items ?? []` skips that refusal: a list that is missing or null reads as "found
  nothing", and a decision that writes on nothing then writes. Only a present, empty list means
  none, and a null element in a list is refused like a missing member.
- **A client that outlives its server's deploy reads an unknown enumeration value as a variant.**
  (PROPOSED) A browser tab stays open across deploys, and a mobile app is updated when its user
  chooses, so neither can take a new value "as a code change" before the server sends it. Its
  parser maps a value it does not know to an explicit `{ kind: "unknown"; raw: string }` variant,
  which callers handle exhaustively like any other (LN-3), typically as a neutral "unknown" state;
  refusing the record would break every open client on the deploy that adds the value. This is
  SV-23's expand and contract seen from a client that cannot be deployed: the variant is the expand
  step it ships in advance. Clients deployed with their server still refuse.
- **A dependency's flag is parsed into named variants.** For a boolean that arrives from a library
  or a service, list every way it can be false, and turn it, with whatever else the answer says,
  into a union with one variant for each case the caller treats differently. A renderer's
  `complete: false` meant "the file is damaged, or something was left out"; the caller read it as
  "damaged", and would have refused sound files. Variants for whole, damaged and left out removed
  the misreading (Eliminate).
- **Bound the depth of anything walked by recursion.** `JSON.parse` does not recurse, so it accepts
  a body nested 100,000 deep; a hand-written decoder, copier or brand parse function that then
  recurses overflows the stack at about 5,000 levels (Deno 2.9), and the `RangeError` escapes a
  function that promises a `Result`. Walk without recursion, or refuse past a depth well above any
  real record (64) as a value naming the path, and test with a body deeper than the bound. A schema
  library walks only as deep as its schema, unless the schema is itself recursive.
- **Text bound for a store is refused by what the store refuses, with the same character classes.**
  A JavaScript string holds U+0000, which Postgres `text` cannot (22021); and U+0085 survives
  `trim()` and matches JavaScript's `\S`, while Postgres's `[[:space:]]` under the builtin
  `C.UTF-8` provider counts it as space, so a "not blank" check in the parser passes what the
  database's CHECK refuses, and the request answers 500. Where both sides judge a class, name it
  explicitly on both (`/[^\s\u0085]/u`), and test the boundary characters against both. Do not
  over-correct: refusing all of `\p{Cf}` refuses U+200C and U+200D, which Persian and Indic scripts
  and emoji sequences need. Refuse `\p{Cc}`, `\p{Zl}`, `\p{Zp}` and the characters that hide or
  reorder text (U+200B, U+2060, U+FEFF, U+202A to U+202E, U+2066 to U+2069).
- **Keep decimals exact.** Money and other decimals are parsed from text, never through a float.
- **Refuse only what no valid record could hold.** A parser of what the owner's own system returns
  refuses only what its column types or constraints rule out. One that refused a blank value the
  database actually held would have made every snapshot fail. A shape the data *should* have
  belongs in a database constraint, not in a consumer's parser.

The boundaries: database rows; `JSON.parse` (through ER-4's wrapper, which takes a schema);
environment and configuration (SV-1); HTTP and SDK responses, parsed in the adapter; files, queue
messages and command-line arguments.

**Why:** a mistyped configuration constant once silently skipped every record a service was meant
to process; a cast had told the compiler it was fine. A decoder that skipped missing members was
handed an answer of the shape `{ "<Type>": record }` and decoded it as an empty record; its test
fixtures were the bare record, so the tests passed, and that empty record was the read half of a
full-replace write. Review caught it from the other service's README.
A record copier in an HTTP client overflowed the stack on `{"x":[[[…]]]}` nested 5,000 deep, a
throw its caller's adapter did not expect; review found it.

**Enforced by:** Engineer — LN-2 bans `as` and `any`, so the only way to get a typed value from
outside is through a schema.

**Prior art:** "Parse, don't validate" (Alexis King, 2019). HAZOP's guide words (no, more, less,
part of, other than, reverse) make a checklist for reviewing a parser: what does it do with each?

**Example:** [`src/adapters/builtins.ts`](../examples/src/adapters/builtins.ts).

### BD-2 (MUST) Every coercion a change adds is a finding until justified.
`as`, `as unknown as`, `any`, non-null `!`, `Number(`, `String(`, `Boolean(`, `parseInt`,
`parseFloat`, `!!`, unary `+`, `@ts-ignore`, a SQL `cast(` or `::` over caller input, `JSON.parse(`
whose result is not received as `unknown`, `Object.assign(` on a typed value (its type is `T & U`,
so a plain number passes as a branded key), and a user-defined type predicate (`x is T`) or
assertion function (`asserts x is T`), which the compiler takes on trust exactly as it takes a
cast, and which lint does not see. Each gets two questions. Is it justified: the source type, why
it is not already the target, what happens to a value that does not convert? And is it in the right
place: a coercion compensating for a type the code could have had is a defect — fix the type, the
reader or the query. Survivors carry one line of justification.

**Why:** on the first pass over one codebase, 21 of 54 coercions were removable, and four hid real
bugs. Five plain-number keys survived a branding conversion inside `Object.assign`.

**Enforced by:** Engineer for `as`, `as unknown as`, `any`, `!` and `@ts-ignore` (LN-2), and for
`!!` (LN-5). For what lint cannot judge (`Number(`, `String(`, `parseInt`, unary `+`, SQL casts,
`Object.assign`), Engineer for the enumeration — a script lists every hit on the lines a change
adds — and Administer for the judgement, in review (SH-3). To inventory a whole codebase rather
than one change, diff against git's empty tree (`git hash-object -t tree /dev/null` prints its id),
so every line counts as added. No practical Engineer control for the judgement: whether a coercion
is justified needs the meaning of the source type and the intent of the code.

**Example:** [`tools/coercions.ts`](../examples/tools/coercions.ts).

### BD-3 (MUST NOT) Use `as unknown as`. Make the honest type and delete the cast.

**Why:** it is always the compiler saying the two types share nothing. There is no legitimate one.

**Enforced by:** Engineer — LN-2.

### BD-4 (MUST) A 64-bit integer is never a `number`.
`int8`/`bigint` columns, and 64-bit ids from any API, are `bigint`, or a branded string where the
value is an identifier and arithmetic means nothing.

**Why:** `number` is exact only to 2^53. The common Node Postgres drivers (node-postgres,
postgres.js) hand `int8` back as a string precisely because of this, and a `Number()` around it
once rounded an id to a different record.

**Enforced by:** Engineer — the row schema (BD-1) types the column; DB-3 keeps key widths uniform.

### BD-5 (SHOULD) Identifiers are branded types, minted only by a parse function.

    type OrderId = string & { readonly __brand: "OrderId" };

- **Each brand has one parse function that validates**, returning a `Result` (ER-1), and it is the
  only way to mint one; its single `as` is the one cast the boundary allows (exempted by file,
  LN-2). Refused input is an expected failure, not a bug, so the parse function never throws. Its
  error names the member and the kind of refusal, never the value.
- **The owner of a system owns its brands.** A key from another system is that system's branded
  type, exported by the client every consumer uses, and no consumer declares its own. A consumer's
  copy either silently matches the owner's (a string-literal brand with the same literal is the
  same type) or refuses it (a different literal, or a `unique symbol` brand); in both cases two
  definitions drift, and in the second a key from the client cannot be passed where the consumer's
  type is expected. Brands from different owners can be combined freely, because each names its own
  literal.
- **The client brands its own requests and responses**, so a key read from the remote system
  arrives branded and a key sent must be one. Make a key argument non-nullable where the remote
  system requires a key: a nullable one lets `fetch(parseOrderId(x))` compile and send a request
  for "no key", which one vendor's API read as key 0 — and billed.
- **Check the JSON type before minting.** A numeric key must be a JSON number when it reaches the
  parse function: a parse function that also accepts text would read the string `"7"` as key 7,
  hiding a sender that changed its format.
- **One key, two wire forms, one brand.** An owner whose GraphQL API sends a key as an `ID` string
  and whose REST API sends the same key as a number has one brand for it, with one runtime form
  (BD-4 decides which), and one parse function per wire form: the REST one accepts only a JSON
  number, the GraphQL one only a string of digits, and the one whose form differs converts. Each is
  strict about its own form, so neither hides a sender that changed format. Two brands for one key
  force a conversion at every crossing, and an unbranded `id: string` beside `id: number` lets
  either be passed for the other. Keys of adjacent kinds that share a form (a membership's key and
  its user's key) are separate brands for the same reason.
- **Choose, then mint.** When choosing among candidates (the latest, the largest), choose among the
  raw values and mint the one chosen: filtering non-keys first silently promotes the next one.
- **Report a present value that parses to null**, by member name. Otherwise a key that used to fail
  loudly becomes a quiet "none" that every later step skips.
- **One parameter per kind of key.** `key: CustomerId | OrderId` beside an argument saying which
  defeats the brand; split the function.
- A member whose kind depends on context stays unbranded until its owner classifies it.

**Why:** ids that are all `number` or all `string` can be passed for one another and still compile.
An order key passed where a customer key belongs compiled in every repository that handled both,
and on a write that is a real change to the wrong record. Where every query carries a tenant id,
mixing ids up is a permission defect.

**Enforced by:** Engineer — the compiler refuses one brand where another belongs; a type-level test
proves it does. Administer that a consumer uses the owner's brand rather than its own. Missing
Engineer control: `no-restricted-syntax` refusing a type with a `__brand` member outside the
project's own brand module, so another system's brand can only be imported.

**Prior art:** newtypes (Haskell, Rust); value objects and "primitive obsession" (Domain-Driven
Design); "make illegal states unrepresentable" (Yaron Minsky); branded types are the common
TypeScript idiom for them.

**Example:** [`src/ids.ts`](../examples/src/ids.ts),
[`test/fixtures/types/`](../examples/test/fixtures/types/).

### BD-6 (MUST) Know the time zone of every timestamp that comes from outside.
A zone-less wall-clock timestamp from another system is kept as text in a branded type, parsed only
with that system's declared zone, never the host's, and never pushed through `Date` or
`toISOString()` on the assumption it is UTC. Instants this program records about itself are real
UTC. Where a source is not uniform — two writers, one in local time and one in UTC — measure before
assuming either.

**Why:** converting a wall-clock value shifts it by the host's offset; a birth date gains a time of
day and, across a zone, moves to another day. One shared database turned out to hold the same
column in two zones depending on which process last wrote the row.

**Enforced by:** Administer: a string brand does not keep text out of `Date`, since `new
Date(branded)` still compiles. Missing Engineer control: `no-restricted-syntax` refusing `new
Date(...)` with an argument and `Date.parse` outside one time module, which takes the zone
explicitly.

### BD-7 (SHOULD) Take the "is this a JSON object" test from one shared helper.
`isRecord(value): value is Record<string, unknown>`, refusing arrays and `null`, defined once and
imported, not reimplemented per file.

**Why:** each private copy is another chance to forget `null` or arrays.

**Enforced by:** Administer. A schema library (see the open questions) makes it mostly unnecessary.
Missing Engineer control: `no-restricted-syntax` refusing `typeof x === "object"` outside the
helper's module.

**Example:** [`src/records.ts`](../examples/src/records.ts).

### BD-8 (SHOULD) A contract says exactly what its owner sends, and a contract that lies is fixed at the owner. (PROPOSED)
- **Nullable means it can be null.** A schema that declares a member nullable or optional when the
  owner never omits it is a defect at the owner, fixed there. A consumer's guard against a value
  the owner cannot send is an ER-7 default: delete it once the owner's schema is right.
- **Responses are described apart from requests.** A member optional on input (a default, a
  server-assigned key) is not thereby optional on output; generate the two schemas separately.
- **The shape is the declared one.** An owner whose serializer rewrites a declared list into a
  keyed object, or answers "none" with a record of defaults, is sending a different contract from
  the one it publishes.

**Why:** BD-1 parses into the owner's type and assumes that type is right. Where it was not, every
consumer paid separately:
- **Wrong nullability.** On a large frontend, turning on `strictNullChecks` added 362
  `restrict-template-expressions` errors (AD-3). Most were values the generated types called
  nullable that the backend never sent as null. Each was answered in the frontend with a guard, a
  fallback, a filter or a `String()` coercion.
- **A wrong shape.** A legacy renderer rewrote nested lists of keyed records into keyed objects,
  so a member every consumer read as an array arrived as `{ "65": {...} }`. `Array.isArray(x) ? x :
  []` guards turned it into an empty list. The bug was fixed, regressed and fixed again before the
  renderer was found to be the cause.
- **A fake record.** A serializer handed a missing object answered with a record of field
  defaults, not `null`, so a consumer's `!== null` test passed and rendered an empty link.

**Enforced by:** Engineer — a test on the owner's side serializes real rows, the empty case
included, and validates each answer against the published response schema, strictly: no extra
nullability, no missing member (TS-7). Administer — the review that a nullable member can actually
be null. Missing Engineer control: a test that compares each response member's nullability with the
nullability of the column it is read from. Higher, where possible: the schema is generated from the
same declarations the serializer uses, so the two cannot disagree.

**Prior art:** design by contract (Bertrand Meyer): a postcondition is the supplier's obligation,
and a client that re-checks it is working around a broken supplier.

### BD-9 (SHOULD) A value that grants permission is checked by identity at every use, never by its type. (PROPOSED)
A brand (BD-5) says what a value is; it cannot say who made it. Where holding a value is what
permits an act (to write, to send), the type proves nothing at run time:
- a spread with another key, `{ ...grant, to: other }`, still has the brand's type;
- `Object.assign(grant, ...)` changes an issued value in place;
- a cast mints one anywhere.

Better first: the module that decides performs the act itself, and no permission value exists
(Eliminate). Where one must be handed on, it is minted frozen by one module, and every use checks
that it is one of the values that module issued: a class with a private field, checked with
`#issued in value` (a copy has no private field), or a module-private `WeakSet` of the minted
objects. A test shows a spread copy and a cast object are refused, and an issued one accepted.

**Why:** an adopter's brand meant "a value this module issued", and review found that each of the
three paths above produced a value the type accepted. Checked on TypeScript 6.0.3 and Node
26.13.0: the spread copy compiles as the branded type, assigning to a frozen value throws in strict
code, and `#issued in` is false for a spread copy and for `Object.assign({}, grant)`.

**Enforced by:** Engineer — the identity check at each use, and the test that refuses a copy.
Administer that a permission is minted this way at all. No practical Engineer control: nothing in a
type marks it as a permission, so lint cannot tell a capability's brand from an identifier's.

**Prior art:** the object-capability model (Mark S. Miller, *Robust Composition*, 2006), where
authority is an unforgeable reference; ECMAScript's ergonomic brand checks (`#x in obj`, ES2022).

### BD-10 (SHOULD) A parser of untrusted input bounds the work and memory one input can cost, and checks each bound before spending. (PROPOSED)
Work is counted in units roughly proportional to time and charged before the work it pays for,
against a hard limit; a parse that fails still reports what it spent, so work done before a late
refusal is charged, and one class of test input is large and ends in an error. Every size that
decides an allocation is checked against a limit first, and sized by what the caller asked for (a
scaled-down image, a page of rows), not by what the input claims. A test feeds each costly class of
input and requires its cost per unit to stay within a fixed factor of an ordinary input's (one
project uses 16), so the unit keeps meaning time as code changes. Compare with an ordinary input,
not the cheapest per unit: a class charged more than it costs is harmless and would fail the test,
while one charged too little is the danger. Time it in an optimised build. For each class, remove
the charge it is there to hold and see the test fail (TS-5): the input can spend its allowance, or
its time, on something that comes before the code it was written for, and the test then passes
without having run that code. The charge removed must not move the ordinary input's cost too, or
the ratio hides it.

Beside the timing test, test each charge exactly: count the work for n operations and for n and k
more, and judge the difference, never a total. The subtraction takes the setup out, and no clock is
involved. In the timing test, keep a class's setup a small part of its allowance, so that the
operation it is named for spends the rest.

Every function that returns an amount of work, and every constant that prices some, has such an
exact test, at the edges of its input as well as in the middle. The number expected is worked out
by hand from the steps the code takes, never copied from what the program printed. Where the two
differ, the reason is found before either is changed.

A test that an input is refused for what one charge adds sets the limit between two sums: below all
the charges together, and at or above all but the one it tests. A limit far below both is reached
without that charge, and the test passes with it gone.

The charge sits in the function that does the work, not in its caller, so that work which moves
takes its charge along. The test of cost per unit also runs over the fuzz targets' saved inputs,
those that end in an error included.

Better still, the function that hands out stored data counts it as read (Eliminate). No caller can
then forget the charge, and one that needs less asks for a smaller part. The limit may be checked
only now and then, so the largest single item must be small beside it.

What an input can say once and have read many times is charged at each reading, not only where it
is said: a dash pattern set on a group is read again for every line in it.

The price of a step that looks something up grows with the size of the table it looks in. The same
step is slower in a table too large for the processor's cache, so a fixed price that fits a small
table is too low for the largest one an input can ask for. The costly class for the test is that
largest table, read all over.

On a machine that other work shares, count instructions instead of time (Substitute): run the
decode once and eleven times under Valgrind's Callgrind, and a tenth of the difference is the cost
of one, with startup taken out. Keep a timed reading for a quiet host, since a count sees neither a
wait for memory nor what threads gain.

A product of sizes hides a side of 0: a grid 0 wide and four billion high has no cells, passes any
limit on its area, and is still looped over row by row. Count each side as at least 1, and charge
a working buffer by its own size, not the output's. What one part of an input leaves in memory for
later parts is charged too: one function stores it, and counts it before storing.

Bound what an input becomes, not what it takes in the file. Look for two shapes: a copy made for
each entry of an index the input wrote, since many entries can name one long item, and a list of
values that are each far larger than the bytes they were read from.

Where items can nest, a limit on each bounds nothing, since every level can hold one. All that is
held at once shares one total, and each item gives its share back however it ends, by an error too.

A promise about memory ("no more than N bytes a pixel") has a test of its own: decode in a child
process whose address space is capped (`ulimit -v`) at what an idle child needs plus what is
promised, and require success. A planted bug that holds everything in memory must make it fail.

Every limit a caller can set has a test through the public interface, one input just within it and
one just past, with every other limit out of the way. A limit that is accepted and never read is
worse than none, since the caller counts on it.

A meter counts only the work of the code that holds it. Where a metered library calls back into the
product (to find a font, load a resource, resolve a name), the work done in the callback has a
bound of its own, over the whole input and not only per call, and a class of input that calls it as
often as it can.

Starting a thread is work too, and a meter that counts bytes or pixels does not see it. The number
started depends on how many threads were asked for, never on how many items the input claims: start
that many once, and hand them the items. The test of cost per unit also runs the threaded entry
point, by the wall clock, since a thread's own running time leaves out the others.

The same arithmetic can cost more on some values. A floating-point value fed back into itself (an
echo, a running average) decays after the input falls silent into subnormal numbers, the ones
nearest to 0, which many processors handle slowly. It can stay there for good, and a meter that
counts steps sees nothing. Set a value too small to matter to 0, and test that the state is exactly
0 some time after the input ends: that test needs no clock.

A parser that asks its caller for the next bytes can ask for the same ones for ever, and no single
call does too much work. "Too few bytes yet" and "this can never be valid" are two kinds of result
(ER-1), never one empty value, which a caller takes for the first. Where all requests pass through
one place, that place also counts how often the same bytes are asked for in a row, and past a small
number ends with an error of its own. The fuzz target fails on that error, or the limit would hide
the fault it catches.

**Why:** code that cannot crash can still be made to work forever. Two reviews of an image
decoder that was clean under every lint and fuzzer found four ways to spend without limit:
thousands of tiny progressive scans, each revisiting every block; floods of table segments; a
decode that failed only after all its work, so the work was never counted; and coefficient memory
sized by the frame rather than the requested output. A fuzzer looks for crashes, not costs. An
allocation is no limit either: on Linux, a 4 GB reservation succeeded inside a 1 GB container,
since memory is committed only when touched, and the kernel ends the process later instead of
refusing the request.

The timing test finds what a count cannot. In one decoder it caught a change that read a run of
filler bytes again at every restart marker, at 800 times what was charged, before it was
committed. In another it found that a stream of empty compressed blocks, about 11 bytes each, cost
some 50 times an ordinary byte, though its cost grew in step with its length. The trap is as real:
in a project that calls such a decoder, removing the charges showed that two first-draft tests
could not fail, and a later class of its own spent its time clearing a buffer until the area
drawn was made small.

The setup can take the allowance even when it is charged honestly. In a third project, a page-size
layer cost about 970,000 of the 1,048,576 units a class was given, which left two classes of
blending about 80,000 to blend with. A planted bug that dropped the charge for blending each layer
passed the whole gate. Now the groups are small, and a test subtracts the work for 1 operation from
the work for 101, under one layer and under eleven, and wants the second difference to be over 3
times the first. It catches that bug.

Mutation testing (TS-5) found charges that no test held, in two decoders of one project. In one, a
constant for start-up work could become 0. In the other, the function that prices incoming bytes
could return 0 or 1, and the timing test did not see it: that test runs ordinary input, and the
price matters only at the edges. When the project then wrote exact tests, one sum made by hand
differed from the program by 29 units a pixel. The program was right, and the sum had left out two
steps.

Another project tested that work with two charges is refused, under a limit far below both. A
planted bug dropped the larger charge, and the smaller one alone still reached the limit.

An icon file listing 65,535 empty entries was refused with no work reported at all. The test of
cost per unit showed it as an infinite cost.

A gate's time limit failed for a crate nobody had touched, in five of five runs while another
project's build held every core, on a different case nearly each time. In a trial for this rule
(Valgrind 3.24.0), a parser cost 13,031,936 instructions in each of two runs on a quiet machine and
in each of two beside 24 busy loops on 12 processors. The four counts were equal to the last
instruction, though the loaded runs took four times as long.

A decoder built a table after a decode had succeeded. The step moved to before the decode, its
charge did not cover the new place, and small broken files then cost 45 microseconds where 4 were
allowed. Every picture came out the same, so no test of output could see it; running the meter over
the fuzz corpus did.

In a third project's decoder, a region 2.4 billion wide and 0 high passed the pixel limit, and the
decoder then allocated working rows of that width; a fuzzer found it within a minute. Reading
found the same product charging nothing for a grid of no columns and four billion rows. Fuzzing
had not found that each 29 bytes of its input could leave 64 KiB in memory, uncounted; reviewing a
new line in its panic inventory did, by raising the question of what a segment keeps.

In an interpreter's font reader, a 257 KB font needed 3.9 GB, as that project reports: each of
65,535 glyphs had its own copy of one long name. The reader now copies each name once. In the same
reader, two bytes of a glyph's program became a value of 56.

The same interpreter had a limit each for a text being shown, for samples and for a procedure half
read. With 10,000 frames nested, each frame could hold one. They now share one limit.

A renderer that metered all its own work asked the product's code to find a font for each
character. A 9 kB file with 3,000 characters that no font had made that code search all 659
installed fonts each time, and was stopped by hand after 55 seconds; with the search bounded it
took 1.3.

In an interpreter for a page description language, each operator had to remember its charge, and
about a dozen did not. The project reports that the worst cost 27,581 ns a unit where about 1 was
meant. Its strings and arrays now count themselves as they are handed out. A test that runs 59
small loops, and allows none more than 6 times the median cost a unit, found a case that the review
had only half covered.

A renderer for a vector format charged dash patterns and font names where the file states them. One
stated far outside and inherited by many elements was then read for nothing, at 46 ns a unit.
Another project's review found it.

The same review found an image decoder with one price for a pixel. A file with thousands of groups
of codes, spread over 64 MB of tables, cost 14.7 ns a unit where 4 were allowed. Pixels there now
cost more the larger the tables are.

A 555-byte image that claimed 65,536 grid cells took 1.2 seconds on three threads and 1 ms on one,
with the same work reported for both. The tests comparing threaded with single-threaded output
passed, since the pictures were equal. A fuzzer found it by its timeout, once its target ran the
threaded entry point as well. In a trial for this rule, on an idle machine (rustc 1.99.1), a start
cost 20 to 35 microseconds, which makes 1.3 to 2.3 seconds for 65,536.

A video decoder took a limit on a picture's longest side and documented it, and no code looked at
it. A test of each limit from outside the package found that.

A project's sound filters cost 3 to 10 times as much from the first silence on, as it reports. In a
trial for this rule, on one Intel processor, a small filter fed with zeros came to cost 9 times as
much in Rust (rustc 1.99.1, `f32`) and some 17 times in JavaScript (Node 26.15.1, ordinary
numbers). With small values set to 0, neither slowed down.

A media library's reader for one kind of file returned the same empty value for a header with bytes
missing and for one that could never be valid, and asked for the same bytes without end. Tests with
random files and earlier fuzzing had passed it. Its readers for all kinds now share a limit of 16
repeats, which fuzzing must never reach.

**Enforced by:** Engineer — the meter, its hard limit, the test of each class's cost per unit, and
the exact test of each charge.
Missing Engineer control: finding the classes. The test holds only the ones someone thought of,
and review is what found them.

**Prior art:** CWE-400 (uncontrolled resource consumption) and CWE-409 (highly compressed data,
the "decompression bomb"); gas metering in smart-contract virtual machines charges each operation
before it runs, the same shape.

### BD-11 (SHOULD) Looking at something untrusted runs nothing and opens nothing that it names. (PROPOSED)

A folder, a repository or a document can name programs to run and files to open, and a tool or
library asked only to describe it may obey. Before pointing one at a stranger's data, read what its
configuration and its default options can start or open, and switch each off in the call: by
command line, environment or an explicit option, never by trusting what the data says.

For `git status`, that means at least the file system monitor (`-c core.fsmonitor=false`), every
filter the repository's own configuration names, and its submodules, whose configuration names
filters of their own. An SVG renderer's default may be to read any local file the picture names.

**Why:** a file manager ran `git status` to colour a folder. A repository unpacked from an archive
could then run a program by being looked at. It was in the old version and in its rewrite, and 122
random comparisons of the two could not show it. On git 2.47.3, `git status` ran a program named by
`core.fsmonitor`, by a filter's `clean` or `process`, and by a filter in a submodule's own
configuration. `--no-optional-locks` stopped none of them. Setting `core.fsmonitor=false` stopped
the first, an empty `filter.<name>.clean` the second, and `--ignore-submodules=dirty` the last.

**Enforced by:** Engineer — a test in which every program the data can name leaves a mark if it
runs, and which finds no mark. The same test without the overrides must find each one (TS-5), since
git runs a filter only on a file it believes may have changed.

**Prior art:** git's `safe.directory`, which refuses a repository owned by someone else. It does
not help here: whoever unpacks an archive owns what was in it.

## Open questions

- **Schema library:** zod or valibot (or the owner's generated decoders). Choose on how well the
  types it infers read in error messages, since an agent reads those messages; and on whether it
  can return problems as values without throwing (ER-1). The examples use valibot: `safeParse`
  returns problems as values, and its `brand` action mints branded types without the cast a
  hand-written constructor needs (BD-5). Its issue messages quote the refused value, so they are
  reduced to member paths before they go anywhere (DP-3).

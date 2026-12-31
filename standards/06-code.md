# 06 Code

## Comments

An agent explains itself, and left alone it explains in comments: what it changed, what the code
used to do, which bug this fixes. That is real context, but it expires the moment the change
merges. The defect it describes no longer exists, so the comment becomes a story about a problem no
future reader can observe: a changelog entry in the wrong file. The commit message is where it
belongs (SH-8); the durable notes file (RP-3) takes the rest. `docs/` is exempt from CD-1 to CD-3.

### CD-1 (MUST NOT) Write a comment that narrates the diff: the code's history, a fix, a defect.
Tells: "was", "now", "previously", "this fixes", "no longer", "used to be", "changed to". "X
instead of Y" is fine when it states a present, durable trade-off rather than what the code used to
do.

**Why:** an agent writes these by default, and each one is true for a day and misleading after:
"now retries three times" reads, a year later, as if retrying were new.

**Enforced by:** Engineer, partly: a checker for the unambiguous tells, run as an edit-time hook
and in the check command (TC-5). Administer for the rest (CD-2). No practical Engineer control for
it: telling a durable trade-off from history needs the comment read against the code.

**Example:** [`tools/ship/check-comments.ts`](../examples/tools/ship/check-comments.ts).

### CD-2 (MUST) Every comment passes the survival test.
Would it still be true and useful to someone reading the file in a year, who never saw the diff? If
it only makes sense beside the diff, it belongs in the commit body. Default to short comments that
state a non-obvious *why*: an external constraint, a required manual step, an invariant the code
cannot show, a constant's origin (CD-9). A paragraph belongs in `docs/`, except that a
constant's comment may run to one. Declarative configuration (compose files, CI YAML) is
self-describing and takes none, unless it has such a constraint.

**Why:** a comment no one needs is still read by everyone, and an agent reads every one as
instruction. The comments worth keeping carry what the code cannot: why it is this way.

**Enforced by:** Engineer for the listing: a script lists every comment line a change adds (added
lines holding a comment marker). Administer for the judgement: re-read each listed line before
committing; each one must pass on its own, and deleting is always acceptable. "It is only one line"
and "this one is genuinely useful" are not exemptions; the second is the thought that precedes
every violation. No practical Engineer control for the judgement: whether a comment will still be
true and useful in a year needs a reader.

### CD-3 (MUST) When a change makes a comment false, delete it rather than rewrite it into a new narrative.

**Why:** a rewritten comment tends to carry the old story forward ("no longer does X"); a deleted
one cannot.

**Enforced by:** Administer, in review. The listing in CD-2 shows edited comment lines too. No
practical Engineer control: telling a rewrite that narrates from one that states the present needs
a reader; CD-1's checker catches the plain tells.

### CD-4 (RETIRED 2026-10-14: folded into CD-2's Enforced by, which it restated.)

### CD-9 (SHOULD) A non-obvious constant carries a comment saying what it is and why it has that value.
A number, string or bit pattern whose value a reader cannot check from the surrounding code gets a
comment where it is defined: what the value is, and why it is exactly this. One paragraph at most,
and usually a sentence; CD-1 and CD-2 still apply, so the comment states the value's present
reason, never how it was found.

```ts
// FNV-1a's 64-bit offset basis, fixed by the FNV specification as the FNV-0 hash of a set
// string. Any other start value gives hashes no other FNV-1a implementation reproduces.
const FNV1A_64_OFFSET_BASIS = 0xcbf2_9ce4_8422_2325n;
```

A name says what the value is called; the comment says where it comes from and what depends on it.
A value the code already explains (`0`, `1`, `60 * 60 * 1000` beside a name ending in `Ms`) takes
none.

**Why:** met on a casual read, `0xcbf2_9ce4_8422_2325` is inscrutable: nothing nearby says what it
is, whether it is arbitrary, or what breaks if it changes. The reader, human or agent, has to
leave the file to find out, or trusts it blindly, or "tidies" it, and a hash constant changed by
one bit still produces plausible hashes that match nothing else. The comment is the one place the
answer can live beside the value. In one project of image decoders and a viewer, a careful re-read
found nine such constants with none: format magic numbers, a header length, the numbers of a TIFF
colour model, and the viewer's clipboard deadlines. The check below then found two the re-read
had missed, one of them explained only in a doc comment five lines above it.

**Enforced by:** Engineer, where built: a check refuses each constant initialised from a numeric,
string or byte literal, other than `0`, `1` and the empty string, with no comment above it. A
comment above a run of consecutive constants covers the run, since one comment often explains a
table of related values ("tag 262 is the colour model, type 3 is SHORT, value 3 means a palette"),
and a check that asked for one per constant flagged two of those three. The check skips tests.
Where no such check is built, Administer, in review: CD-2's listing shows the comments a change
adds, not the ones it lacks. Missing Engineer control there: that check. Whether the comment
answers the questions, and its length, stay a reader's verdict: some origins need the paragraph,
and the failure this allows, a constant described at more length than it needed, costs little.

**Prior art:** the magic-number guidance in Kernighan and Pike, *The Practice of Programming*
(1999), section 1.5, which names such values; this rule adds the reason the name cannot carry.

## Side effects

### CD-5 (MUST) Read everything a decision needs before the first write it makes.

**Why:** a read that fails after a write leaves a record half changed.

**Enforced by:** Administer, in review. Where the reads and writes go through facades (CD-6), a
test double can assert the order. Missing Engineer control: a test double behind the facades that
records reads and writes in order and fails when a decision reads after its first write.

### CD-6 (MUST) Every write to an outside system goes through one facade per system.

**Why:** it is what makes a shadow mode (SV-6), a dry run or a test double possible without a code
path that bypasses it.

**Enforced by:** Engineer, with ER-3: only the adapter may import the system's client, and the
facade is the adapter's only export for writes.

### CD-10 (SHOULD) A component that computes from its inputs reads no ambient state. (PROPOSED)
A parser, a decoder, a pricing rule or a layout takes everything its answer depends on as an
argument. It does not read the clock, randomness, the environment, files, the host's time zone or
locale, or what the host has to offer (its processor count, its fonts). The code around it, which
owns those, reads them once and passes the values in. CD-6 is the same boundary for writes.

Sometimes the ambient input is the feature: an SVG's text is drawn in the fonts the machine has,
and so differs between machines. Passing it in is still the strict form. Where a component reads
it directly, that is one exception at one named place, with its reason and what it makes vary. A
processor count that sets only how many threads run is a lesser one, and a test shows the answer
is the same for any count.

**Why:** the same input then gives the same answer on every run and every machine, so a failing
input a fuzzer or a property test finds (TS-16) fails again when it is replayed, and a test passes
the time it wants instead of faking a clock. It also lets the component run where such reads are
refused: one project runs its renderer under a strict seccomp filter, and a trial before the code
was written showed that seeding a hash map from the system's randomness, or opening a file, kills
the process there. A third project's state machines take the time as an argument, and their tests
drive it. Two projects ban these reads as prevention; neither has yet recorded a defect
that the ban caught, which is what this rule waits on.

**Enforced by:** Engineer, by a list of refused names over the pure layer alone:
`no-restricted-globals`, `no-restricted-properties` and `no-restricted-syntax` for the clock,
`Math.random`, `crypto`, `process` and `globalThis`, beside ER-3's refusal of foreign imports.
Missing Engineer control: one for the host's time zone and locale, which `getHours()`,
`new Date(2026, 0, 1)` and `toLocaleString()` read without naming them; until then a second test
run under another `TZ` shows some of it.

**Prior art:** "functional core, imperative shell" (Gary Bernhardt); ambient authority, as the
object-capability literature names it (Mark Miller).

**Example:** [`eslint.config.js`](../examples/eslint.config.js), and its test in
[`test/lint-config.test.ts`](../examples/test/lint-config.test.ts).

## Immutability

### CD-8 (SHOULD) Values are immutable once built. (PROPOSED)
Parse functions return `readonly` types: `readonly` fields, `ReadonlyArray`, `ReadonlyMap`. Domain
types are declared the same way, and a change makes a new value rather than editing one in place.
State that must change lives in one owner (a store, a class with `private` fields) and is never
edited in place across an `await` that another task could interleave with. Module-level constant
records are `as const`. `readonly` is shallow: a `readonly` field holding a mutable object protects
the reference, not the object, so nested types are declared readonly too. Where a library demands a
mutable array, copy at that boundary rather than cast (a cast is a finding under BD-2).

State that is replaced together is one value, built whole by one function. Loading another
document, switching account or starting again assigns a new one, and never resets the old one field
by field: a field added later is then new as well, with nobody having to remember it. A test
uses the value, starts again, and requires the second run to give exactly what the first gave;
where there is a fuzz target, it does the same.

**Why:** JavaScript has no data races, but it does interleave at every `await`. A value edited in
place by one task while another holds it, or edited inside a retry loop so the second attempt sends
what the first changed, is a defect no type checker sees unless the type says the value cannot
change.

A viewer's reload reset its state field by field and forgot some, and three separate bugs came of
it. Everything that belongs to a document became one struct, made only by its constructor.

**Enforced by:** Engineer for declared types — `readonly` refuses an assignment at compile time;
LN-7's `prefer-readonly` covers class fields. Missing Engineer control: typescript-eslint's
`prefer-readonly-parameter-types`, which is known to be noisy on library types; adopting it waits
on a measurement of its cost on a real project.

**Prior art:** immutable data in functional programming; the `readonly` modifiers TypeScript added
for this purpose.

## Source hygiene

### CD-7 (SHOULD) A hidden character in source is written as an escape, and a test fails on a literal one.
No-break spaces, zero-width characters, bidirectional controls, line or paragraph separators,
invisible operators, variation selectors, tag characters and control characters other than tabs and
line ends appear in source only as escapes (`\u00a0`). Where text needs one, build it or write the
escape. That includes the U+FE0F that asks for an emoji's coloured form.

**Why:** an agent's edits travel as JSON, which decodes `\uXXXX` before the text reaches the file.
`\u00a0` typed into an edit lands as a literal no-break space, invisible in review; `\u2028` in a
regular expression lands as a line terminator, a syntax error. ESLint's `no-irregular-whitespace`
skips string literals by default, which is where most of these land, and a line terminator inside a
regex is a parse error before any rule runs. This standard's own repository met it twice: once in
the text of this rule, and once in the regular expression of the example tool that enforces it. A
project met a variation selector the same way: an agent's edit turned the escape in a regular
expression into the character, two reviewers saw it, and no check did, since the example's list
lacked it. A control character hides text too: after `ESC[8m`, many terminals print nothing a
reader can see, and that is how a diff is often read.

**Enforced by:** Engineer — a test that scans the repository's source for literal hidden
characters, and a script that rewrites them as escapes. The scan reads every text file, whatever
its name: one that chose files by extension never read the host's own scripts (`dev`, the hooks),
which run outside every container with the developer's credentials (TC-9). Nor does it pass over a
file for looking binary: one version skipped any that held a NUL, which compilers accept in a
comment, so a single NUL hid the rest of a source file. Images are named, and even then passed
over only when they hold a NUL and are not UTF-8, or source code with an image's name would be
hidden. It reads no file through a symlink, so the rewrite never writes outside the tree.

**Prior art:** the "Trojan Source" bidirectional-text attacks (CVE-2021-42574) are the hostile
version of the same blindness.

**Example:** [`tools/hidden-chars.ts`](../examples/tools/hidden-chars.ts); for Rust,
[`rust-checks hidden-chars`](../tools/rust/rust-checks/README.md).


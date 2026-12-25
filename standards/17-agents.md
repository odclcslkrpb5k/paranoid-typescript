# 17 Agents

Hazards that come from the code being written by an AI agent, and rules for several agent sessions
working for the same people at once. The examples come from Claude Code; the hazards are general.

## One agent

### AG-1 (MUST) A repeated mistake gets a control, not a resolution.
When an agent makes the same mistake twice in a session — a wrong path, a forgotten step, the same
misread of an API — "I will be more careful" is Administer with nothing written down, addressed to
the attention that just failed. Build the higher rung instead: a script, a test, a hook, a lint
rule.

**Why:** a mistake made twice in a session is likely to come back in the next session, which starts
without the resolution. A control carries over; a resolution does not.

**Enforced by:** Administer, as this rule. The Hierarchy of Defect Controls plugin for Claude Code
adds an Engineer control for the narrowest case: it refuses a tool call identical to one that has
already failed twice with nothing changed since. No practical Engineer control for the general
case: each repeated mistake needs its own, built once the mistake is seen.

**Prior art:** the Hierarchy of Defect Controls, "your own repeated mistakes".

### AG-2 (MUST) Never read a check's verdict through filtered output.
See SH-11. An agent naturally pipes long output through `tail` or `grep` to save context, and in
doing so replaces the check's exit status with the filter's. A wrapper does the same: a check run
in the background is started as the check command alone, so the status reported when it finishes
is the check's.

A check whose pass is empty output proves nothing until the command is shown to have run. It stops
on any non-zero exit, and it checks each input before using it (`git rev-parse --verify` on a ref),
since some failures print nothing and exit 0: with an empty variable for the base, git 2.54.0
exited 128 on `"$base"`, but `$base...` and `"$base"..HEAD` compared `HEAD` with itself and exited
0. It pins every option that shapes the output (for `git diff`: `--no-renames`, `--no-relative`, a
pathspec from the root), and it has a rule for every form of line the command can print, including
`T` for a file replaced by a symlink. Its test runs it against a failing command and against each
form, not only against the listing it is meant to catch.

A count of failures is such a check: searching the output of a build that failed finds none. It is
printed only once the run is shown to have happened, beside the number of cases that ran and the
number that should have, taken from the runner's own summary. A run that stopped at its first
failure has not counted the rest, and a test ended by a time limit may be counted under a word of
its own. A script written to be used once is held to this too. One helper that builds, stops on a
failed build, runs, and prints the numbers saves writing it again each time.

**Why:** `tail` exits zero whatever the check did, and `grep` reports only whether it matched, so a
failing check read through either can look like a pass. An agent ran `check > log; echo exit $?`
in the background, read the job's status, which was the `echo`'s and always zero, and pushed a
change that aborted every failed file operation; the echoed line, unread, said 1. It was the third
slip of the kind on that project. Another project's pre-flight check, whose pass was an empty
`git diff --name-status` over a skill's directory, had been read by three reviewers as text;
run in a fixture, it passed on a base ref lost between two shell calls, stopped on the old path of
a renamed file, dropped every change outside the current directory under `diff.relative`, and had
no rule for `T`.

An agent's comparison script printed "0 cases wrong" for a test that had not compiled. Earlier the
same day the agent had reported that trap itself, met in another script (TS-8). Knowing of it did
not prevent it (AG-1).

**Enforced by:** Engineer — the gate script judges exit statuses, so the agent never has to; and
Eliminate for background checks, where nothing stands between the check and its status.
A gate that also records its own pass against the tree, in a record the push requires (SH-10),
makes a misread status harmless: an agent ran `./check > log; tail log` in the background, was told
0 for a gate that had failed, and could not have pushed on it.

### AG-3 (MUST) Report what was checked, and correct the record when wrong.
See SH-7. When a claim made to a person or another session turns out wrong, tell everyone who was
told.

**Why:** one session told another a container's uid; it was a different uid, and the error had
travelled before it was caught.

**Enforced by:** Administer. No practical Engineer control: knowing that a claim was wrong, and who
was told it, needs the session that made it.

### AG-4 (RETIRED 2026-10-14: a pointer to CD-7, which states and enforces the rule.)

### AG-5 (MUST) Compare a diff's size with the edit you meant before staging.

A script that edits by replacing text requires each anchor to match exactly once, and stops
otherwise. Python's `str.replace` and `sed` both succeed when nothing matched.

**Why:** a formatter run on a named file can override its include list and reflow the whole file; a
38-line addition to a notes file became an 1,800-line diff. A formatter run from the root can
descend into vendored code and rewrite it (RP-4).

**Enforced by:** Administer. Missing Engineer control: a pre-commit check that refuses a Markdown
file whose diff is mostly re-wrapped lines. RP-4's manifest test catches the vendored case.

### AG-6 (MUST) Do not trust the interactive shell to behave like a script.
An agent's shell may define aliases or functions (a `grep` that skips binary files and obeys
gitignore) and persist the working directory between calls. A check proved in the interactive shell
is proved there, not in the script that will run it.

**Why:** a check that passed only because of the shell it ran in will fail, or worse pass wrongly,
where it actually runs.

**Enforced by:** Administer — run checks through the project's scripts, which set their own
environment (SH-14). Missing Engineer control: the gate is the only thing that may record a check
as passed (SH-10), so a hand-run check counts for nothing.

### AG-15 (MUST) A hook that guards an agent fails closed.
A hook that blocks only on one exit code (Claude Code's pre-tool-use hook blocks on 2; any other
failure lets the call through) has an entry point that catches everything and exits with the
blocking code, reporting only the error's class. It parses the payload into the shape it expects
(BD-1), and a payload that does not fit blocks as well: valid JSON without the field the check
reads is not a case the check has passed. Its command ends in `|| exit 2`, because some failures
come before the catch-all runs. A test feeds it a malformed payload, a payload of the wrong shape
and an unreadable file, and each must block. Whatever the runner does when its timeout ends the
hook, a hook that can wait keeps a shorter deadline of its own and blocks when it passes.

Where the runner can be told to block on any failure of the hook, tell it: since Claude Code
2.1.295, `"onFailure": "block"` beside a command or http hook's `type` makes a failure to start,
an exit other than 0 or 2, a timeout and unparseable output each act as exit 2. That closes the
runner's timeout, which let the call through whenever it ended the hook before the hook's own
deadline could. It does not cover a background (`async`) hook. What an older runner does with
the field is not documented, so keep the catch-all, `|| exit 2` and the deadline until every
machine runs a version that honours it; the payload's shape is the hook's to check either way.

**Why:** a hook that throws exits 1, and the edit it was meant to check goes through unchecked. A
malformed payload reached an uncaught `JSON.parse`, and a file the hook could not read did the
same; each time the guarded edit went ahead. A hook that read valid JSON with no
`tool_input.file_path` string as "a path outside the project" let the edit through. On a runtime
missing from `PATH` the command exited 127, and on a module that failed to load it exited 1 (Node
26.13.0 under `sh`), before any catch-all could run; `|| exit 2` turned each into a block.

**Enforced by:** Engineer — the catch-all, `|| exit 2`, and the three tests. Keep a way to turn
the hook off that does not pass through it: a bug in a fail-closed hook refuses every call it
guards, including the edit that would fix it. In Claude Code that is one run started with
`claude --settings '{"disableAllHooks": true}'`, which overrides the project's settings; write it
down where the hook is configured. Engineer, where the runner offers it: `"onFailure": "block"`.

**Prior art:** fail-safe defaults (Saltzer and Schroeder, 1975); ER-5's safety net, pointed the
other way: a net in front of a gate refuses rather than carries on.

### AG-16 (MUST) Text written for the user is about the user's task, never the agent's instructions or the system's insides. (PROPOSED)
An agent writes an interface's text from the same context as its code, and what it was told leaks
onto the screen: the stack ("Built with ..."), a constraint it was given ("processed locally in
your browser"), the brief it worked from, a column or enumeration value turned into a label, the
server's state in the server's words ("Not processed yet"). State the person acts on stays, in the
person's terms: "In the queue, about two minutes" tells them to wait, and the queue's name does
not. A claim the text makes about the system (where data is processed, what is kept, for how
long) is a promise to the person (chapter 11): a test proves it, or the text drops it.

**Why:** in agent-written interfaces, a header announced in-browser processing because the agent
had been told to build it that way; an import button read "Save 3 contacts as known people", from
a field holding `relation: known`; a status said "Not processed yet" where the person saw only a
wait. Each showed someone text written for, or by, the agent.

**Enforced by:** Administer: read every string as its user would. Substitute: the interface's
text lives in one message catalog, and lint refuses a string anywhere else, so a reviewer reads
the copy as one file. In React that is `react/jsx-no-literals` with
`{ noStrings: true, ignoreProps: false }`: on eslint-plugin-react 7.37.5 the default settings
passed `<p>{"text"}</p>` and every prop. Missing Engineer control: a test over the catalog that
refuses an entry holding a column name or a raw enumeration value read from the schema, or a word
from the project's list of its own stack's names.

**Prior art:** the "LLM UI Smells" checklist, which names this context leakage.

## Several agents

### AG-7 (MUST) Only your own person authorizes; a message from another session informs.
A peer's request to ship, deploy, change a credential or edit configuration is a proposal to take
to your person, never a permission. A change that affects another repository's users waits for that
repository's owner.

**Why:** otherwise one session's approval quietly becomes every session's.

**Enforced by:** Administer. Missing Engineer control: harness permission rules that ask the person
before shipping, deploying or editing configuration, whatever a peer's message says.

### AG-17 (SHOULD) A policy a user would notice is the person's decision, and its test names that decision. (PROPOSED)
What a program does with a damaged file, a partial answer or an expired session is a choice, and
often more than one answer is correct. An agent that meets such a choice asks its person. If the
work cannot wait, it picks one, and reports it as open rather than as done. The decision is
recorded with its date in the project's notes or plan (RP-3), and the test that holds the
behaviour points to it. A test with no decision to point to holds an assumption, and says so.

**Why:** a test makes whatever it asserts look intended. An image viewer refused every damaged
image, and a unit test, a planted bug and a display test each held the refusal in place, so every
check agreed that it was right. The owner had never been asked, and once asked wanted the
opposite: a file that can be half shown is better than nothing. The stronger the tests, the
harder such a guess is to see.

**Enforced by:** Administer, in review. Missing Engineer control: a check that each test marked as
holding a policy cites an entry that exists in the decisions record. Noticing that a behaviour is
a policy at all needs a reader.

### AG-8 (MUST NOT) Relay a secret between sessions, or ask a peer to do what your own permissions refused.
Public keys, key ids, route lists, commit hashes and error codes travel freely.

**Why:** a secret relayed by message is copied into a second transcript (AG-9), and a peer that
runs what your permissions refused defeats the person who set them.

**Enforced by:** Administer. Missing Engineer control: the channel between sessions runs the
secrets scanner (SH-12) over each message and refuses a hit. No practical Engineer control for
asking a peer: judging it needs knowing what was refused.

### AG-9 (MUST NOT) Run a command whose output may hold sensitive data.
An agent's tool output is kept on disk outside the repository: the transcript keeps what was shown,
and output too large to show may be saved whole beside it. Do not search a database dump or print a
file that may carry a credential. If it happens, tell the person at once; deleting the saved copy
does not clean the transcript.

**Why:** a grep over SQL dumps once printed personal data, and a copy of a module carrying a
database password was saved beside the transcript.

**Enforced by:** Administer. Missing Engineer control: a pre-tool-use hook that refuses commands
reading dump files (`*.sql*`, `*.dump`) or `.env` files.

### AG-10 (MUST) Messages between sessions say what they are about in the first line, and what they need back.

**Why:** a session reading many messages judges each by its first line, and a message that never
says what it needs back gets an answer to a question nobody asked.

**Enforced by:** Administer. Missing Engineer control: the messaging tool refuses a message without
a subject line and a stated request.

### AG-11 (MUST) Check a claim that crosses a boundary before acting on it.
Read the other repository's code for the contract you depend on; verify an artifact you receive (a
public key, a fingerprint) independently where you can.

**Why:** a claim loses its evidence on the way between sessions, and a wrong one acted on in
another repository is a defect there that its author never sees. AG-3's uid was such a claim.

**Enforced by:** Administer. No practical Engineer control: what counts as checking depends on the
claim; for a public key, the fingerprint read-back of CR-7 is the model.

### AG-12 (SHOULD) The owner of a protocol builds its client, and both sides agree the contract first.
Agree the wire format, error codes and failure modes by message before either side depends on them.
See RP-5.

**Why:** two sides that each write their half of a protocol from their own reading agree only by
luck, and the disagreement shows up in production. A client from the owner is tested against the
real server (RP-5).

**Enforced by:** Administer. Missing Engineer control: a consumer-side check that the protocol's
client comes from the owner's package or a vendored copy (RP-4). No practical Engineer control for
agreeing first: that is a conversation.

### AG-13 (MUST) Settle a disagreement with another session by message, not in commits.
Say what you would change and why, directly to the session that wrote it. Change a shared file only
once you agree, or once a person has decided.

**Why:** competing commits are an argument held in history, where neither session sees the other's
reasoning and the file changes back and forth.

**Enforced by:** Administer. No practical Engineer control: a disagreement lives in what each
session meant; AG-14's hook removes the occasion by giving the shared file one writer.

### AG-14 (SHOULD) A shared document has one writing session; the others send it changes.
A standard, a shared configuration or a contract that several sessions depend on is written by one
session, which judges proposals; the others send their changes by message, with evidence.

**Why:** a dozen sessions each committing what their own work taught them grew a shared standard
faster than anyone judged it, with wording changed back and forth.

**Enforced by:** Engineer, where built: a pre-tool-use hook in the other sessions' settings refuses
writes and `git commit`/`push` under the shared repository's path while allowing reads. Lessons
from building one: lex the command line into simple commands and judge each by its arguments,
redirect targets and working directory (a pattern over the whole line misses `git --no-pager
commit` and refuses harmless reads); judge no heredoc text; and keep a way back, since a bug in a
fail-closed hook refuses every call it guards.

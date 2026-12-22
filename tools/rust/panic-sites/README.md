# panic-sites

Lints refuse a written `unwrap`, `panic!` or index. They do not see the panics inside the standard
library: a `copy_from_slice` of the wrong length, a `RefCell` borrowed twice, a failed allocation.
`panic-sites` builds each crate that reads outside data as the release profile does, lists every
call that never returns, and compares the list with a reviewed one (AD-2).

    panic-sites [--check | --record]

Run it at the workspace's root, inside the container the gate runs in. It needs only `cargo`. Alone
it prints the list. `--check` is the gate's step: it exits 0 when the list is as recorded, 1 when a
line is new or gone, and 2 when the list could not be made, a build that failed included. Its last
line on a pass begins `panic-sites finished:`. Builds go to `.cache/panic-sites`, which the project
ignores in git.

## What the project supplies

**`tools/panic-crates.txt`**: one build per line, `package [bin=name] [features=a,b] [all]`.

```
# The decoder, as each of its two users builds it.
my-decoder
my-decoder features=threads
my-helper bin=my-helper
```

**`docs/panic-sites.txt`**, which `--record` writes. The comment at its top is kept: say there why
each kind of line is acceptable. A new line is a new way to end the program. Remove it, or review
it and record it.

The list does not know when a crate is missing. Have the gate compare it with the workspace's
members, as [`starters/rust/tools/structure`](../../../starters/rust/tools/structure) does, or a
new decoder can be forgotten.

A line `not-listed: <entry point>` in the crate list leaves one entry point out by its exact name.
Say why above it. Two are worth a thought first:

- `alloc::raw_vec::handle_error` and `alloc::alloc::handle_alloc_error` are failed allocations.
  They abort, which `catch_unwind` does not stop, so a decoder under a memory cap can meet them.
- `llvm.trap` is an abort inside std. Most are a `BTreeMap` caught half changed by another panic;
  the rest include a reference count that overflowed.

## What it lists

- **Every direct call to a function whose return type is `!`**, which the compiler marks
  `noreturn`. There is no list of names to fall behind the toolchain. `std::process::exit` is
  therefore listed too.
- **Under the listed crates' own functions**, whether a function makes the call itself or std or
  dependency code it calls does. The list so stays the same however much of that code the compiler
  inlined. Alone and in `--check`'s new lines, the tool ends a line with `(in ...)` when other
  code makes the call; the record leaves it out, since it moves with inlining. Code built for a
  listed crate's type that no listed function calls by name, as from a vtable, has a line of its
  own. `all` after a package adds everything else its build holds.
- **Small functions as well.** An optimized build leaves these out of their own crate, for callers
  to compile. The tool builds each crate incrementally, which turns that off.

## What it does not see

- A generic function, or one marked `#[inline]`, that no listed crate calls. List the crate that
  uses it, or the binary.
- A call through a pointer or a trait object.
- A panic inside precompiled std code, or a dependency's that is neither generic nor `#[inline]`,
  when the function called itself returns. List the dependency too.
- A second panic of a kind the same function already has: it adds no line.
- Whether a line can be reached. That is the review.

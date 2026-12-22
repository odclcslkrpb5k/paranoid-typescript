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
- **In functions whose name mentions a listed crate**: its own, and std or dependency code built
  for its types. `all` after a package lists the rest of what its build holds, such as
  `Vec<(u8, u8)>`'s growth.
- **Small functions as well.** An optimized build leaves these out of their own crate, for callers
  to compile. The tool builds each crate incrementally, which turns that off.

## What it does not see

- A generic function, or one marked `#[inline]`, that no listed crate calls. List the crate that
  uses it, or the binary.
- A call through a pointer or a trait object, and a panic inside a precompiled std function that
  itself returns.
- A second panic of a kind the same function already has: it adds no line.
- Whether a line can be reached. That is the review.

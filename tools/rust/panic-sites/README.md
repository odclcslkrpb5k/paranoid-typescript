# panic-sites

Lints refuse a written `unwrap`, `panic!` or index. They do not see the panics inside the standard
library: a `copy_from_slice` of the wrong length, a `RefCell` borrowed twice, a failed allocation.
`panic-sites` builds each crate that reads outside data as the release profile does, lists every
call that never returns, and compares the list with a reviewed one (AD-2).

    panic-sites [--check | --record]

Run it at the workspace's root, inside the container the gate runs in. It needs only `cargo`. Alone
it prints the list. `--check` is the gate's step: it exits 0 when the list is as recorded, 1 when a
line is new, gone or unreviewed, and 2 when the list could not be made, a build that failed
included. Its last line on a pass begins `panic-sites finished:`. Builds go to
`.cache/panic-sites`, which the project ignores in git.

## What the project supplies

**`tools/panic-crates.txt`**: one build per line,
`package [bin=name] [features=a,b] [all] [except=entry]...`.

```
# The decoder, as each of its two users builds it.
my-decoder
my-decoder features=threads
my-helper bin=my-helper
```

**`docs/panic-sites.txt`**, which `--record` writes. The comment at its top is kept: say there why
each kind of line is acceptable. A comment further down belongs to the line it stands over and
stays with it. When that line is gone, `--record` prints the comment, writes nothing and exits 2,
until the comment is moved or deleted. A new line is a new way to end the program, so `--record`
puts `unreviewed: ` before each line it adds, and `--check` fails while one is left. Remove the
panic, or say why it is acceptable and take the mark away. Read each line before you do: the tool
sees that the mark is gone, not that anyone looked.

The list does not know when a crate is missing. Have the gate compare it with the workspace's
members, as [`starters/rust/tools/structure`](../../../starters/rust/tools/structure) does, or a
new decoder can be forgotten.

A line `not-listed: <entry point>` in the crate list leaves one entry point out by its exact name.
Say why above it. `except=<entry point>` on a crate's own line leaves it out of that build alone,
so that a project can list failed allocations for its decoders and not for its drawing code:

```
# Draws on the user's own machine, from sizes the window has already bounded.
my-widgets except=alloc::raw_vec::handle_error
```

Two are worth a thought first:

- `alloc::raw_vec::handle_error` and `alloc::alloc::handle_alloc_error` are failed allocations.
  They abort, which `catch_unwind` does not stop, so a decoder under a memory cap can meet them.
- `llvm.trap` is an abort inside std. Most are a `BTreeMap` caught half changed by another panic;
  the rest include a reference count that overflowed.

## What it lists

- **Every direct call to a function whose return type is `!`**, which the compiler marks
  `noreturn`. There is no list of names to fall behind the toolchain. `std::process::exit` is
  therefore listed too.
- **A failed allocation inside three functions std holds compiled**, whose code no build has: the
  growth of a `Vec` or `VecDeque` of bytes, `usize`, `String` and a few more types, `format!`, and
  `String::clone`. These are known by name, and a test of each notices a toolchain that renames
  one.
- **Under the function whose source makes the call.** `my_decoder::rows ->
  alloc::raw_vec::handle_error (through alloc::vec::from_elem)` says that `rows` calls
  `from_elem`, as `vec![0; n]` does, and that a failed allocation can end the program there.
  `(through ...)` is left out where the source calls the entry point itself. Both names come from
  the build's debug information, so the line is the same however much the compiler inlined, and a
  new kind of allocation is a new line beside a reviewed one. Generic arguments are left out of
  the name after `through`, and so is the number at the end of a name such as `next.631`.
  Under `lto = "fat"` each crate linked brings its own copy of a function, and LLVM numbers the
  copies; other code changes the numbers.
- **Code no listed function calls by name**, as from a vtable, has a line of its own when it was
  built for a listed crate's type. `all` after a package adds everything else its build holds.
- **Small functions as well.** An optimized build leaves these out of their own crate, for callers
  to compile. The tool builds each crate incrementally, which turns that off.

## What it does not see

- A generic function, or one marked `#[inline]`, that no listed crate calls. List the crate that
  uses it, or the binary.
- A call through a pointer or a trait object.
- A panic inside precompiled std code, or a dependency's that is neither generic nor `#[inline]`,
  when the function called itself returns. List the dependency too. In std, beyond the three above,
  the failed allocations of `HashMap::insert`, `str::to_lowercase`, `String::from_utf8_lossy` and
  `Read::read_to_end` are the ones to know.
- A second call of the same std function, in a function that has a line for it: it adds no line.
- A `try_reserve` taken away from in front of a reviewed `push`. The line is there with it or
  without it; a test that decodes under a memory cap is what fails.
- Whether a line can be reached. That is the review.

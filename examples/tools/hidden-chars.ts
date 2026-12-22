/**
 * Finds literal hidden characters in tracked text files, and can rewrite them as escapes (CD-7).
 * An agent's edits travel as JSON, so an escape typed into an edit lands as the character itself,
 * invisible in review.
 *
 *   node tools/hidden-chars.ts          list them (exit 3 if any, 0 if none, 2 if it cannot run)
 *   node tools/hidden-chars.ts --fix    rewrite each as a `\u` escape, then list what is left
 *   node tools/hidden-chars.ts --binary '*.png'    pass over what matches and is binary
 *   node tools/hidden-chars.ts ':!corpus'    leave files out, by git pathspecs from the top
 *
 * `--fix` writes the escape wherever the character is; that is right inside a string, regex or
 * comment, and a syntax error elsewhere, so review the diff it makes.
 *
 * Every listed file is read, whatever its name: a host script with no extension runs outside every
 * container, with the developer's credentials (TC-9). None is passed over as binary, since
 * one NUL in a comment would then hide the rest of a source file. One that is not UTF-8 cannot be
 * judged, so it is a finding, unless `--binary` names it and it holds a NUL as well: source code
 * called `notes.png` is still read. Only regular files are read, and none
 * reached through a symlink, so `--fix` never writes outside the tree.
 */
import { execFileSync } from "node:child_process";
import { isUtf8 } from "node:buffer";
import { closeSync, constants, lstatSync, openSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

/**
 * No-break and zero-width spaces, the soft hyphen, directional marks and embeddings (the "Trojan
 * Source" set, the Arabic letter mark among them), line and paragraph separators, the word joiner
 * and the invisible operators, the Mongolian vowel separator, the byte-order mark, the Hangul
 * fillers (letters to a compiler, blank to a reader), and the variation selectors and tag
 * characters, which can carry a whole hidden sentence past a reader to an agent that does read them.
 * And control characters, which can make a terminal hide what follows them: all but tabs and line
 * ends, so a carriage return counts when no line feed follows it.
 */
export const HIDDEN =
  /(?!\t|\n|\r\n)\p{Cc}|[\u00a0\u00ad\u061c\u115f\u1160\u180b-\u180f\u200b-\u200f\u2028-\u202f\u2060-\u206f\u3164\ufe00-\ufe0f\ufeff\uffa0\u{e0000}-\u{e007f}\u{e0100}-\u{e01ef}]/gu;

export interface Hit {
  readonly line: number;
  readonly codePoint: string;
}

/** Lines end at `\n` only: counting U+2028 as an end would print a line number no editor shows. */
export function findHidden(text: string): readonly Hit[] {
  const hits: Hit[] = [];
  let line = 1;
  let read = 0;
  for (const match of text.matchAll(HIDDEN)) {
    line += text.slice(read, match.index).split("\n").length - 1;
    read = match.index;
    const code = match[0].codePointAt(0) ?? 0;
    hits.push({ line, codePoint: `U+${code.toString(16).toUpperCase().padStart(4, "0")}` });
  }
  return hits;
}

/** Rewrites each hidden character as an escape: `\u` and four hex digits, or `\u{...}` above U+FFFF. */
export function escapeHidden(text: string): string {
  return text.replace(HIDDEN, (ch) => {
    const hex = (ch.codePointAt(0) ?? 0).toString(16);
    return hex.length > 4 ? `\\u{${hex}}` : `\\u${hex.padStart(4, "0")}`;
  });
}

/** What one listed path holds: text to judge, bytes that are not UTF-8, or nothing to judge. */
export type Listed =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "not-utf8"; readonly hasNul: boolean }
  | { readonly kind: "skip" };

/**
 * Reads a path git listed, relative to the current directory. Skipped: a path that is gone, is not
 * a regular file (a symlink, or a nested repository listed as `name/`), or has a symlink among its
 * directories (a tracked file whose directory was later replaced by a link).
 */
export function readListed(file: string): Listed {
  const parts = file.split("/").filter((part) => part !== "");
  for (let depth = 1; depth <= parts.length; depth += 1) {
    const stat = lstatSync(path.join(...parts.slice(0, depth)), { throwIfNoEntry: false });
    if (stat === undefined) return { kind: "skip" };
    if (depth < parts.length ? stat.isSymbolicLink() : !stat.isFile()) return { kind: "skip" };
  }
  const bytes = readFileSync(file);
  if (!isUtf8(bytes)) return { kind: "not-utf8", hasNul: bytes.includes(0) };
  return { kind: "text", text: bytes.toString("utf8") };
}

/** The files git tracks, and the new ones it does not ignore, that match the pathspecs. */
function listFiles(pathspecs: readonly string[]): readonly string[] {
  return execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", ...pathspecs],
    { encoding: "utf8" },
  )
    .split("\0")
    .filter((name) => name !== "");
}

if (import.meta.main) {
  let fix: boolean;
  let files: readonly string[];
  let binary: ReadonlySet<string>;
  try {
    const { values, positionals } = parseArgs({
      options: {
        fix: { type: "boolean", default: false },
        binary: { type: "string", multiple: true, default: [] },
      },
      allowPositionals: true,
    });
    fix = values.fix;
    // From the repository's top, so the whole repository is scanned wherever this is run from.
    process.chdir(
      execFileSync("git", ["rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim(),
    );
    files = listFiles(positionals);
    // No pathspec at all would match every file.
    binary = new Set(values.binary.length === 0 ? [] : listFiles(values.binary));
  } catch {
    console.error("hidden-chars: a wrong argument, or git could not list the files");
    process.exit(2);
  }
  if (files.length === 0) {
    console.error("hidden-chars: no file to read");
    process.exit(2);
  }
  let total = 0;
  for (const file of files) {
    const listed = readListed(file);
    if (listed.kind === "skip") continue;
    if (listed.kind === "not-utf8") {
      if (listed.hasNul && binary.has(file)) continue;
      total += 1;
      console.log(`${file}: not UTF-8, so it cannot be judged`);
      continue;
    }
    let { text } = listed;
    if (fix && findHidden(text).length > 0) {
      text = escapeHidden(text);
      // No following a link swapped in since the read.
      const fd = openSync(file, constants.O_WRONLY | constants.O_TRUNC | constants.O_NOFOLLOW);
      try {
        writeFileSync(fd, text);
      } finally {
        closeSync(fd);
      }
    }
    for (const hit of findHidden(text)) {
      total += 1;
      console.log(`${file}:${String(hit.line)}: literal ${hit.codePoint}`);
    }
  }
  process.exit(total === 0 ? 0 : 3);
}

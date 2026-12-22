/**
 * Every shell script here passes ShellCheck, at its default severity and with no configuration file
 * or suppression comment that could quiet it (SH-14, LN-8). The scripts are found by their first
 * line, so a new one is checked without being listed, and a script known to be wrong proves the
 * check can fail (TS-6).
 */
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import "./support/leaks.ts";

const root = path.dirname(import.meta.dirname);

/** ShellCheck's exit status and its findings, for files or for a script given as text. */
function shellcheck(args: readonly string[], input = ""): { code: number | null; out: string } {
  const run = spawnSync("shellcheck", ["--norc", "--format=gcc", ...args], {
    cwd: root,
    encoding: "utf8",
    input,
  });
  assert.equal(run.error, undefined, "shellcheck runs");
  return { code: run.status, out: run.stdout + run.stderr };
}

function shellScripts(): readonly string[] {
  return readdirSync(root, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => path.relative(root, path.join(entry.parentPath, entry.name)))
    .filter((file) => !file.split(path.sep).includes("node_modules"))
    .filter((file) =>
      /^#!.*[/ ](?:ba)?sh(?:\s|$)/.test(readFileSync(path.join(root, file), "utf8")),
    )
    .sort();
}

test("every shell script passes ShellCheck, with nothing suppressed", () => {
  const scripts = shellScripts();
  for (const known of ["tools/ship/gate", ".githooks/pre-commit"]) {
    assert.ok(scripts.includes(known), `${known} is among the scripts found`);
  }
  for (const script of scripts) {
    const text = readFileSync(path.join(root, script), "utf8");
    assert.doesNotMatch(text, /#\s*shellcheck\s+disable/, `${script}: a suppression comment`);
  }
  const found = shellcheck(scripts);
  assert.equal(found.out, "");
  assert.equal(found.code, 0);
});

test("ShellCheck refuses backticks that run part of a message as a command", () => {
  const script = '#!/usr/bin/env bash\necho "use of a disallowed method `std::env::var`"\n';
  const found = shellcheck(["-"], script);
  assert.equal(found.code, 1);
  assert.match(found.out, /SC2006/);
});

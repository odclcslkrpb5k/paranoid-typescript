/**
 * The tools' logic, tested as pure functions. Each checker is shown to fail on what it exists to
 * catch, since a checker that cannot fail looks exactly like a clean codebase (TS-5).
 */
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { checkRejected, checkTypes, loadOptions } from "../tools/check-fixtures.ts";
import { addedLines, findCoercions } from "../tools/coercions.ts";
import { escapeHidden, findHidden } from "../tools/hidden-chars.ts";
import { decide, deserialize, parseTscOutput, serialize } from "../tools/tsc-baseline.ts";
import {
  buildGraph,
  cycles,
  isLayers,
  judgeImports,
  parseLayers,
  specifiers,
} from "../tools/imports.ts";
import { allows, judgeLicences, parseAllowList, parseLicence } from "../tools/licences.ts";
import {
  judgeAges,
  tarball,
  judgeDeprecation,
  readLockfile,
  readMinAge,
  readRecord,
} from "../tools/registry.ts";
import { judge, parseReport, parseWaivers } from "../tools/vulnerabilities.ts";
import { must } from "./support/assert.ts";
import "./support/leaks.ts";

const root = path.dirname(import.meta.dirname);

/**
 * A temporary fixture directory. Its package.json makes `.ts` files ES modules under `nodenext`,
 * as they are in the project; without it they compile as CommonJS and fail for the wrong reason.
 */
function scratch(files: Readonly<Record<string, string>>): string {
  const dir = mkdtempSync(path.join(tmpdir(), "fixtures-"));
  writeFileSync(path.join(dir, "package.json"), '{ "type": "module" }\n');
  for (const [name, text] of Object.entries(files)) writeFileSync(path.join(dir, name), text);
  return dir;
}

test("check-fixtures reports a fixture that compiles, an option without one, and a stray", () => {
  const { options } = loadOptions(path.join(root, "tsconfig.json"));
  const booleans = new Map([
    ["noUnusedLocals", true],
    ["noUnusedParameters", true],
  ]);
  const dir = scratch({
    "noUnusedLocals.ts": "export const used = 1;\n",
    "allowUnusedLabels.ts": "export {};\n",
  });
  try {
    const findings = checkRejected(dir, options, booleans);
    const problems = findings.map((f) => f.problem);
    assert.ok(problems.some((p) => p.includes("compiles with noUnusedLocals set")));
    assert.ok(problems.some((p) => p.includes("noUnusedParameters has no fixture")));
    const stray = must(
      findings.find((f) => f.problem.includes("does not set")),
      "the stray finding",
    );
    assert.equal(stray.fixture, path.join(dir, "allowUnusedLabels.ts"));
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("check-fixtures reports a type fixture with the wrong error, or an extra one", () => {
  const { options } = loadOptions(path.join(root, "tsconfig.json"));
  const dir = scratch({
    "wrong.ts": "// expect TS2345\nexport const x: number = 'text';\n",
    "extra.ts": [
      "// expect TS2345",
      "declare function f(n: number): void;",
      "f('text');",
      "export const y: number = 'text';",
    ].join("\n"),
  });
  try {
    const problems = checkTypes(dir, options)
      .map((f) => `${path.basename(f.fixture)}: ${f.problem}`)
      .sort();
    assert.deepEqual(problems, [
      "extra.ts: expected TS2345, got TS2345, TS2322",
      "wrong.ts: expected TS2345, got TS2322",
    ]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("tsc-baseline counts errors by file and code, global errors included", () => {
  const output = [
    "src/a.ts(1,1): error TS2532: Object is possibly 'undefined'.",
    "src/a.ts(9,4): error TS2532: Object is possibly 'undefined'.",
    "error TS2688: Cannot find type definition file for 'missing'.",
    "  a continuation line that is not an error",
  ].join("\n");
  assert.deepEqual(
    parseTscOutput(output),
    new Map([
      ["src/a.ts\tTS2532", 2],
      ["(global)\tTS2688", 1],
    ]),
  );
});

test("tsc-baseline refuses a raised allowance, a rise and an unrecorded fix", () => {
  const base = new Map([["src/a.ts\tTS2532", 2]]);
  const tree = new Map([
    ["src/a.ts\tTS2532", 3],
    ["src/c.ts\tTS2322", 1],
  ]);
  const current = new Map([
    ["src/a.ts\tTS2532", 3],
    ["src/b.ts\tTS7006", 1],
  ]);
  assert.deepEqual(decide(current, tree, base), {
    raised: ["src/a.ts\tTS2532: 2 -> 3", "src/c.ts\tTS2322: 0 -> 1"],
    rising: ["src/b.ts\tTS7006: 0 -> 1"],
    stale: ["src/c.ts\tTS2322: 0 -> 1"],
  });
});

test("tsc-baseline passes a change that fixes an error and records the smaller baseline", () => {
  const base = new Map([["src/a.ts\tTS2532", 2]]);
  const fixed = new Map([["src/a.ts\tTS2532", 1]]);
  assert.deepEqual(decide(fixed, fixed, base), { raised: [], rising: [], stale: [] });
});

test("tsc-baseline accepts a first baseline when the base has none", () => {
  const first = new Map([["src/a.ts\tTS2532", 5]]);
  assert.deepEqual(decide(first, first, undefined), { raised: [], rising: [], stale: [] });
});

test("tsc-baseline round-trips its file and refuses one that is malformed", () => {
  const counts = new Map([["src/a.ts\tTS2532", 2]]);
  assert.deepEqual(deserialize(serialize(counts)), counts);
  for (const bad of ["", "{}", '{"version":2,"counts":{}}', '{"version":1,"counts":{"a":0}}']) {
    assert.equal(deserialize(bad), undefined, `accepted ${bad}`);
  }
});

test("coercions reads added lines by hunk counts, so a line beginning '++' is not a header", () => {
  const diff = [
    "diff --git a/x.ts b/x.ts",
    "--- a/x.ts",
    "+++ b/x.ts",
    "@@ -3,0 +4,2 @@",
    "+const a = value as Thing;",
    "++++ b/fake-header.ts as Header",
    "@@ -10 +12 @@",
    "-old",
    "\\ No newline at end of file",
    "+const n = Number(text);",
    "\\ No newline at end of file",
  ].join("\n");
  assert.deepEqual(addedLines(diff), [
    { line: 4, text: "const a = value as Thing;" },
    { line: 5, text: "+++ b/fake-header.ts as Header" },
    { line: 12, text: "const n = Number(text);" },
  ]);
});

test("coercions numbers added lines past context lines", () => {
  const diff = ["@@ -1,3 +1,4 @@", " first", "-second", "+changed", "+added", " third"].join("\n");
  assert.deepEqual(addedLines(diff), [
    { line: 2, text: "changed" },
    { line: 3, text: "added" },
  ]);
});

test("coercions stops each hunk at its counts, so the next header is never read as context", () => {
  const diff = ["@@ -1,2 +1,3 @@", " one", "+two", " three", "@@ -9,1 +10,2 @@", " nine", "+ten"];
  assert.deepEqual(addedLines(diff.join("\n")), [
    { line: 2, text: "two" },
    { line: 11, text: "ten" },
  ]);
});

test("coercions names each kind, and leaves the look-alikes alone", () => {
  const cases: ReadonlyArray<readonly [string, readonly string[]]> = [
    ["const a = b as Thing;", ["as-cast"]],
    ["const a = b as unknown as Thing;", ["as-cast", "as-unknown-as"]],
    ["const a = <Thing>b;", ["angle-cast"]],
    ["use(row!.id);", ["non-null"]],
    ["let late!: string;", ["definite-assignment"]],
    ["function f(x: any) {}", ["any"]],
    ["type Loose = any;", ["any"]],
    ["const ok = !!flag;", ["double-negation"]],
    ["const n = +text;", ["unary-plus"]],
    ["const s = `${+text}`;", ["unary-plus"]],
    ["function isX(v: unknown): v is X {", ["type-predicate"]],
    ["function check(v: unknown): asserts v is X {", ["type-predicate"]],
    ["select (p ->> 'id')::int", ["sql-cast"]],
  ];
  for (const [line, kinds] of cases) assert.deepEqual(findCoercions(line), kinds, line);
  const innocent = [
    "const k = ['a'] as const;",
    "if (a !== b) {}",
    "const s = a + b;",
    "import * as v from 'valibot';",
    "// Read as text, as the parser expects.",
    " * as the comment says",
  ];
  for (const line of innocent) assert.deepEqual(findCoercions(line), [], line);
});

test("hidden-chars finds each kind of hidden character, and escapes it", () => {
  const points = [0xa0, 0x200b, 0x202e, 0x2066, 0x2028, 0xfeff, 0x061c, 0xe0041];
  const text = points.map((p, i) => `line ${String(i)}: a${String.fromCodePoint(p)}b`).join("\n");
  assert.deepEqual(
    findHidden(text).map((hit) => hit.codePoint),
    ["U+00A0", "U+200B", "U+202E", "U+2066", "U+2028", "U+FEFF", "U+061C", "U+E0041"],
  );
  const escaped = escapeHidden(text);
  assert.deepEqual(findHidden(escaped), []);
  assert.ok(escaped.includes("\\u00a0") && escaped.includes("\\u{e0041}"));
});

test("hidden-chars covers each range to both ends, and nothing beside it", () => {
  const isHidden = (code: string) =>
    findHidden(String.fromCodePoint(Number.parseInt(code, 16))).length === 1;
  const ends =
    "0 8 b c d e 1f 7f 9f a0 ad 61c 115f 1160 180b 180f 200b 200f 2028 202f 2060 206f 3164 fe00 fe0f feff ffa0 " +
    "e0000 e007f e0100 e01ef";
  const beside =
    "9 a 20 7e a1 ac ae 61b 61d 115e 1161 180a 1810 200a 2010 2027 2030 205f 2070 3163 3165 fdff fe10 " +
    "fefe ff00 ff9f ffa1 dffff e0080 e00ff e01f0";
  for (const code of ends.split(" ")) assert.ok(isHidden(code), code);
  for (const code of beside.split(" ")) assert.ok(!isHidden(code), code);
});

test("hidden-chars reads past a NUL, and takes a carriage return only at a line's end", () => {
  assert.deepEqual(findHidden("\0\n\u00a0\r\nb\rc\r\n"), [
    { line: 1, codePoint: "U+0000" },
    { line: 2, codePoint: "U+00A0" },
    { line: 3, codePoint: "U+000D" },
  ]);
  assert.equal(escapeHidden("\0a\r\nb\rc"), "\\u0000a\r\nb\\u000dc");
});

/** osv-scanner 2.7.0's JSON for a lockfile holding a malicious and a vulnerable version, cut down. */
const OSV_REPORT = JSON.stringify({
  results: [
    {
      source: { path: "/src/package-lock.json", type: "lockfile" },
      packages: [
        {
          package: { name: "debug", version: "4.4.2", ecosystem: "npm" },
          vulnerabilities: [{ id: "MAL-2025-46974" }, { id: "GHSA-4x49-vf9v-38px" }],
          groups: [
            {
              ids: ["MAL-2025-46974", "GHSA-4x49-vf9v-38px"],
              aliases: ["CVE-2025-59144", "GHSA-4x49-vf9v-38px", "MAL-2025-46974"],
            },
          ],
        },
        {
          package: { name: "minimist", version: "1.2.5", ecosystem: "npm" },
          groups: [{ ids: ["GHSA-xvch-5gv4-984h"], aliases: ["CVE-2021-44906"] }],
        },
      ],
    },
  ],
});

const MINIMIST = {
  name: "minimist",
  version: "1.2.5",
  ids: ["GHSA-xvch-5gv4-984h", "CVE-2021-44906"],
} as const;

function waiver(over: Partial<{ id: string; name: string; until: string; reason: string }> = {}) {
  return { id: "GHSA-xvch-5gv4-984h", name: "minimist", until: "2026-12-01", reason: "r", ...over };
}

test("vulnerabilities reads every advisory group, with all its names", () => {
  assert.deepEqual(parseReport(OSV_REPORT), [
    {
      name: "debug",
      version: "4.4.2",
      ids: ["MAL-2025-46974", "GHSA-4x49-vf9v-38px", "CVE-2025-59144"],
    },
    MINIMIST,
  ]);
  assert.deepEqual(parseReport('{"results":[]}'), []);
});

test("vulnerabilities refuses a report it cannot read, rather than reading it as clean", () => {
  for (const bad of [
    "",
    "{}",
    '{"results":[{}]}',
    '{"results":[{"packages":[{"package":{"name":"a","version":"1"}}]}]}',
    '{"results":[{"packages":[{"package":{"name":"a","version":"1"},"groups":[{"ids":[],"aliases":[]}]}]}]}',
  ]) {
    assert.equal(parseReport(bad), undefined, `read ${bad}`);
  }
});

test("vulnerabilities passes a finding under a live waiver, by any of its names", () => {
  assert.deepEqual(judge([MINIMIST], [waiver()], "2026-11-09"), []);
  assert.deepEqual(judge([MINIMIST], [waiver({ id: "CVE-2021-44906" })], "2026-11-09"), []);
  assert.deepEqual(judge([], [], "2026-11-09"), []);
});

test("vulnerabilities fails a finding with no waiver, or one for another package", () => {
  assert.deepEqual(judge([MINIMIST], [], "2026-11-09"), [
    "minimist@1.2.5 GHSA-xvch-5gv4-984h / CVE-2021-44906: no live waiver",
  ]);
  assert.deepEqual(judge([MINIMIST], [waiver({ name: "other" })], "2026-11-09"), [
    "minimist@1.2.5 GHSA-xvch-5gv4-984h / CVE-2021-44906: no live waiver",
    "waiver GHSA-xvch-5gv4-984h for other: matches no finding; delete it",
  ]);
});

test("vulnerabilities fails a waiver on its date, not the day after", () => {
  assert.deepEqual(judge([MINIMIST], [waiver({ until: "2026-11-10" })], "2026-11-09"), []);
  assert.deepEqual(judge([MINIMIST], [waiver({ until: "2026-11-09" })], "2026-11-09"), [
    "minimist@1.2.5 GHSA-xvch-5gv4-984h / CVE-2021-44906: no live waiver",
    "waiver GHSA-xvch-5gv4-984h for minimist: expired on 2026-11-09",
  ]);
});

test("vulnerabilities refuses a waiver longer than ninety days", () => {
  assert.deepEqual(judge([MINIMIST], [waiver({ until: "2027-02-07" })], "2026-11-09"), []);
  assert.deepEqual(judge([MINIMIST], [waiver({ until: "2027-02-08" })], "2026-11-09"), [
    "waiver GHSA-xvch-5gv4-984h for minimist: runs to 2027-02-08, past 90 days from today",
  ]);
});

test("vulnerabilities never lets a malicious package be waived, under any of its names", () => {
  const findings = must(parseReport(OSV_REPORT), "the report");
  const label = "debug@4.4.2 MAL-2025-46974 / GHSA-4x49-vf9v-38px / CVE-2025-59144";
  for (const id of ["MAL-2025-46974", "GHSA-4x49-vf9v-38px", "CVE-2025-59144"]) {
    assert.deepEqual(judge(findings, [waiver(), waiver({ id, name: "debug" })], "2026-11-09"), [
      `${label}: a malicious package; remove it, it cannot be waived`,
      `waiver ${id} for debug: waives a malicious package`,
    ]);
  }
});

test("vulnerabilities reads waivers, naming each malformed entry", () => {
  const good = waiver();
  assert.deepEqual(parseWaivers(JSON.stringify({ version: 1, waivers: [good] })), {
    waivers: [good],
    problems: [],
  });
  const bad = [
    waiver({ until: "" }),
    waiver({ until: "2026-02-30" }),
    waiver({ until: "2026-13-01" }),
    waiver({ until: "2026-11-00" }),
    waiver({ reason: " " }),
    waiver({ id: "minimist" }),
    waiver({ name: "" }),
    "text",
  ];
  assert.deepEqual(parseWaivers(JSON.stringify({ version: 1, waivers: bad })), {
    waivers: [],
    problems: [
      'vulnerability-waivers.json entry 1: no "until" date (YYYY-MM-DD); every waiver expires',
      'vulnerability-waivers.json entry 2: no "until" date (YYYY-MM-DD); every waiver expires',
      'vulnerability-waivers.json entry 3: no "until" date (YYYY-MM-DD); every waiver expires',
      'vulnerability-waivers.json entry 4: no "until" date (YYYY-MM-DD); every waiver expires',
      "vulnerability-waivers.json entry 5: no reason",
      "vulnerability-waivers.json entry 6: no advisory id",
      "vulnerability-waivers.json entry 7: no package name",
      "vulnerability-waivers.json entry 8 is not an object",
    ],
  });
  for (const file of ["", "[]", '{"version":2,"waivers":[]}']) {
    assert.equal(parseWaivers(file).problems.length, 1, `accepted ${file}`);
  }
});

const NOW = new Date("2026-11-09T12:00:00Z");
const LOCKED = {
  name: "@scope/pkg",
  version: "1.2.3",
  resolved: "https://registry.npmjs.org/@scope/pkg/-/pkg-1.2.3.tgz",
} as const;

test("registry reads min-release-age only as whole days, and only when set", () => {
  assert.equal(readMinAge("save-exact=true\nmin-release-age=7\n"), 7);
  assert.equal(readMinAge(" min-release-age = 14 "), 14);
  for (const bad of ["", "min-release-age=", "min-release-age=0", "min-release-age=7d"]) {
    assert.equal(readMinAge(bad), undefined, `read ${bad}`);
  }
});

test("registry reads every installed lockfile entry, nested and scoped", () => {
  const lock = JSON.stringify({
    lockfileVersion: 3,
    packages: {
      "": { name: "root" },
      "node_modules/@scope/pkg": { version: "1.2.3", resolved: LOCKED.resolved },
      "node_modules/a/node_modules/b": { version: "2.0.0" },
      "packages/local": { link: true },
    },
  });
  assert.deepEqual(readLockfile(lock), [LOCKED, { name: "b", version: "2.0.0", resolved: "" }]);
  for (const bad of ["", "{}", '{"lockfileVersion":2,"packages":{}}']) {
    assert.equal(readLockfile(bad), undefined, `read ${bad}`);
  }
  const noVersion = '{"lockfileVersion":3,"packages":{"node_modules/a":{}}}';
  assert.equal(readLockfile(noVersion), undefined);
});

test("registry passes a version as old as the minimum, and fails one a moment younger", () => {
  const at = (iso: string) => new Map([["@scope/pkg", { "1.2.3": iso }]]);
  assert.deepEqual(judgeAges([LOCKED], at("2026-11-02T12:00:00Z"), NOW, 7), []);
  assert.deepEqual(judgeAges([LOCKED], at("2026-11-02T12:00:01Z"), NOW, 7), [
    "@scope/pkg@1.2.3: published 2026-11-02, under min-release-age (7 days)",
  ]);
});

test("registry fails a version with no publish date, or from outside the registry", () => {
  assert.deepEqual(judgeAges([LOCKED], new Map(), NOW, 7), [
    "@scope/pkg@1.2.3: the registry gives no publish date",
  ]);
  const other = new Map([["@scope/pkg", { "9.9.9": "2020-01-01T00:00:00Z" }]]);
  assert.deepEqual(judgeAges([LOCKED], other, NOW, 7), [
    "@scope/pkg@1.2.3: the registry gives no publish date",
  ]);
  const git = { ...LOCKED, resolved: "git+ssh://git@example.com/pkg.git#abc" };
  assert.deepEqual(judgeAges([git], new Map(), NOW, 7), [
    "@scope/pkg@1.2.3: resolved from git+ssh://git@example.com/pkg.git#abc, not the registry's tarball for it",
  ]);
  assert.deepEqual(judgeAges([{ ...LOCKED, resolved: "" }], new Map(), NOW, 7), [
    "@scope/pkg@1.2.3: resolved from nowhere, not the registry's tarball for it",
  ]);
});

test("registry fails a registry URL for another version or package than the entry's", () => {
  const dated = new Map([["@scope/pkg", { "1.2.3": "2020-01-01T00:00:00Z" }]]);
  assert.equal(tarball("@scope/pkg", "1.2.3"), LOCKED.resolved);
  assert.equal(tarball("pkg", "1.2.3"), "https://registry.npmjs.org/pkg/-/pkg-1.2.3.tgz");
  for (const resolved of [
    "https://registry.npmjs.org/@scope/pkg/-/pkg-9.9.9.tgz",
    "https://registry.npmjs.org/evil/-/evil-1.2.3.tgz",
    "https://registry.npmjs.org/@scope/pkg/-/pkg-1.2.3.tgz?x",
  ]) {
    assert.deepEqual(judgeAges([{ ...LOCKED, resolved }], dated, NOW, 7), [
      `@scope/pkg@1.2.3: resolved from ${resolved}, not the registry's tarball for it`,
    ]);
  }
});

test("parseLicence reads SPDX expressions and nothing else", () => {
  assert.deepEqual(parseLicence("MIT"), { kind: "id", id: "MIT" });
  assert.deepEqual(parseLicence(" (MIT OR Apache-2.0) "), {
    kind: "or",
    left: { kind: "id", id: "MIT" },
    right: { kind: "id", id: "Apache-2.0" },
  });
  // AND binds tighter than OR.
  assert.deepEqual(parseLicence("MIT OR ISC AND GPL-3.0-only"), {
    kind: "or",
    left: { kind: "id", id: "MIT" },
    right: {
      kind: "and",
      left: { kind: "id", id: "ISC" },
      right: { kind: "id", id: "GPL-3.0-only" },
    },
  });
  assert.deepEqual(parseLicence("GPL-2.0-only WITH Classpath-exception-2.0"), {
    kind: "id",
    id: "GPL-2.0-only WITH Classpath-exception-2.0",
  });
  for (const text of [
    "",
    "   ",
    "SEE LICENSE IN LICENSE.txt",
    "MIT OR",
    "AND MIT",
    "(MIT",
    // Only the closing-parenthesis check refuses this: "ISC" would be read as the ")".
    "(MIT ISC",
    "MIT)",
    "MIT ISC",
    "MIT WITH",
    "MIT / ISC",
  ]) {
    assert.equal(parseLicence(text), undefined, text);
  }
});

test("allows: OR needs one side, AND both, WITH the whole text", () => {
  const allowed = new Set(["MIT", "ISC"]);
  const check = (text: string) => allows(must(parseLicence(text), text), allowed);
  assert.deepEqual(check("MIT"), ["MIT"]);
  assert.equal(check("GPL-3.0-only"), false);
  assert.deepEqual(check("GPL-3.0-only OR ISC"), ["ISC"]);
  assert.deepEqual(check("MIT OR ISC"), ["MIT"]);
  assert.deepEqual(check("MIT AND ISC"), ["MIT", "ISC"]);
  assert.equal(check("MIT AND GPL-3.0-only"), false);
  assert.equal(check("GPL-3.0-only AND MIT"), false);
  assert.equal(check("MIT WITH LLVM-exception"), false);
});

test("parseAllowList refuses anything but a list of single identifiers", () => {
  assert.deepEqual(parseAllowList('{"version":1,"allow":["MIT","ISC"]}'), new Set(["MIT", "ISC"]));
  for (const text of [
    "nope",
    '{"version":2,"allow":[]}',
    '{"version":1}',
    '{"version":1,"allow":["MIT OR GPL-3.0-only"]}',
    '{"version":1,"allow":[""]}',
    '{"version":1,"allow":[7]}',
    '{"version":1,"allow":["MIT","MIT"]}',
  ]) {
    assert.equal(typeof parseAllowList(text), "string", text);
  }
});

test("judgeLicences refuses an unlisted, unreadable or disputed licence, and a needless entry", () => {
  const allowed = new Set(["MIT", "ISC"]);
  const pkg = (key: string, locked: unknown, installed: unknown = locked) => ({
    key,
    version: "1.0.0",
    locked,
    installed,
  });
  assert.deepEqual(
    judgeLicences([pkg("node_modules/a", "MIT"), pkg("node_modules/b", "ISC")], allowed),
    [],
  );
  const problems = judgeLicences(
    [
      pkg("node_modules/a", "MIT"),
      pkg("node_modules/a/node_modules/@s/b", "GPL-3.0-only"),
      pkg("node_modules/c", "SEE LICENSE IN LICENSE"),
      pkg("node_modules/d", "MIT", "GPL-3.0-only"),
      pkg("node_modules/e", undefined),
      pkg("node_modules/f", { type: "MIT" }),
    ],
    allowed,
  );
  assert.deepEqual(problems, [
    "@s/b@1.0.0: GPL-3.0-only is not allowed by licence-allow-list.json",
    'c@1.0.0: "SEE LICENSE IN LICENSE" is not an SPDX licence expression',
    'd@1.0.0: the lockfile says "MIT", the installed manifest "GPL-3.0-only"; each must name the same licence',
    "e@1.0.0: the lockfile says undefined, the installed manifest undefined; each must name the same licence",
    'f@1.0.0: the lockfile says {"type":"MIT"}, the installed manifest {"type":"MIT"}; each must name the same licence',
    "licence-allow-list.json: no package needs ISC; delete it",
  ]);
  // A licence used only on the unused side of an OR does not keep its entry.
  assert.deepEqual(judgeLicences([pkg("node_modules/a", "MIT OR ISC")], allowed), [
    "licence-allow-list.json: no package needs ISC; delete it",
  ]);
});

test("registry reads each deprecated version's message, and the latest tag", () => {
  const record = must(
    readRecord({
      time: { "1.0.0": "2020-01-01T00:00:00Z" },
      "dist-tags": { latest: "2.0.0" },
      versions: {
        "1.0.0": { deprecated: "use 2" },
        "1.1.0": { deprecated: "" },
        "2.0.0": {},
      },
    }),
    "record",
  );
  assert.deepEqual([...record.deprecated], [["1.0.0", "use 2"]]);
  assert.equal(record.latest, "2.0.0");
  assert.equal(must(readRecord({ time: {}, versions: {} }), "bare record").latest, undefined);
  for (const bad of [
    null,
    { time: {} },
    { versions: {} },
    { time: {}, versions: { "1.0.0": "x" } },
    { time: {}, versions: { "1.0.0": { deprecated: true } } },
  ]) {
    assert.equal(readRecord(bad), undefined, JSON.stringify(bad));
  }
});

test("registry fails a deprecated version, and any version of a deprecated package", () => {
  const record = (deprecated: Record<string, string>, latest = "2.0.0") => ({
    time: {},
    deprecated: new Map(Object.entries(deprecated)),
    latest,
  });
  const at = (r: ReturnType<typeof record>) => new Map([["@scope/pkg", r]]);
  assert.deepEqual(judgeDeprecation([LOCKED], at(record({}))), []);
  assert.deepEqual(judgeDeprecation([LOCKED], at(record({ "1.0.0": "old" }))), []);
  assert.deepEqual(judgeDeprecation([LOCKED], at(record({ "1.2.3": 'a "bad"\nrelease' }))), [
    '@scope/pkg@1.2.3: deprecated: "a \\"bad\\"\\nrelease"',
  ]);
  assert.deepEqual(judgeDeprecation([LOCKED], at(record({ "2.0.0": "gone" }))), [
    '@scope/pkg@1.2.3: the package is deprecated (its latest, 2.0.0): "gone"',
  ]);
  assert.deepEqual(judgeDeprecation([LOCKED], at(record({ "2.0.0": "gone" }, "1.2.3"))), []);
  const long = judgeDeprecation([LOCKED], at(record({ "1.2.3": "x".repeat(500) })));
  assert.equal(long.length, 1);
  assert.ok(must(long[0], "finding").length < 220, "a long message is cut short");
  assert.deepEqual(judgeDeprecation([LOCKED], new Map()), []);
});

const LAYERS = parseLayers(
  JSON.stringify({
    version: 1,
    layers: [
      { name: "core", patterns: ["src/core.ts"], may: [] },
      { name: "domain", patterns: ["src/*.ts"], may: ["core"] },
      { name: "adapters", patterns: ["src/adapters/**"], may: ["domain", "core"] },
      { name: "test", patterns: ["test/**"], may: ["core", "domain", "adapters"] },
    ],
  }),
);

function layers(): Parameters<typeof judgeImports>[1] {
  assert.ok(isLayers(LAYERS), JSON.stringify(LAYERS));
  return LAYERS;
}

test("imports reads every kind of import with the parser, and no strings that look like one", () => {
  const text = [
    'import a from "./a.ts";',
    'import type { B } from "../b.ts";',
    'export { c } from "./c.ts";',
    'export * from "./d.ts";',
    'import "./e.ts";',
    'const f = await import("./f.ts");',
    'type G = import("./g.ts").G;',
    "const h = await import(name);",
    'const notAnImport = `import "./x.ts";`;',
    '// import "./y.ts";',
    'import pkg from "valibot";',
  ].join("\n");
  assert.deepEqual(specifiers("src/z.ts", text), [
    "./a.ts",
    "../b.ts",
    "./c.ts",
    "./d.ts",
    "./e.ts",
    "./f.ts",
    "./g.ts",
    undefined,
    "valibot",
  ]);
});

test("imports refuses an import across layers by the file it reaches, not its text", () => {
  const graph = buildGraph(
    new Map([
      ["src/core.ts", ""],
      // A package is LN-9's to judge, even one whose name reads like a project path.
      ["src/ids.ts", 'import "./core.ts"; import "adapters/http.ts";'],
      ["src/adapters/http.ts", 'import "../ids.ts"; import "../core.ts"; import "./x.ts";'],
      ["test/a.test.ts", 'import "../src/adapters/http.ts"; import "valibot";'],
    ]),
  );
  assert.deepEqual(judgeImports(graph, layers()), []);
  const bad = buildGraph(
    new Map([
      ["src/core.ts", 'import "./ids.ts";'],
      ["src/ids.ts", 'import "./adapters/http.ts";'],
      ["src/adapters/http.ts", 'import "../../test/a.test.ts";'],
      ["test/a.test.ts", ""],
      ["tools/x.ts", ""],
      ["src/dynamic.ts", "await import(name);"],
    ]),
  );
  assert.deepEqual(judgeImports(bad, layers()), [
    "src/adapters/http.ts: adapters may not import test (test/a.test.ts)",
    "src/core.ts: core may not import domain (src/ids.ts)",
    "src/dynamic.ts: an import() whose specifier is not a literal cannot be judged",
    "src/ids.ts: domain may not import adapters (src/adapters/http.ts)",
    "tools/x.ts: in no layer of import-layers.json",
  ]);
});

test("imports finds every cycle, across files and layers, and a file importing itself", () => {
  const graph = new Map([
    ["a", ["b"]],
    ["b", ["c"]],
    ["c", ["a", "d"]],
    ["d", []],
    ["e", ["e"]],
    ["f", ["g", undefined]],
    ["g", ["missing"]],
  ]);
  assert.deepEqual(cycles(graph), [["a", "b", "c"], ["e"]]);
  assert.deepEqual(
    cycles(
      new Map([
        ["x", ["y"]],
        ["y", []],
      ]),
    ),
    [],
  );
  // A long chain closed at the end: iterative, so no stack overflow.
  const chain = new Map<string, string[]>();
  for (let i = 0; i < 20_000; i += 1) chain.set(`n${String(i)}`, [`n${String((i + 1) % 20_000)}`]);
  const [only] = cycles(chain);
  assert.equal(must(only, "the chain's cycle").length, 20_000);
  const within = buildGraph(
    new Map([
      ["src/ids.ts", 'import "./records.ts";'],
      ["src/records.ts", 'import type { Id } from "./ids.ts";'],
    ]),
  );
  assert.deepEqual(judgeImports(within, layers()), [
    "an import cycle: src/ids.ts -> src/records.ts",
  ]);
});

test("imports refuses a layer file that names no patterns, an unknown layer, or itself", () => {
  const parse = (layers: readonly unknown[]) => parseLayers(JSON.stringify({ version: 1, layers }));
  assert.deepEqual(parse([{ name: "a", patterns: [], may: [] }]), [
    "import-layers.json layer 1: no patterns",
  ]);
  assert.deepEqual(parse([{ name: "a", patterns: ["x"], may: ["b"] }]), [
    "import-layers.json: a may import b, no layer",
  ]);
  assert.deepEqual(parse([{ name: "a", patterns: ["x"], may: ["a"] }]), [
    'import-layers.json: a names itself in "may"',
  ]);
  assert.deepEqual(
    parse([
      { name: "a", patterns: ["x"], may: [] },
      { name: "a", patterns: ["y"], may: [] },
    ]),
    ["import-layers.json layer 2: a is named twice"],
  );
  assert.deepEqual(parse([{ name: "a", patterns: ["x"] }]), [
    'import-layers.json layer 1: no "may" list (an empty one is allowed)',
  ]);
  assert.deepEqual(parseLayers("{"), ["import-layers.json is not JSON"]);
  assert.deepEqual(parseLayers('{"version":2,"layers":[]}'), [
    'import-layers.json is not {"version": 1, "layers": [...]}',
  ]);
});

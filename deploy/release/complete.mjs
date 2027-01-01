// SPDX-License-Identifier: MPL-2.0
//
// The release's files, whole: run by release's `github release` before the Release is made, and again before it is
// published. The download links of the site, the app and the README name a file of the latest release
// (`releases/latest/download/NAME`), so a release published without one of its files is a dead link for everybody.
//
// - The folder holds every file `release files` names, none empty, and no other.
// - With `--assets FILE` (`gh release view TAG --json assets`), GitHub has each of them too, uploaded whole: its size
//   and its SHA-256 are the folder's. A file added there by hand is left alone.
//
// Plain Node, nothing installed, no network. Exit 0, or 1 with each finding, or 2 for a usage error.
//
//   node deploy/release/complete.mjs --dir DIR --files "NAME NAME ..." [--assets FILE]

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** What is wrong with the folder's files (`have`: name → size and SHA-256) beside the names a release has. */
export function missing(names, have) {
  const out = [];
  if (names.length === 0) out.push("no file is named: what does the release have?");
  for (const n of names) {
    const f = have.get(n);
    if (!f) out.push(`${n} is not there`);
    else if (f.size === 0) out.push(`${n} is empty`);
  }
  for (const n of have.keys()) if (!names.includes(n)) out.push(`${n} is no file of a release`);
  return out;
}

/** What is wrong with the Release's files on GitHub (`assets`, as gh lists them) beside the folder's. */
export function unlike(have, assets) {
  const out = [];
  const there = new Map(assets.map((a) => [a.name, a]));
  for (const [name, f] of have) {
    const a = there.get(name);
    if (!a) out.push(`GitHub has no ${name}`);
    else if (a.state !== "uploaded") out.push(`GitHub has ${name} only in part (${String(a.state)})`);
    else if (a.size !== f.size) out.push(`GitHub's ${name} has ${String(a.size)} bytes, not ${String(f.size)}`);
    else if (a.digest !== `sha256:${f.sha256}`)
      out.push(`GitHub's ${name} is ${a.digest || "of no known SHA-256"}, not sha256:${f.sha256}`);
  }
  return out;
}

/** The files of the folder, each with its size and its SHA-256. */
function folder(dir) {
  const have = new Map();
  for (const name of readdirSync(dir).sort()) {
    const bytes = readFileSync(join(dir, name));
    have.set(name, { size: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") });
  }
  return have;
}

/** The command line (the module's head): `[code, out lines, error lines]`. */
export function main(argv) {
  const opts = {};
  for (let i = 0; i < argv.length; i += 2) {
    if (!["--dir", "--files", "--assets"].includes(argv[i]) || argv[i + 1] === undefined) return usage();
    opts[argv[i]] = argv[i + 1];
  }
  if (!opts["--dir"] || opts["--files"] === undefined) return usage();
  const have = folder(opts["--dir"]);
  const names = opts["--files"].split(/\s+/).filter(Boolean);
  const why = missing(names, have);
  let where = "here";
  if (opts["--assets"]) {
    why.push(...unlike(have, JSON.parse(readFileSync(opts["--assets"], "utf8")).assets ?? []));
    where = "on GitHub";
  }
  if (why.length > 0) return [1, [], why.map((w) => `::error::the release is not whole: ${w}`)];
  return [
    0,
    [...[...have].map(([n, f]) => `${f.sha256}  ${n} (${String(f.size)} B)`), `the release's files are all ${where}`],
    [],
  ];
}

function usage() {
  return [2, [], ['usage: node deploy/release/complete.mjs --dir DIR --files "NAME NAME ..." [--assets FILE]']];
}

if (process.argv[1]?.replaceAll("\\", "/").endsWith("/release/complete.mjs")) {
  const [code, out, err] = main(process.argv.slice(2));
  for (const l of out) console.log(l);
  for (const l of err) console.error(l);
  process.exitCode = code;
}

// SPDX-License-Identifier: MPL-2.0
//
// The guard of an `images` run that was asked for translators' profiles alone (the workflow's `profiles` input): the
// images stand, so the publish may write no part of one. It reads what `ngfxe factory publish --from ... --dry-run`
// says the publish would write, and lets it go on only if there is one row for each build asked for and each names its
// profile, the stamp of this making, or nothing at all. A stamp says when its image was made, so a second making
// brings another one: it goes up under its own hash and no entry names it. Any other row stops the run before the
// first write: a member or an index entry (an image nobody asked for), a refused image, a profile left out, a line
// this guard does not know.
//
// Plain Node, nothing installed. Exit 0 and one line when the publish may go; 1 and the reasons when it may not; 2 for
// a usage error.
//
//   node deploy/images/profiles-only.mjs --builds "BUILD ..." < what the dry run said

import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** What a row may say would be written, or that there is nothing to write. */
const ALLOWED = new Set([
  "the store has these files",
  "would write the translator's profile",
  "would write the stamp, the translator's profile",
  "would write the stamp",
]);

/** The build an image's id is of: `<build>-r<N>-m<M>`; null for anything else. */
const buildOf = (id) => /^([a-z0-9.-]+)-r\d+-m\d+$/.exec(id)?.[1] ?? null;

/** Why the publish that `text` (a dry run's lines) announces may not go, for the builds asked for; none: it may. */
export function problems(text, builds) {
  const out = [];
  const seen = new Map();
  for (const line of text.split(/\r?\n/)) {
    // the lines before and after the rows: where from, where to, the sums
    if (line.trim() === "" || /^(from {6}|to {8}|publish \(a dry run\): )/.test(line)) continue;
    const row = /^ {2}(?:SAME {5}|WOULD PUT) (\S+) {2}.* {2}\((.*)\)$/.exec(line);
    const build = row && buildOf(row[1]);
    if (!build) out.push(`not a row this guard lets through: ${line.trim()}`);
    else if (!builds.includes(build)) out.push(`${row[1]}: nobody asked for it`);
    else if (!ALLOWED.has(row[2])) out.push(`${row[1]}: more than its profile: ${row[2]}`);
    if (build) seen.set(build, (seen.get(build) ?? 0) + 1);
  }
  for (const b of builds) {
    const n = seen.get(b) ?? 0;
    if (n !== 1) out.push(`${b}: ${n} rows, not one`);
  }
  return out;
}

/** The guard's run: its exit code, its lines through `say`. */
export function main(args, text, say) {
  const builds = args[0] === "--builds" && args.length === 2 ? args[1].split(/\s+/).filter(Boolean) : [];
  if (builds.length === 0) {
    say('usage: node deploy/images/profiles-only.mjs --builds "BUILD ..." < what the dry run said');
    return 2;
  }
  const bad = problems(text, builds);
  for (const b of bad) say(`profiles only: ${b}`);
  if (bad.length === 0) say(`profiles only: nothing but the profiles of ${builds.join(" and ")} would be written`);
  return bad.length === 0 ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = main(process.argv.slice(2), readFileSync(0, "utf8"), (l) => {
    console.log(l);
  });
}

// SPDX-License-Identifier: MPL-2.0
// The stage's dither tile (made by `src/model/screen/dither.ts`: a 64 × 64 three-level blue-noise tile, an indexed PNG
// of about 1 KB). `npm run dither` writes `src/styles/dither.png`; `-- --check` says whether the file matches the maker
// (the unit test checks it too). Node strips the maker's TypeScript types itself (22.18 and later).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

import { ditherPng, LEVELS, TILE } from "../src/model/screen/dither.ts";

const file = join(import.meta.dirname, "..", "src", "styles", "dither.png");
const made = ditherPng();
if (parseArgs({ options: { check: { type: "boolean" } } }).values.check) {
  let kept = null;
  try {
    kept = readFileSync(file);
  } catch {
    // no file yet
  }
  const same = kept !== null && kept.length === made.length && made.every((b, i) => kept[i] === b);
  console.log(`dither: src/styles/dither.png is ${same ? "" : "NOT "}what the maker makes (${made.length} B)`);
  process.exit(same ? 0 : 1);
}
writeFileSync(file, made);
console.log(`dither: wrote src/styles/dither.png — ${TILE} × ${TILE}, ${LEVELS} levels, ${made.length} B`);

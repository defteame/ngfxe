// SPDX-License-Identifier: MPL-2.0
// Banding along lines of a screenshot: the stage dither's measure for any picture (`src/model/screen/banding.ts` is the
// arithmetic; `test/shots.mjs`'s `dither` scene measures its own shots). An 8-bit gradient shows as long runs of one
// colour along a line; dithered, the runs are a pixel or two and the line's mean colour stays put.
//
//   node test/banding.mjs PICTURE.png --line X0,Y0,X1,Y1 [--line …] [--against OTHER.png] [--minus BASE.png]
//                         [--crop X,Y,W,H [--zoom N] [--levels LO,HI] --out FILE.png]
//
// Each `--line` (device pixels) prints a JSON line: its runs (count, longest, median, and `typical`, the run a random
// pixel lies in), its colours and widest channel span, and its mean colour. `--against` adds the other picture's line
// and `mean_shift`, how far the two means stand apart (levels of 255; a dither's must be under one). `--minus` measures
// the picture less BASE, the same page shot without a layer (such as the stage's halo): the layer's own steps. The
// dither under a layer does not dither the layer, so without `--minus` the runs say nothing of it. `--crop` writes that
// part magnified (5 times unless `--zoom`), its levels stretched (`--levels`, else the crop's own range) so a step of
// one shows.
import { readFileSync, writeFileSync } from "node:fs";
import { deflateSync, inflateSync } from "node:zlib";

import { cropOf, decodePng, encodePng, lineOf, meanOf, meanShift, runsOf } from "../src/model/screen/banding.ts";

const args = process.argv.slice(2);
const all = (name) => args.flatMap((a, i) => (a === name ? [args[i + 1]] : []));
const one = (name) => all(name)[0];
const file = args[0];
const lines = all("--line").map((l) => l.split(",").map(Number));
const crop = one("--crop")?.split(",").map(Number);
if (
  !file ||
  file.startsWith("--") ||
  (lines.length === 0 && !crop) ||
  lines.some((l) => l.length !== 4 || l.some(isNaN))
) {
  console.error(
    "usage: node test/banding.mjs PICTURE.png --line X0,Y0,X1,Y1 [--line …] [--against OTHER.png] [--minus BASE.png] [--crop X,Y,W,H [--zoom N] [--levels LO,HI] --out FILE.png]",
  );
  process.exit(2);
}
const read = (f) => decodePng(readFileSync(f), (z) => inflateSync(z));
const pic = read(file);
const other = one("--against") ? read(one("--against")) : null;
const base = one("--minus") ? read(one("--minus")) : null;
const r2 = (v) => Math.round(v * 100) / 100;
/** A line less the same line of `base`, each channel offset by 128 (a layer's own part of a light stage, under ±128). */
const less = (a, b) => a.map((p, i) => p.map((v, c) => Math.max(0, Math.min(255, 128 + v - (b[i]?.[c] ?? 0)))));
for (const l of lines) {
  const a = lineOf(pic, ...l);
  const row = { picture: file, line: l, ...runsOf(a), mean: meanOf(a).map(r2) };
  if (other) {
    const b = lineOf(other, ...l);
    row.against = { picture: one("--against"), ...runsOf(b), mean: meanOf(b).map(r2) };
    row.mean_shift = r2(meanShift(a, b));
  }
  if (base) row.minus = { picture: one("--minus"), ...runsOf(less(a, lineOf(base, ...l))) };
  console.log(JSON.stringify(row));
}
if (crop) {
  const out = one("--out");
  if (crop.length !== 4 || crop.some(isNaN) || !out) {
    console.error("banding: --crop X,Y,W,H needs --out FILE.png");
    process.exit(2);
  }
  const [x, y, w, h] = crop;
  let [lo, hi] = one("--levels")?.split(",").map(Number) ?? [NaN, NaN];
  if (isNaN(lo) || isNaN(hi)) {
    const part = [];
    for (let yy = y; yy < y + h; yy++) part.push(...lineOf(pic, x, yy, x + w - 1, yy).flat());
    lo = Math.min(...part) - 2;
    hi = Math.max(...part) + 2;
  }
  writeFileSync(
    out,
    encodePng(cropOf(pic, x, y, w, h, Number(one("--zoom") ?? 5), lo, hi), (raw) => deflateSync(raw)),
  );
  console.log(JSON.stringify({ crop: out, from: [x, y, w, h], levels: [lo, hi] }));
}

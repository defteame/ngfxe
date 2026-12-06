// SPDX-License-Identifier: MPL-2.0
// A developer's dither tiles (`./ditherSettings.ts` is the setting, `./dither.ts` the default tile): for a kind and an
// amount, what each stage pixel is moved by (whole levels of 255, mean zero), and the two pictures the sheet lays for
// it, one adding and one subtracting. Each is made once when asked for; the default uses the committed file.
//
// A pixel moves by whole levels (a page's layers are 8 bits: half a level does not survive the blend), so an amount is
// a tile cut into more or fewer levels, not a fainter one: each pixel has a rank (`unitOf`: 0 ≤ r < 1), the tile's
// level there is ⌊r · k⌋, and a pixel moves by the difference of the tile and itself half a tile along. k = 3 is the
// default dither exactly (-2..+2); the amount is the mean distance moved as a share of the default's (`spread`), and
// `cutFor` finds the k for it: 1 for none, 3 for the default, about 5.5 for twice.
//
// The kinds differ in rank order: `blue`, the default blue noise (void-and-cluster: no clumps or grain); `white`, a
// shuffle, as random noise is (it clumps); `ordered`, an 8 × 8 Bayer matrix; `coarse`, the blue tile laid at twice the
// size; `none`. Each kind is cut where it moves a pixel as far on the mean as the default does at that amount.
//
// The ordered kind's second tile is its complement (rank 1 − r), not a shifted copy: an 8-pixel weave repeats every 8
// pixels, and any other shift is so alike that most pixels of a row moved by nothing (measured: a run of 155 px of one
// colour on Minimal's floor at 2 dppx, runs of 7 along every light). Against its complement a pixel moves by ⌊r · k⌋ −
// ⌊(1 − r) · k⌋, rising with its rank: the textbook ordered dither, mean zero, every row holding every step.
//
// Pure arithmetic (`Stage.tsx` makes the pictures' addresses).

import { seeded } from "../../shared/lib/random";
import { blueNoise, greyPng, SEED, TILE } from "./dither";
import type { DitherKind } from "./ditherSettings";

/** The mean distance between the levels of two random pixels of a tile cut into `k` levels (`k` ≥ 1, not only whole: ⌊r
 *  · k⌋ of a uniform r, the top level taking what is left). */
export function spread(k: number): number {
  if (!(k > 1)) return 0;
  const top = Math.ceil(k) - 1;
  const last = 1 - top / k;
  // between two whole levels; and between a whole level and the top one
  return (top * top * top - top) / (3 * k * k) + (last * top * (top + 1)) / k;
}

/** The default: three levels in equal parts. */
export const SPREAD_TODAY = spread(3);

/** The cut that moves a pixel `amount` times as far as the default, on the mean. */
export function cutFor(amount: number): number {
  const want = Math.max(0, amount) * SPREAD_TODAY;
  if (want <= 0) return 1;
  let lo = 1;
  let hi = 3;
  while (spread(hi) < want) hi *= 2;
  for (let i = 0; i < 60; i++) {
    const mid = (lo + hi) / 2;
    if (spread(mid) < want) lo = mid;
    else hi = mid;
  }
  // whole numbers exactly where meant (the default's three)
  const k = (lo + hi) / 2;
  return Math.abs(k - Math.round(k)) < 1e-9 ? Math.round(k) : k;
}

/** The Bayer matrix's side; a pixel's place in it is 0..63, each once. */
const BAYER = 8;
export function bayer(x: number, y: number): number {
  let v = 0;
  for (let i = 0; i < 3; i++) {
    const xb = (x >> i) & 1;
    const yb = (y >> i) & 1;
    v = (v << 2) | ((xb ^ yb) << 1) | yb;
  }
  return v;
}

/** How far a kind's second tile lies from the first, pixels across and down: half a tile, as the sheet lays the default
 *  (the ordered kind's second is its complement instead, lying on it). */
export function shiftOf(kind: DitherKind, side = TILE): readonly [number, number] {
  return kind === "ordered" ? [0, 0] : [side / 2, side / 2];
}

const kept = new Map<string, Float64Array>();

/** Every pixel's rank in the kind's order, 0 ≤ r < 1, row by row; made once per kind and side. */
export function unitOf(kind: DitherKind, side = TILE): Float64Array {
  // the coarse grain is the fine one, laid larger
  const order = kind === "coarse" ? "blue" : kind;
  const key = `${order}/${side}`;
  const had = kept.get(key);
  if (had) return had;
  const n = side * side;
  const unit = new Float64Array(n);
  if (order === "blue") {
    blueNoise(side, SEED).forEach((r, p) => {
      unit[p] = r / n;
    });
  } else if (order === "white") {
    // a seeded Fisher–Yates shuffle of the ranks: the same tile on every machine
    const rank = Uint16Array.from({ length: n }, (_, i) => i);
    const rnd = seeded(SEED ^ 0x5bd1e995);
    for (let i = n - 1; i > 0; i--) {
      const j = Math.floor(rnd() * (i + 1));
      const a = rank[i] ?? 0;
      rank[i] = rank[j] ?? 0;
      rank[j] = a;
    }
    rank.forEach((r, p) => {
      unit[p] = r / n;
    });
  } else if (order === "ordered") {
    for (let y = 0; y < side; y++) {
      for (let x = 0; x < side; x++) unit[y * side + x] = (bayer(x % BAYER, y % BAYER) + 0.5) / (BAYER * BAYER);
    }
  }
  kept.set(key, unit);
  return unit;
}

/** What a kind cut into `k` levels moves each pixel by, levels of 255, row by row: the tile's level less its level
 *  `shiftOf` along (wrapping, so no seam); for the ordered kind, its level less its complement's. */
export function offsetsAt(kind: DitherKind, k: number, side = TILE): Int8Array {
  const out = new Int8Array(side * side);
  if (kind === "none" || !(k > 1)) return out;
  const unit = unitOf(kind, side);
  const rank = (x: number, y: number) => unit[(((y % side) + side) % side) * side + (((x % side) + side) % side)] ?? 0;
  if (kind === "ordered") {
    for (let p = 0; p < side * side; p++) {
      const r = unit[p] ?? 0;
      out[p] = Math.floor(r * k) - Math.floor((1 - r) * k);
    }
    return out;
  }
  const [sx, sy] = shiftOf(kind, side);
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++)
      out[y * side + x] = Math.floor(rank(x - sx, y - sy) * k) - Math.floor(rank(x, y) * k);
  }
  return out;
}

/** How far a tile's pixels move on the mean, levels of 255. */
export function meanMove(d: Int8Array): number {
  let sum = 0;
  for (const v of d) sum += Math.abs(v);
  return d.length === 0 ? 0 : sum / d.length;
}

/** What a kind and amount move each pixel by: the default order at the amount's cut (at 1, the default tile exactly);
 *  another order at the smallest cut that moves a pixel as far on the mean. */
export function offsetsOf(kind: DitherKind, amount: number, side = TILE): Int8Array {
  if (kind === "none") return new Int8Array(side * side);
  const k = cutFor(amount);
  if (kind === "blue" || kind === "coarse" || k <= 1) return offsetsAt(kind, k, side);
  const want = meanMove(offsetsAt("blue", k, side));
  let lo = 1;
  let hi = Math.max(2, k);
  while (meanMove(offsetsAt(kind, hi, side)) < want && hi < 256) hi *= 2;
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2;
    if (meanMove(offsetsAt(kind, mid, side)) < want) lo = mid;
    else hi = mid;
  }
  return offsetsAt(kind, hi, side);
}

/** A dither's two pictures, `plus` (levels added) and `minus` (levels taken away), greyscale PNGs whose greys are the
 *  levels; a pixel is in one at most. `gain` multiplies every level (*Exaggerate ×20*, for looking only), clamped to
 *  0..255, so the mean is no longer zero where a level is clamped. */
export function ditherPngs(
  kind: DitherKind,
  amount: number,
  gain = 1,
  side = TILE,
): { plus: Uint8Array; minus: Uint8Array } {
  const d = offsetsOf(kind, amount, side);
  const level = (v: number) => Math.min(255, Math.max(0, v * gain));
  return {
    plus: greyPng(
      side,
      Uint8Array.from(d, (v) => level(v)),
    ),
    minus: greyPng(
      side,
      Uint8Array.from(d, (v) => level(-v)),
    ),
  };
}

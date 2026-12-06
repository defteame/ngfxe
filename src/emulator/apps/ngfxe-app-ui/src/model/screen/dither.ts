// SPDX-License-Identifier: MPL-2.0
// The stage's dither: a tile of fine static noise laid under the stage's gradients, so an 8-bit display shows no bands.
// `scripts/dither.mjs` writes `src/styles/dither.png` from this module, and the unit test holds the file to it: a blue
// noise rank of every pixel of a tiling square (Ulichney's void-and-cluster, distances wrapped round the edges, so no
// seam), cut into a few levels and written as a small indexed PNG whose greys are the levels themselves (0, 1, 2 of
// 255).
//
// `.stage-dither` lays the tile twice over the stage's colour: once adding its levels (`screen` on a dark stage,
// `color-dodge` on a light one), once half a tile along subtracting them (`difference`). A pixel moves by -2..+2 levels
// and the mean does not move. Blue noise has little energy at the low frequencies the eye sees as grain, so at this
// amplitude it shows no texture and a band's edge is lost in it.
//
// Pure arithmetic, no page or Node here: the script and the test bring their own files.

// the extension: `scripts/dither.mjs` runs this module under Node
import { seeded } from "../../shared/lib/random.ts";

/** The tile's side, device pixels (the sheet sizes it so). */
export const TILE = 64;
/** The tile's levels, 0..LEVELS-1, as many pixels of each. */
export const LEVELS = 3;
/** The seed of the committed tile. */
export const SEED = 0x6e67_6678;

/** A blue-noise rank for each pixel of a `side` × `side` tile, 0..side²-1, each once (void-and-cluster, R. Ulichney,
 *  "The void-and-cluster method for dither array generation", 1993): at any threshold the pixels below it are spread as
 *  evenly as can be. "Tightness" is a Gaussian's sum over the pixels set, wrapped round the edges. */
export function blueNoise(side: number, seed: number): Uint16Array {
  const n = side * side;
  const sigma = 1.5;
  // the Gaussian round one pixel for every offset (wrapped): what a set pixel adds to every other's tightness
  const kernel = new Float64Array(n);
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) {
      const dx = Math.min(x, side - x);
      const dy = Math.min(y, side - y);
      kernel[y * side + x] = Math.exp(-(dx * dx + dy * dy) / (2 * sigma * sigma));
    }
  }
  const set = new Uint8Array(n);
  const energy = new Float64Array(n);
  const put = (p: number, on: boolean) => {
    set[p] = on ? 1 : 0;
    const px = p % side;
    const py = (p - px) / side;
    const sign = on ? 1 : -1;
    for (let y = 0; y < side; y++) {
      const ky = ((y - py + side) % side) * side;
      const row = y * side;
      for (let x = 0; x < side; x++) {
        energy[row + x] = (energy[row + x] ?? 0) + sign * (kernel[ky + ((x - px + side) % side)] ?? 0);
      }
    }
  };
  /** The tightest cluster among the set pixels (`want` 1), or the largest void among the others (`want` 0). */
  const extreme = (want: 0 | 1): number => {
    let best = -1;
    let at = want === 1 ? -Infinity : Infinity;
    for (let p = 0; p < n; p++) {
      if (set[p] !== want) continue;
      const e = energy[p] ?? 0;
      if (want === 1 ? e > at : e < at) {
        at = e;
        best = p;
      }
    }
    return best;
  };

  // a tenth of the pixels at random, then spread: the tightest cluster moved to the largest void until they agree
  const rnd = seeded(seed);
  const first = Math.max(1, Math.floor(n / 10));
  for (let placed = 0; placed < first;) {
    const p = Math.floor(rnd() * n);
    if (set[p] === 1) continue;
    put(p, true);
    placed++;
  }
  for (;;) {
    const cluster = extreme(1);
    put(cluster, false);
    const hole = extreme(0);
    if (hole === cluster) {
      put(cluster, true);
      break;
    }
    put(hole, true);
  }
  const start = set.slice();
  const rank = new Uint16Array(n);
  // the first pixels' ranks, from the last down: the tightest cluster first
  for (let r = first - 1; r >= 0; r--) {
    const p = extreme(1);
    put(p, false);
    rank[p] = r;
  }
  // the rest: the first pixels back, then the largest void filled, one rank per pixel
  for (let p = 0; p < n; p++) if (start[p] === 1) put(p, true);
  for (let r = first; r < n; r++) {
    const p = extreme(0);
    put(p, true);
    rank[p] = r;
  }
  return rank;
}

/** The tile's pixels, row by row: each `0..levels-1`, as many of each (the rank in `levels` equal parts). */
export function ditherTile(side = TILE, levels = LEVELS, seed = SEED): Uint8Array {
  const rank = blueNoise(side, seed);
  return Uint8Array.from(rank, (r) => Math.floor((r * levels) / (side * side)));
}

const CRC = (() => {
  const t = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[i] = c >>> 0;
  }
  return t;
})();

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const b of bytes) c = (CRC[(c ^ b) & 0xff] ?? 0) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function adler32(bytes: Uint8Array): number {
  let a = 1;
  let b = 0;
  for (const v of bytes) {
    a = (a + v) % 65521;
    b = (b + a) % 65521;
  }
  return ((b << 16) | a) >>> 0;
}

function u32(v: number): number[] {
  return [(v >>> 24) & 0xff, (v >>> 16) & 0xff, (v >>> 8) & 0xff, v & 0xff];
}

function chunk(type: string, data: number[]): number[] {
  const body = [0, 1, 2, 3].map((i) => type.charCodeAt(i)).concat(data);
  return [...u32(data.length), ...body, ...u32(crc32(Uint8Array.from(body)))];
}

/** A `side` × `side` indexed PNG of `values` (each `0..3`), two bits a pixel, its palette the greys 0..3 of 255 (so a
 *  pixel's colour is its value), its data stored uncompressed (noise does not compress): no library, the same bytes
 *  everywhere. */
export function tilePng(side: number, values: Uint8Array): Uint8Array {
  if (side % 4 !== 0 || values.length !== side * side) throw new Error("a tile's side is a multiple of 4");
  const raw: number[] = [];
  for (let y = 0; y < side; y++) {
    raw.push(0); // the row's filter: none
    for (let x = 0; x < side; x += 4) {
      const at = y * side + x;
      const v = (i: number) => (values[at + i] ?? 0) & 3;
      raw.push((v(0) << 6) | (v(1) << 4) | (v(2) << 2) | v(3));
    }
  }
  // zlib: its header, one stored block, the data's Adler-32
  const len = raw.length;
  if (len > 0xffff) throw new Error("a tile's data is one stored block");
  const z = [0x78, 0x01, 0x01, len & 0xff, len >>> 8, ~len & 0xff, (~len >>> 8) & 0xff, ...raw];
  z.push(...u32(adler32(Uint8Array.from(raw))));
  return Uint8Array.from([
    0x89,
    0x50,
    0x4e,
    0x47,
    0x0d,
    0x0a,
    0x1a,
    0x0a,
    ...chunk("IHDR", [...u32(side), ...u32(side), 2, 3, 0, 0, 0]),
    ...chunk("PLTE", [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3]),
    ...chunk("IDAT", z),
    ...chunk("IEND", []),
  ]);
}

/** A `side` × `side` greyscale PNG of `values` (each `0..255`), eight bits a pixel, stored as `tilePng`'s: the
 *  developer's dither tiles (`./ditherTiles.ts`), whose levels may pass three. */
export function greyPng(side: number, values: Uint8Array): Uint8Array {
  if (values.length !== side * side) throw new Error("a tile is its side squared");
  const raw: number[] = [];
  for (let y = 0; y < side; y++) {
    raw.push(0); // the row's filter: none
    for (let x = 0; x < side; x++) raw.push(values[y * side + x] ?? 0);
  }
  const len = raw.length;
  if (len > 0xffff) throw new Error("a tile's data is one stored block");
  const z = [0x78, 0x01, 0x01, len & 0xff, len >>> 8, ~len & 0xff, (~len >>> 8) & 0xff, ...raw];
  z.push(...u32(adler32(Uint8Array.from(raw))));
  return Uint8Array.from([
    0x89,
    0x50,
    0x4e,
    0x47,
    0x0d,
    0x0a,
    0x1a,
    0x0a,
    ...chunk("IHDR", [...u32(side), ...u32(side), 8, 0, 0, 0, 0]),
    ...chunk("IDAT", z),
    ...chunk("IEND", []),
  ]);
}

/** The committed tile's bytes (`src/styles/dither.png`). */
export function ditherPng(): Uint8Array {
  return tilePng(TILE, ditherTile());
}

/** What the sheet's two layers make of the tile at a pixel: its level less its level half a tile along and down
 *  (`.stage-dither`'s second layer), the change of the stage's colour there, levels of 255. */
export function ditherOffset(tile: Uint8Array, side: number, x: number, y: number): number {
  const at = (px: number, py: number) =>
    tile[(((py % side) + side) % side) * side + (((px % side) + side) % side)] ?? 0;
  return at(x, y) - at(x - side / 2, y - side / 2);
}

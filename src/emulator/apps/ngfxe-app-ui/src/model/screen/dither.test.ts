// SPDX-License-Identifier: MPL-2.0
// The stage's dither tile: a tile of three levels in equal parts, blue noise, seamless; what the sheet's two layers
// make of it (-2..+2 levels round the stage's colour, the mean unchanged); its PNG, and the committed file held to it.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { blueNoise, ditherOffset, ditherPng, ditherTile, LEVELS, SEED, TILE, tilePng } from "./dither";

const tile = ditherTile();
const at = (x: number, y: number) => tile[(((y % TILE) + TILE) % TILE) * TILE + (((x % TILE) + TILE) % TILE)] ?? -1;

describe("the dither's tile", () => {
  it("ranks every pixel once", () => {
    const rank = blueNoise(16, 7);
    expect([...rank].sort((a, b) => a - b)).toEqual(Array.from({ length: 256 }, (_, i) => i));
    // the same seed, the same tile; another seed, another
    expect([...blueNoise(16, 7)]).toEqual([...rank]);
    expect([...blueNoise(16, 8)]).not.toEqual([...rank]);
  });

  it("has three levels, as many pixels of each", () => {
    expect(tile).toHaveLength(TILE * TILE);
    const counts = [0, 0, 0];
    for (const v of tile) counts[v] = (counts[v] ?? 0) + 1;
    expect(counts.reduce((a, b) => a + b, 0)).toBe(TILE * TILE);
    for (const c of counts) expect(Math.abs(c - (TILE * TILE) / LEVELS)).toBeLessThanOrEqual(1);
  });

  it("is blue noise: the first tenth of its ranks are spread, none beside another — round the tile's edges too", () => {
    const rank = blueNoise(TILE, SEED);
    const first = new Set<number>();
    rank.forEach((r, p) => {
      if (r < (TILE * TILE) / 10) first.add(p);
    });
    let touching = 0;
    for (const p of first) {
      const x = p % TILE;
      const y = (p - x) / TILE;
      for (const [dx, dy] of [
        [1, 0],
        [0, 1],
      ] as const) {
        if (first.has(((y + dy) % TILE) * TILE + ((x + dx) % TILE))) touching++;
      }
    }
    expect(touching).toBe(0);
  });

  it("has little at low frequencies: a 16 × 16 block's mean stands within a twentieth of a level of the tile's", () => {
    const mean = tile.reduce((a, b) => a + b, 0) / tile.length;
    for (let by = 0; by < TILE; by += 16) {
      for (let bx = 0; bx < TILE; bx += 16) {
        let sum = 0;
        for (let y = 0; y < 16; y++) for (let x = 0; x < 16; x++) sum += at(bx + x, by + y);
        expect(Math.abs(sum / 256 - mean)).toBeLessThan(0.05);
      }
    }
  });

  it("tiles without a seam: a pixel and the one beside it differ as often across the tile's edge as inside it", () => {
    const same = (x: number) => {
      let n = 0;
      for (let y = 0; y < TILE; y++) if (at(x, y) === at(x + 1, y)) n++;
      return n / TILE;
    };
    const inside = Array.from({ length: TILE - 1 }, (_, x) => same(x));
    const mean = inside.reduce((a, b) => a + b, 0) / inside.length;
    // white noise of three levels would agree a third of the time; blue noise, whose neighbours avoid each other, less
    expect(mean).toBeLessThan(0.3);
    expect(same(TILE - 1)).toBeLessThanOrEqual(Math.max(...inside));
  });
});

describe("what the sheet makes of the tile", () => {
  it("moves a pixel by -2..+2 levels and the mean by nothing", () => {
    const seen = new Map<number, number>();
    let sum = 0;
    for (let y = 0; y < TILE; y++) {
      for (let x = 0; x < TILE; x++) {
        const d = ditherOffset(tile, TILE, x, y);
        seen.set(d, (seen.get(d) ?? 0) + 1);
        sum += d;
      }
    }
    expect([...seen.keys()].sort((a, b) => a - b)).toEqual([-2, -1, 0, 1, 2]);
    expect(sum).toBe(0);
    // most pixels within a level; no fewer than a twelfth at either end
    expect((seen.get(0) ?? 0) / tile.length).toBeGreaterThan(0.3);
    expect((seen.get(2) ?? 0) / tile.length).toBeGreaterThan(1 / 12);
    expect(seen.get(2)).toBe(seen.get(-2));
  });
});

describe("the tile's PNG", () => {
  it("is an indexed PNG of two bits a pixel whose greys are the levels themselves", () => {
    const png = ditherPng();
    expect([...png.subarray(0, 8)]).toEqual([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    // IHDR: the side twice, 2 bits, colour type 3 (indexed)
    expect(String.fromCharCode(...png.subarray(12, 16))).toBe("IHDR");
    expect([...png.subarray(16, 26)]).toEqual([0, 0, 0, TILE, 0, 0, 0, TILE, 2, 3]);
    // PLTE: 0, 1, 2, 3 of 255, grey
    expect(String.fromCharCode(...png.subarray(37, 41))).toBe("PLTE");
    expect([...png.subarray(41, 53)]).toEqual([0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3]);
    // its data stored: a row is its filter's byte and sixteen bytes of four pixels each
    const idat = 61 + 4;
    expect(String.fromCharCode(...png.subarray(61, 65))).toBe("IDAT");
    const row0 = png.subarray(idat + 7 + 1, idat + 7 + 17);
    const pixels = [...row0].flatMap((b) => [b >> 6, (b >> 4) & 3, (b >> 2) & 3, b & 3]);
    expect(pixels).toEqual([...tile.subarray(0, TILE)]);
    expect(png.length).toBeLessThan(1500);
    expect(() => tilePng(6, new Uint8Array(36))).toThrow();
  });

  it("is the committed file (`npm run dither` writes it)", () => {
    const kept = readFileSync(join(import.meta.dirname, "..", "..", "styles", "dither.png"));
    expect([...kept]).toEqual([...ditherPng()]);
  });
});

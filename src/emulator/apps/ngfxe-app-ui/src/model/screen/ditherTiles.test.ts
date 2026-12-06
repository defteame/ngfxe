// SPDX-License-Identifier: MPL-2.0
// A developer's dither: the setting kept and read back; an amount as a cut of the tile's order into levels (three at
// 100 %: the default tile exactly); each kind's tile; and the two pictures the sheet lays for one.

import { describe, expect, it } from "vitest";

import { ditherOffset, ditherTile, TILE } from "./dither";
import {
  DITHER_DEFAULT,
  DITHER_EXAGGERATION,
  DITHER_KINDS,
  DITHER_MAX,
  DITHER_WORDS,
  ditherAmount,
  ditherOf,
  isDefaultDither,
} from "./ditherSettings";
import {
  bayer,
  cutFor,
  ditherPngs,
  meanMove,
  offsetsAt,
  offsetsOf,
  shiftOf,
  spread,
  SPREAD_TODAY,
  unitOf,
} from "./ditherTiles";

describe("the dither's setting", () => {
  it("is today's unless set: the fine noise at 100 %", () => {
    expect(ditherOf(null, null)).toEqual({ kind: "blue", amount: 1 });
    expect(isDefaultDither(ditherOf(null, null))).toBe(true);
    expect(DITHER_KINDS[0]).toBe(DITHER_DEFAULT.kind);
    expect(isDefaultDither({ kind: "blue", amount: 0.95 })).toBe(false);
    expect(isDefaultDither({ kind: "white", amount: 1 })).toBe(false);
  });

  it("reads back a kind and a percentage; anything else is today's", () => {
    expect(ditherOf("ordered", "150")).toEqual({ kind: "ordered", amount: 1.5 });
    expect(ditherOf("none", "0")).toEqual({ kind: "none", amount: 0 });
    expect(ditherOf("grain", "abc")).toEqual({ kind: "blue", amount: 1 });
    expect(ditherOf("coarse", "900")).toEqual({ kind: "coarse", amount: DITHER_MAX });
    expect(ditherAmount(0.524)).toBe(0.5);
    expect(ditherAmount(-1)).toBe(0);
  });

  it("names every kind, with what it is good for", () => {
    for (const k of DITHER_KINDS) {
      expect(DITHER_WORDS[k].name.length).toBeGreaterThan(3);
      expect(DITHER_WORDS[k].line.length).toBeGreaterThan(10);
    }
    expect(new Set(DITHER_KINDS.map((k) => DITHER_WORDS[k].name)).size).toBe(DITHER_KINDS.length);
  });
});

describe("an amount as a cut", () => {
  it("is three levels at 100 %, none at 0, and grows with the amount", () => {
    expect(cutFor(1)).toBe(3);
    expect(cutFor(0)).toBe(1);
    expect(spread(1)).toBe(0);
    expect(SPREAD_TODAY).toBeCloseTo(8 / 9, 12);
    // whole cuts: equal parts
    expect(spread(2)).toBeCloseTo(0.5, 12);
    expect(spread(5)).toBeCloseTo(1.6, 12);
    let before = 1;
    for (const a of [0.05, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2]) {
      const k = cutFor(a);
      expect(k).toBeGreaterThan(before);
      expect(spread(k)).toBeCloseTo(a * SPREAD_TODAY, 6);
      before = k;
    }
  });
});

describe("a kind's tile", () => {
  const sum = (d: Int8Array) => d.reduce((a, b) => a + b, 0);

  it("is today's tile exactly for the fine noise at 100 %", () => {
    const today = ditherTile();
    const d = offsetsOf("blue", 1);
    // as the sheet lays today's tile: added half a tile along, taken away in place (`ditherOffset` is that
    // difference the other way round)
    for (let y = 0; y < TILE; y += 3) {
      for (let x = 0; x < TILE; x += 3) expect(d[y * TILE + x]).toBe(0 - ditherOffset(today, TILE, x, y));
    }
    expect(Math.min(...d)).toBe(-2);
    expect(Math.max(...d)).toBe(2);
  });

  it("moves no kind's mean: what is added is taken away elsewhere", () => {
    for (const kind of DITHER_KINDS) {
      for (const amount of [0.25, 1, 2]) expect(sum(offsetsOf(kind, amount))).toBe(0);
    }
  });

  it("moves a pixel as far, on the mean, for every kind at an amount — more at a larger one, none at none", () => {
    for (const amount of [0.5, 1, 2]) {
      const blue = meanMove(offsetsOf("blue", amount));
      expect(blue).toBeGreaterThan(0);
      for (const kind of ["white", "ordered", "coarse"] as const) {
        const move = meanMove(offsetsOf(kind, amount));
        // the smallest cut that moves as far: never less, and — a weave's steps are coarse — within a fifth more
        expect(move).toBeGreaterThanOrEqual(blue);
        expect(move).toBeLessThan(blue * 1.2);
      }
    }
    expect(meanMove(offsetsOf("blue", 2))).toBeGreaterThan(1.9 * meanMove(offsetsOf("blue", 1)));
    expect(meanMove(offsetsOf("blue", 0.5))).toBeLessThan(0.55 * meanMove(offsetsOf("blue", 1)));
    for (const kind of DITHER_KINDS) expect(meanMove(offsetsOf(kind, 0))).toBe(0);
    expect(meanMove(offsetsOf("none", 2))).toBe(0);
  });

  it("orders the weave by a Bayer matrix: 0..63, each once in 8 × 8", () => {
    const seen = new Set<number>();
    for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) seen.add(bayer(x, y));
    expect([...seen].sort((a, b) => a - b)).toEqual(Array.from({ length: 64 }, (_, i) => i));
    expect([bayer(0, 0), bayer(1, 0), bayer(0, 1), bayer(1, 1)].map((v) => v >> 4)).toEqual([0, 2, 3, 1]);
    // its second tile is its complement, lying on it (a copy shifted along would be too like it: below)
    expect(shiftOf("ordered")).toEqual([0, 0]);
    expect(shiftOf("blue")).toEqual([TILE / 2, TILE / 2]);
    expect(meanMove(offsetsAt("ordered", 3))).toBeGreaterThan(0);
    // the same every 8 pixels
    const d = offsetsOf("ordered", 1);
    expect(d[0]).toBe(d[8]);
    expect(d[5 * TILE + 3]).toBe(d[13 * TILE + 11]);
    // a pixel moves by more the higher its rank: the ordered dither (its least rank down, its greatest up)
    const at = (b: number) => {
      for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) if (bayer(x, y) === b) return d[y * TILE + x] ?? 0;
      return 0;
    };
    for (let b = 1; b < 64; b++) expect(at(b)).toBeGreaterThanOrEqual(at(b - 1));
    expect(at(0)).toBeLessThan(0);
    expect(at(63)).toBeGreaterThan(0);
  });

  it("leaves no row and no column of a tile unmoved (the measure found rows of the stage left undithered)", () => {
    for (const kind of ["blue", "white", "ordered", "coarse"] as const) {
      for (const amount of [0.5, 1, 2]) {
        const d = offsetsOf(kind, amount);
        for (let i = 0; i < TILE; i++) {
          let row = 0;
          let column = 0;
          for (let j = 0; j < TILE; j++) {
            row += Math.abs(d[i * TILE + j] ?? 0);
            column += Math.abs(d[j * TILE + i] ?? 0);
          }
          // at least a quarter of what the whole moves, on the mean — a weave at less than today's amount moves
          // only its least and greatest ranks, which a Bayer matrix keeps in its even columns: its odd columns rest
          expect(row / TILE, `${kind} ${amount} row ${i}`).toBeGreaterThan(meanMove(d) / 4);
          if (kind !== "ordered" || amount >= 1)
            expect(column / TILE, `${kind} ${amount} column ${i}`).toBeGreaterThan(meanMove(d) / 4);
        }
      }
    }
  });

  it("gives every pixel a place in the order, and the coarse grain the fine one's (the sheet lays it larger)", () => {
    for (const kind of ["blue", "white", "ordered"] as const) {
      const unit = unitOf(kind);
      expect(unit).toHaveLength(TILE * TILE);
      expect(Math.min(...unit)).toBeGreaterThanOrEqual(0);
      expect(Math.max(...unit)).toBeLessThan(1);
    }
    expect(unitOf("coarse")).toBe(unitOf("blue"));
    expect([...unitOf("white")]).not.toEqual([...unitOf("blue")]);
    // the plain noise clumps where the fine noise does not: its 16 × 16 blocks' means stand further apart
    const blocks = (d: Int8Array) => {
      let worst = 0;
      for (let by = 0; by < TILE; by += 16) {
        for (let bx = 0; bx < TILE; bx += 16) {
          let s = 0;
          for (let y = 0; y < 16; y++) for (let x = 0; x < 16; x++) s += d[(by + y) * TILE + bx + x] ?? 0;
          worst = Math.max(worst, Math.abs(s / 256));
        }
      }
      return worst;
    };
    expect(blocks(offsetsOf("white", 1))).toBeGreaterThan(blocks(offsetsOf("blue", 1)));
  });

  it("makes two pictures, greyscale PNGs whose greys are the levels: a pixel in one of them at most", () => {
    const { plus, minus } = ditherPngs("white", 2);
    for (const png of [plus, minus]) {
      expect([...png.subarray(0, 8)]).toEqual([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
      // IHDR: the side twice, 8 bits, colour type 0 (greyscale)
      expect([...png.subarray(16, 26)]).toEqual([0, 0, 0, TILE, 0, 0, 0, TILE, 8, 0]);
    }
    // the stored rows: a filter's byte, then a byte a pixel
    const pixels = (png: Uint8Array, row: number) => {
      const data = 8 + 25 + 8 + 7;
      const at = data + row * (TILE + 1) + 1;
      return [...png.subarray(at, at + TILE)];
    };
    const d = offsetsOf("white", 2);
    for (const row of [0, 17, 63]) {
      const want = [...d.subarray(row * TILE, (row + 1) * TILE)];
      expect(pixels(plus, row)).toEqual(want.map((v) => Math.max(0, v)));
      expect(pixels(minus, row)).toEqual(want.map((v) => Math.max(0, -v)));
    }
  });

  it("draws a dither twenty times stronger for looking only, held to a picture's range (Exaggerate ×20)", () => {
    expect(DITHER_EXAGGERATION).toBe(20);
    /** A stored PNG's row `row`: a byte a pixel (the test above). */
    const pixels = (png: Uint8Array, row: number) => {
      const at = 8 + 25 + 8 + 7 + row * (TILE + 1) + 1;
      return [...png.subarray(at, at + TILE)];
    };
    for (const [kind, amount] of [
      ["blue", 1],
      ["white", 0.5],
      ["ordered", 2],
      ["coarse", 1.5],
    ] as const) {
      // a gain of 1 is the pictures as they were
      expect(ditherPngs(kind, amount, 1)).toEqual(ditherPngs(kind, amount));
      const { plus, minus } = ditherPngs(kind, amount, DITHER_EXAGGERATION);
      const d = offsetsOf(kind, amount);
      for (const row of [0, 31, 63]) {
        const want = [...d.subarray(row * TILE, (row + 1) * TILE)];
        expect(pixels(plus, row)).toEqual(want.map((v) => Math.min(255, Math.max(0, v * 20))));
        expect(pixels(minus, row)).toEqual(want.map((v) => Math.min(255, Math.max(0, -v * 20))));
      }
    }
    // today's tile ×20: its two levels' steps of ±1 and ±2 are 20 and 40 levels
    const today = ditherPngs("blue", 1, DITHER_EXAGGERATION);
    const levels = new Set(Array.from({ length: TILE }, (_, r) => pixels(today.plus, r)).flat());
    expect(levels).toEqual(new Set([0, 20, 40]));
    // a gain no level fits is held to the range: 255 at most, never wrapped round
    const held = ditherPngs("blue", 2, 300);
    const rows = [0, 1, 2, 3].flatMap((r) => pixels(held.plus, r));
    expect(Math.max(...rows)).toBe(255);
    expect(rows.every((v) => v === 0 || v === 255)).toBe(true);
    // none is nothing, however strong
    const none = ditherPngs("none", 2, DITHER_EXAGGERATION);
    expect(pixels(none.plus, 10).every((v) => v === 0)).toBe(true);
  });
});

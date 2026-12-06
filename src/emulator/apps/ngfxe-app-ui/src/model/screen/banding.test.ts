// SPDX-License-Identifier: MPL-2.0
// The banding measure on a gradient made here: an 8-bit ramp shows long runs of one colour; the stage's dither over it
// (the tile's two layers, as the sheet lays them) leaves runs of a pixel or two and the mean where it was. And a
// screenshot's PNG read and written, whatever its rows' filters.

import { deflateSync, inflateSync } from "node:zlib";

import { describe, expect, it } from "vitest";

import {
  cropOf,
  decodePng,
  encodePng,
  lineOf,
  meanOf,
  meanShift,
  pixel,
  runsOf,
  type Picture,
  type Rgb,
} from "./banding";
import { ditherOffset, ditherTile, TILE } from "./dither";

/** A stage's gradient as a display has it: `levels` levels of grey over `width` pixels from `from`, each row alike. */
function ramp(width: number, height: number, from: number, levels: number, dither: boolean): Picture {
  const tile = ditherTile();
  const rgb = new Uint8Array(width * height * 3);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const smooth = from + (levels * x) / width;
      const v = Math.round(smooth) + (dither ? ditherOffset(tile, TILE, x, y) : 0);
      rgb.fill(Math.min(255, Math.max(0, v)), (y * width + x) * 3, (y * width + x) * 3 + 3);
    }
  }
  return { width, height, rgb };
}

describe("the runs along a line", () => {
  it("are long on a banded ramp: a band a level", () => {
    const pic = ramp(600, 8, 20, 12, false);
    const r = runsOf(lineOf(pic, 0, 4, 599, 4));
    expect(r.pixels).toBe(600);
    expect(r.runs).toBe(13);
    expect(r.span).toBe(12);
    expect(r.colours).toBe(13);
    expect(r.longest).toBe(50);
    expect(r.median).toBe(50);
    expect(r.typical).toBe(50);
  });

  it("are a pixel or two under the dither, and the mean has not moved by a level", () => {
    const plain = ramp(600, 80, 20, 12, false);
    const dithered = ramp(600, 80, 20, 12, true);
    for (const y of [0, 17, 40, 79]) {
      const before = lineOf(plain, 0, y, 599, y);
      const after = lineOf(dithered, 0, y, 599, y);
      const r = runsOf(after);
      expect(r.longest).toBeLessThanOrEqual(8);
      expect(r.median).toBe(1);
      expect(r.typical).toBeLessThanOrEqual(2);
      expect(meanShift(before, after)).toBeLessThan(0.25);
    }
    // down a band too (a column of one level before)
    const column = runsOf(lineOf(dithered, 300, 0, 300, 79));
    expect(runsOf(lineOf(plain, 300, 0, 300, 79)).longest).toBe(80);
    expect(column.longest).toBeLessThanOrEqual(8);
  });

  it("count a line of one colour as one run, and an empty one as none", () => {
    const flat: Rgb[] = Array.from({ length: 40 }, () => [6, 7, 10] as const);
    expect(runsOf(flat)).toEqual({ pixels: 40, runs: 1, longest: 40, median: 40, typical: 40, colours: 1, span: 0 });
    expect(runsOf([])).toEqual({ pixels: 0, runs: 0, longest: 0, median: 0, typical: 0, colours: 0, span: 0 });
    expect(meanOf(flat)).toEqual([6, 7, 10]);
    // a run is of one colour in all three channels: a change of blue alone ends it
    expect(
      runsOf([
        [1, 1, 1],
        [1, 1, 2],
        [1, 1, 2],
      ]).runs,
    ).toBe(2);
  });
});

/** A picture's rows as a PNG's data, every row filtered by `filter` (the PNG specification's five). */
function filtered(pic: Picture, channels: 3 | 4, filter: number): Uint8Array {
  const stride = pic.width * channels;
  const out = new Uint8Array(pic.height * (stride + 1));
  let before = new Uint8Array(stride);
  for (let y = 0; y < pic.height; y++) {
    const row = new Uint8Array(stride);
    for (let x = 0; x < pic.width; x++) {
      row.set(pixel(pic, x, y), x * channels);
      if (channels === 4) row[x * 4 + 3] = 255;
    }
    out[y * (stride + 1)] = filter;
    for (let i = 0; i < stride; i++) {
      const a = i >= channels ? (row[i - channels] ?? 0) : 0;
      const b = before[i] ?? 0;
      const c = i >= channels ? (before[i - channels] ?? 0) : 0;
      const p = a + b - c;
      const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
      const predicted = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter] ?? 0;
      out[y * (stride + 1) + 1 + i] = ((row[i] ?? 0) - predicted) & 0xff;
    }
    before = row;
  }
  return out;
}

function pngOf(pic: Picture, channels: 3 | 4, filter: number): Uint8Array {
  const be = (v: number) => [(v >>> 24) & 0xff, (v >>> 16) & 0xff, (v >>> 8) & 0xff, v & 0xff];
  // the reader does not check a chunk's CRC: zeros stand for them
  const chunk = (type: string, data: Uint8Array) => [
    ...be(data.length),
    ...[0, 1, 2, 3].map((i) => type.charCodeAt(i)),
    ...data,
    0,
    0,
    0,
    0,
  ];
  return Uint8Array.from([
    0x89,
    0x50,
    0x4e,
    0x47,
    0x0d,
    0x0a,
    0x1a,
    0x0a,
    ...chunk("IHDR", Uint8Array.from([...be(pic.width), ...be(pic.height), 8, channels === 4 ? 6 : 2, 0, 0, 0])),
    ...chunk("IDAT", deflateSync(filtered(pic, channels, filter))),
    ...chunk("IEND", new Uint8Array(0)),
  ]);
}

describe("a picture's PNG", () => {
  const pic = ramp(37, 9, 100, 30, true);
  // a picture whose rows differ, so Up, Average and Paeth have something to undo
  for (let y = 0; y < pic.height; y++)
    for (let x = 0; x < pic.width; x++) pic.rgb[(y * pic.width + x) * 3 + 1] = (x * 7 + y * 31) & 0xff;

  it("is read whatever its rows' filters, with or without alpha", () => {
    for (const channels of [3, 4] as const) {
      for (const filter of [0, 1, 2, 3, 4]) {
        const read = decodePng(pngOf(pic, channels, filter), (z) => inflateSync(z));
        expect([read.width, read.height]).toEqual([37, 9]);
        expect([...read.rgb]).toEqual([...pic.rgb]);
      }
    }
  });

  it("is written and read back the same", () => {
    const png = encodePng(pic, (raw) => deflateSync(raw));
    expect([...decodePng(png, (z) => inflateSync(z)).rgb]).toEqual([...pic.rgb]);
  });

  it("refuses what is not a screenshot's", () => {
    expect(() => decodePng(Uint8Array.from([1, 2, 3]), (z) => z)).toThrow("not a PNG");
    const indexed = pngOf(pic, 3, 0);
    indexed[25] = 3;
    expect(() => decodePng(indexed, (z) => inflateSync(z))).toThrow("colour type 3");
  });

  it("is cropped, magnified and stretched for a report", () => {
    const crop = cropOf(pic, 4, 2, 3, 2, 5, 100, 130);
    expect([crop.width, crop.height]).toEqual([15, 10]);
    // a pixel is a square of 5, its level stretched from 100..130 to 0..255
    const [r] = pixel(pic, 4, 2);
    expect(pixel(crop, 0, 0)).toEqual(pixel(crop, 4, 4));
    expect(pixel(crop, 0, 0)[0]).toBe(Math.round(((r - 100) * 255) / 30));
    expect(pixel(crop, 5, 0)[0]).toBe(Math.round(((pixel(pic, 5, 2)[0] - 100) * 255) / 30));
  });

  it("gives a line its pixels: one a step of its longer side, its ends included", () => {
    expect(lineOf(pic, 0, 0, 36, 0)).toHaveLength(37);
    expect(lineOf(pic, 3, 0, 3, 8)).toHaveLength(9);
    expect(lineOf(pic, 0, 0, 8, 8).map((_, i) => i)).toHaveLength(9);
    expect(lineOf(pic, 5, 5, 5, 5)).toEqual([pixel(pic, 5, 5), pixel(pic, 5, 5)]);
    // beyond the picture: its edge's pixel
    expect(pixel(pic, -4, 99)).toEqual(pixel(pic, 0, 8));
  });
});

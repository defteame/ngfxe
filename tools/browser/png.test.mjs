// SPDX-License-Identifier: MPL-2.0
// Tests of the drivers' PNG decoder (`./png.mjs`): 8-bit RGB and RGBA decoded exactly, row filters undone; palette,
// 16-bit and interlaced PNGs and non-PNG files refused; the encoder's PNG read back as it was written.
import assert from "node:assert/strict";
import { test } from "node:test";
import { crc32, deflateSync } from "node:zlib";

import { pngEncode, pngPixels } from "./png.mjs";

/// A PNG of `rows` (each a filter byte, then the row's bytes) with the given IHDR fields.
function png(w, h, rows, { depth = 8, type = 6, interlace = 0 } = {}) {
  const chunk = (kind, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(kind, "latin1"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = depth;
  ihdr[9] = type;
  ihdr[12] = interlace;
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(Buffer.from(rows.flat()))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

test("an RGBA PNG reads back pixel for pixel", () => {
  const { w, h, px } = pngPixels(png(2, 1, [[0, 1, 2, 3, 4, 5, 6, 7, 8]]));
  assert.deepEqual([w, h, [...px]], [2, 1, [1, 2, 3, 4, 5, 6, 7, 8]]);
});

test("an RGB PNG reads back opaque, a Sub filter undone", () => {
  // Sub: each byte after the first pixel is the difference from the byte one pixel before
  const { px } = pngPixels(png(2, 1, [[1, 10, 20, 30, 5, 5, 5]], { type: 2 }));
  assert.deepEqual([...px], [10, 20, 30, 255, 15, 25, 35, 255]);
});

test("a palette, a 16-bit or an interlaced PNG is refused by its field", () => {
  assert.throws(() => pngPixels(png(1, 1, [[0, 0]], { type: 3 })), /colour type 3/);
  assert.throws(() => pngPixels(png(1, 1, [[0, 0, 0, 0, 0, 0, 0, 0, 0]], { depth: 16 })), /bit depth 16/);
  assert.throws(() => pngPixels(png(1, 1, [[0, 0, 0, 0, 0]], { interlace: 1 })), /interlace method 1/);
});

test("a file that is no PNG is refused", () => {
  assert.throws(() => pngPixels(Buffer.from("GIF89a....")), /not a PNG/);
  assert.throws(() => pngPixels(Buffer.alloc(0)), /not a PNG/);
});

test("an encoded PNG reads back pixel for pixel", () => {
  const rgba = Buffer.from([1, 2, 3, 255, 4, 5, 6, 0, 7, 8, 9, 128, 250, 251, 252, 253, 0, 0, 0, 255, 9, 9, 9, 9]);
  const { w, h, px } = pngPixels(pngEncode(3, 2, rgba));
  assert.deepEqual([w, h, [...px]], [3, 2, [...rgba]]);
});

// SPDX-License-Identifier: MPL-2.0
// The cells the heavy load's scenes draw on their bottom eight rows (tests/midlets/rt-load: Scene.java), read from a
// PNG of the phone's screen at any scale: the scene, its frames, the guest milliseconds, its checksum, whether it
// is done or failed. With a PNG reader of its own (8-bit RGB or RGBA, not interlaced: what the CLI and Chrome write).
import { inflateSync } from "node:zlib";

/** A PNG's pixels (8-bit RGB or RGBA, not interlaced): width, height and a function giving (x, y)'s RGB. */
export function png(buf) {
  const width = buf.readUInt32BE(16);
  const height = buf.readUInt32BE(20);
  const depth = buf[24];
  const type = buf[25];
  if (depth !== 8 || (type !== 2 && type !== 6) || buf[28] !== 0) throw new Error("not an 8-bit RGB(A) PNG");
  const bpp = type === 6 ? 4 : 3;
  const parts = [];
  for (let o = 8; o < buf.length;) {
    const len = buf.readUInt32BE(o);
    const kind = buf.toString("ascii", o + 4, o + 8);
    if (kind === "IDAT") parts.push(buf.subarray(o + 8, o + 8 + len));
    o += 12 + len;
  }
  const raw = inflateSync(Buffer.concat(parts));
  const stride = width * bpp;
  const px = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    for (let i = 0; i < stride; i++) {
      const x = raw[y * (stride + 1) + 1 + i];
      const a = i >= bpp ? px[y * stride + i - bpp] : 0;
      const b = y > 0 ? px[(y - 1) * stride + i] : 0;
      const c = i >= bpp && y > 0 ? px[(y - 1) * stride + i - bpp] : 0;
      let v = x;
      if (f === 1) v = x + a;
      else if (f === 2) v = x + b;
      else if (f === 3) v = x + ((a + b) >> 1);
      else if (f === 4) {
        const p = a + b - c;
        const pa = Math.abs(p - a);
        const pb = Math.abs(p - b);
        const pc = Math.abs(p - c);
        v = x + (pa <= pb && pa <= pc ? a : pb <= pc ? b : c);
      }
      px[y * stride + i] = v & 0xff;
    }
  }
  return {
    width,
    height,
    rgb: (x, y) => [px[y * stride + x * bpp], px[y * stride + x * bpp + 1], px[y * stride + x * bpp + 2]],
  };
}

/** The heavy load's cells (Scene.java): null where the picture holds none. */
export function strip(p) {
  // each cell's middle, the picture at any scale (the page's screen need not be a whole multiple of the phone's), and
  // its brightness against the strip's own darkest and brightest: the page dims a screen whose light is off
  const level = (y, i) => {
    const [r, g, b] = p.rgb(Math.floor(((4 * i + 2.5) * p.width) / 128), Math.floor(((y + 0.5) * p.height) / 128));
    return r + g + b;
  };
  const rows = [122, 126].map((y) => Array.from({ length: 32 }, (_, i) => level(y, i)));
  const all = rows.flat();
  const lo = Math.min(...all);
  const hi = Math.max(...all);
  if (hi - lo < 60) return null;
  const bits = (v) => v.reduce((acc, x) => acc * 2 + (x * 2 > lo + hi ? 1 : 0), 0);
  const a = bits(rows[0]);
  const b = bits(rows[1]);
  if (Math.floor(a / 2 ** 28) !== 0xa || b % 4 !== 1) return null;
  return {
    scene: Math.floor(a / 2 ** 24) % 16,
    frames: a % 2 ** 24,
    ms: Math.floor(b / 2 ** 12),
    sum: Math.floor(b / 16) % 256,
    done: Math.floor(b / 8) % 2,
    failed: Math.floor(b / 4) % 2,
  };
}

/** How far one phone screen is from another, 0 the same to 255 the most: each picture made grey at the phone's 128 by
 *  128 (each cell the mean of its pixels, at any scale) and stretched to its own darkest and brightest, so a dimmed
 *  screen (its light off) reads as the lit one; the mean of the cells' differences over the rows `rows` keeps
 *  (`(y) => boolean`; every row when left out). */
export function screenDistance(p, q, rows = () => true) {
  const grey = (img) => {
    const g = new Float64Array(128 * 128);
    for (let y = 0; y < 128; y++) {
      const y0 = Math.floor((y * img.height) / 128);
      const y1 = Math.max(y0 + 1, Math.floor(((y + 1) * img.height) / 128));
      for (let x = 0; x < 128; x++) {
        const x0 = Math.floor((x * img.width) / 128);
        const x1 = Math.max(x0 + 1, Math.floor(((x + 1) * img.width) / 128));
        let sum = 0;
        for (let yy = y0; yy < y1; yy++) {
          for (let xx = x0; xx < x1; xx++) {
            const [r, gg, b] = img.rgb(xx, yy);
            sum += r + gg + b;
          }
        }
        g[y * 128 + x] = sum / (3 * (x1 - x0) * (y1 - y0));
      }
    }
    let lo = Infinity;
    let hi = -Infinity;
    for (const v of g) {
      lo = Math.min(lo, v);
      hi = Math.max(hi, v);
    }
    const span = hi - lo || 1;
    return g.map((v) => ((v - lo) * 255) / span);
  };
  const a = grey(p);
  const b = grey(q);
  let d = 0;
  let n = 0;
  for (let y = 0; y < 128; y++) {
    if (!rows(y)) continue;
    for (let x = 0; x < 128; x++) {
      d += Math.abs(a[y * 128 + x] - b[y * 128 + x]);
      n += 1;
    }
  }
  return n ? d / n : 0;
}

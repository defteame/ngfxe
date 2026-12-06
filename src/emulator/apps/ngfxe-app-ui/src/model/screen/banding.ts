// SPDX-License-Identifier: MPL-2.0
// Banding, measured: a gradient an 8-bit display shows in steps has long runs of one colour along any line across it;
// dithered, the runs are a pixel or two. The arithmetic for the test tools (`test/banding.mjs`, `test/shots.mjs`'s
// `dither` scene): read a screenshot PNG, take a line of pixels, count its runs (how many, the longest, the median, and
// the run a random pixel lies in) and its mean colour, which a dither must not move; and write a crop back as a PNG.
//
// Pure arithmetic: inflating and deflating are the caller's (Node's zlib, or the unit test's).

/** A picture: 8-bit RGB, row by row. */
export interface Picture {
  width: number;
  height: number;
  rgb: Uint8Array;
}

export type Rgb = readonly [number, number, number];

const SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

function be32(b: Uint8Array, at: number): number {
  return (((b[at] ?? 0) << 24) | ((b[at + 1] ?? 0) << 16) | ((b[at + 2] ?? 0) << 8) | (b[at + 3] ?? 0)) >>> 0;
}

/** Reads a PNG as a screenshot has it (8 bits a channel, RGB or RGBA with the alpha dropped, not interlaced), `inflate`
 *  undoing its zlib stream. Anything else is refused by name. */
export function decodePng(bytes: Uint8Array, inflate: (z: Uint8Array) => Uint8Array): Picture {
  if (SIGNATURE.some((v, i) => bytes[i] !== v)) throw new Error("not a PNG");
  let width = 0;
  let height = 0;
  let channels = 0;
  const data: Uint8Array[] = [];
  for (let at = 8; at + 8 <= bytes.length;) {
    const len = be32(bytes, at);
    const type = String.fromCharCode(...bytes.subarray(at + 4, at + 8));
    const body = bytes.subarray(at + 8, at + 8 + len);
    if (type === "IHDR") {
      width = be32(body, 0);
      height = be32(body, 4);
      const [depth, colour, , , interlace] = body.subarray(8, 13);
      if (depth !== 8 || (colour !== 2 && colour !== 6) || interlace !== 0)
        throw new Error(`a PNG of ${depth} bits, colour type ${colour}, interlace ${interlace}: not a screenshot's`);
      channels = colour === 6 ? 4 : 3;
    } else if (type === "IDAT") {
      data.push(body);
    } else if (type === "IEND") {
      break;
    }
    at += 12 + len;
  }
  if (channels === 0) throw new Error("a PNG with no header");
  const packed = new Uint8Array(data.reduce((a, d) => a + d.length, 0));
  let o = 0;
  for (const d of data) {
    packed.set(d, o);
    o += d.length;
  }
  const raw = inflate(packed);
  const stride = width * channels;
  if (raw.length < height * (stride + 1)) throw new Error("a PNG shorter than its header says");
  const rgb = new Uint8Array(width * height * 3);
  let before = new Uint8Array(stride);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)] ?? 0;
    const row = raw.slice(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let i = 0; i < stride; i++) {
      const a = i >= channels ? (row[i - channels] ?? 0) : 0;
      const b = before[i] ?? 0;
      const c = i >= channels ? (before[i - channels] ?? 0) : 0;
      let add = 0;
      if (filter === 1) add = a;
      else if (filter === 2) add = b;
      else if (filter === 3) add = (a + b) >> 1;
      else if (filter === 4) {
        const p = a + b - c;
        const pa = Math.abs(p - a);
        const pb = Math.abs(p - b);
        const pc = Math.abs(p - c);
        add = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      } else if (filter !== 0) throw new Error(`a PNG row with filter ${filter}`);
      row[i] = ((row[i] ?? 0) + add) & 0xff;
    }
    for (let x = 0; x < width; x++) {
      rgb[(y * width + x) * 3] = row[x * channels] ?? 0;
      rgb[(y * width + x) * 3 + 1] = row[x * channels + 1] ?? 0;
      rgb[(y * width + x) * 3 + 2] = row[x * channels + 2] ?? 0;
    }
    before = row;
  }
  return { width, height, rgb };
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

function chunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(12 + data.length);
  const len = data.length;
  out.set([(len >>> 24) & 0xff, (len >>> 16) & 0xff, (len >>> 8) & 0xff, len & 0xff], 0);
  for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
  out.set(data, 8);
  let c = 0xffffffff;
  for (let i = 4; i < 8 + len; i++) c = (CRC[(c ^ (out[i] ?? 0)) & 0xff] ?? 0) ^ (c >>> 8);
  c = (c ^ 0xffffffff) >>> 0;
  out.set([(c >>> 24) & 0xff, (c >>> 16) & 0xff, (c >>> 8) & 0xff, c & 0xff], 8 + len);
  return out;
}

/** Writes a picture as an 8-bit RGB PNG, `deflate` making its zlib stream. */
export function encodePng(pic: Picture, deflate: (raw: Uint8Array) => Uint8Array): Uint8Array {
  const stride = pic.width * 3;
  const raw = new Uint8Array(pic.height * (stride + 1));
  for (let y = 0; y < pic.height; y++) raw.set(pic.rgb.subarray(y * stride, (y + 1) * stride), y * (stride + 1) + 1);
  const head = new Uint8Array(13);
  const w = pic.width;
  const h = pic.height;
  head.set([(w >>> 24) & 0xff, (w >>> 16) & 0xff, (w >>> 8) & 0xff, w & 0xff], 0);
  head.set([(h >>> 24) & 0xff, (h >>> 16) & 0xff, (h >>> 8) & 0xff, h & 0xff], 4);
  head.set([8, 2, 0, 0, 0], 8);
  const parts = [
    Uint8Array.from(SIGNATURE),
    chunk("IHDR", head),
    chunk("IDAT", deflate(raw)),
    chunk("IEND", new Uint8Array(0)),
  ];
  const out = new Uint8Array(parts.reduce((a, p) => a + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

/** The pixel at `x, y`, clamped to the picture. */
export function pixel(pic: Picture, x: number, y: number): Rgb {
  const cx = Math.min(pic.width - 1, Math.max(0, Math.round(x)));
  const cy = Math.min(pic.height - 1, Math.max(0, Math.round(y)));
  const at = (cy * pic.width + cx) * 3;
  return [pic.rgb[at] ?? 0, pic.rgb[at + 1] ?? 0, pic.rgb[at + 2] ?? 0];
}

/** The pixels along the line from `x0, y0` to `x1, y1`, one per step of its longer side. */
export function lineOf(pic: Picture, x0: number, y0: number, x1: number, y1: number): Rgb[] {
  const steps = Math.max(1, Math.round(Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0))));
  const out: Rgb[] = [];
  for (let i = 0; i <= steps; i++) out.push(pixel(pic, x0 + ((x1 - x0) * i) / steps, y0 + ((y1 - y0) * i) / steps));
  return out;
}

/** The runs of one colour along a line. */
export interface Runs {
  pixels: number;
  runs: number;
  /** The longest run, pixels. */
  longest: number;
  /** The median run (each run counted once). */
  median: number;
  /** The run a random pixel lies in: the median over the pixels, what the eye meets along the line. */
  typical: number;
  /** How many colours the line has, and its span: the most any channel moves, levels of 255. */
  colours: number;
  span: number;
}

/** A sorted list's median (the lower middle one). */
function median(sorted: readonly number[]): number {
  return sorted.length === 0 ? 0 : (sorted[Math.floor((sorted.length - 1) / 2)] ?? 0);
}

/** The runs along `line`. */
export function runsOf(line: readonly Rgb[]): Runs {
  const lengths: number[] = [];
  let n = 0;
  let last: Rgb | null = null;
  const colours = new Set<number>();
  const lo = [255, 255, 255];
  const hi = [0, 0, 0];
  for (const p of line) {
    colours.add((p[0] << 16) | (p[1] << 8) | p[2]);
    for (let c = 0; c < 3; c++) {
      lo[c] = Math.min(lo[c] ?? 255, p[c] ?? 0);
      hi[c] = Math.max(hi[c] ?? 0, p[c] ?? 0);
    }
    if (last !== null && last[0] === p[0] && last[1] === p[1] && last[2] === p[2]) {
      n++;
    } else {
      if (n > 0) lengths.push(n);
      n = 1;
    }
    last = p;
  }
  if (n > 0) lengths.push(n);
  const sorted = [...lengths].sort((a, b) => a - b);
  // each pixel's own run
  const perPixel = sorted.flatMap((l) => new Array<number>(l).fill(l));
  return {
    pixels: line.length,
    runs: lengths.length,
    longest: sorted[sorted.length - 1] ?? 0,
    median: median(sorted),
    typical: median(perPixel),
    colours: colours.size,
    span: Math.max(0, ...[0, 1, 2].map((c) => (hi[c] ?? 0) - (lo[c] ?? 0))),
  };
}

export function meanOf(line: readonly Rgb[]): [number, number, number] {
  const sum = [0, 0, 0];
  for (const p of line) for (let c = 0; c < 3; c++) sum[c] = (sum[c] ?? 0) + (p[c] ?? 0);
  const n = Math.max(1, line.length);
  return [(sum[0] ?? 0) / n, (sum[1] ?? 0) / n, (sum[2] ?? 0) / n];
}

/** How far two lines' means are apart: the largest channel difference, levels of 255. */
export function meanShift(a: readonly Rgb[], b: readonly Rgb[]): number {
  const ma = meanOf(a);
  const mb = meanOf(b);
  return Math.max(...[0, 1, 2].map((c) => Math.abs((ma[c] ?? 0) - (mb[c] ?? 0))));
}

/** A crop of `w` × `h` pixels from `x, y`, magnified `zoom` times, its levels stretched from `lo`..`hi` to 0..255 so a
 *  one-level step shows: a report's close-up. */
export function cropOf(
  pic: Picture,
  x: number,
  y: number,
  w: number,
  h: number,
  zoom: number,
  lo = 0,
  hi = 255,
): Picture {
  const out = new Uint8Array(w * zoom * h * zoom * 3);
  const scale = 255 / Math.max(1, hi - lo);
  for (let yy = 0; yy < h * zoom; yy++) {
    for (let xx = 0; xx < w * zoom; xx++) {
      const p = pixel(pic, x + Math.floor(xx / zoom), y + Math.floor(yy / zoom));
      for (let c = 0; c < 3; c++) {
        out[(yy * w * zoom + xx) * 3 + c] = Math.min(255, Math.max(0, Math.round(((p[c] ?? 0) - lo) * scale)));
      }
    }
  }
  return { width: w * zoom, height: h * zoom, rgb: out };
}

// SPDX-License-Identifier: MPL-2.0
// The emulator's mark and its icons: a plain shape, the 6220's outline filled, its screen cut out. Its source is
// `public/favicon.svg`, the page's own icon: the outline measured from the rh-20 skin's cutout and drawn by hand as one
// path. Made from it here, the same pixels on every machine: the desktop app's ICO (16 to 256 pixels) and PNG, the
// page's home-screen icon and the installable page's icons (its manifest's). The page's icon is the mark's one place in
// the app: the top bars show the wordmark alone. `scripts/icons.mjs` writes them (`npm run icons`); the unit test holds
// the committed files to what this makes.
//
// An icon is the mark, near white, on a near black ground of its own, so it shows alike on a light and a dark desktop:
// a tile with rounded corners, transparent outside them, or the whole square where a launcher cuts its own shape. At 16,
// 24 and 32 pixels, where the outline scaled down would blur, the mark is drawn again on whole pixels (`SMALL`).
//
// The drawing: the path flattened (curves to short lines), filled even-odd, each pixel's coverage exact along its row
// and sampled on 16 lines down it. The file must be one path of absolute M, L, H, V, C and Z, filled even-odd, with no
// transform; any other file is refused, never guessed. Its colours, one for each of a browser's schemes, are the page's
// alone.
//
// Pure arithmetic, no page and no Node: the script and the test bring their own files and deflate.

/** A colour: red, green, blue, 0..255. */
type Rgb = readonly [number, number, number];

/** A drawing: its square box (`viewBox="0 0 box box"`) and its path. */
interface Drawing {
  box: number;
  d: string;
}

/** The icons' two colours: the mark's and its ground's. */
export const INK: Rgb = [0xed, 0xed, 0xed];
export const GROUND: Rgb = [0x10, 0x10, 0x10];

/** The ground as a tile, for an icon shown as it is: its corners 112 of 512, a circle's quarters to 0.03 of a pixel. */
export const TILE: Drawing = {
  box: 512,
  d:
    "M112 0H400C461.856 0 512 50.144 512 112V400C512 461.856 461.856 512 400 512" +
    "H112C50.144 512 0 461.856 0 400V112C0 50.144 50.144 0 112 0Z",
};
/** … and as the whole square, for a home screen or a launcher that cuts its own shape. */
export const SQUARE: Drawing = { box: 512, d: "M0 0H512V512H0Z" };

/** The mark's scale on each, where 1 is the file's own (496 high of 512): 400 of 512 high on the tile, 330 on the
 *  square, so the whole mark stays inside the 80 % circle every launcher's mask keeps. */
export const ON_TILE = 400 / 496;
export const ON_SQUARE = 330 / 496;

/** The mark drawn again for the three smallest icons, 14 of 16, 20 of 24 and 24 of 32 pixels high: its top, its foot and
 *  its screen's edges on whole pixels, each in its own icon's box. */
const SMALL: readonly Drawing[] = [
  {
    box: 16,
    d:
      "M8 1C9.9 1 10.75 1.3 10.95 2.5C11.2 5 10.75 9.4 10.6 13.9C10.567 14.633 10.2 15 9.5 15" +
      "H6.5C5.8 15 5.433 14.633 5.4 13.9C5.25 9.4 4.8 5 5.05 2.5C5.25 1.3 6.1 1 8 1ZM6 4H10V8H6Z",
  },
  {
    box: 24,
    d:
      "M12 2C14.5 2 15.75 2.35 16.1 3.9C16.6 7.7 16 13.8 15.8 20.4C15.767 21.467 15.267 22 14.3 22" +
      "H9.7C8.733 22 8.233 21.467 8.2 20.4C8 13.8 7.4 7.7 7.9 3.9C8.25 2.35 9.5 2 12 2ZM9 6H15V12H9Z",
  },
  {
    box: 32,
    d:
      "M16 4C19 4 20.4 4.4 20.8 6.2C21.4 10.8 20.7 18 20.5 26.2C20.467 27.4 19.9 28 18.8 28" +
      "H13.2C12.1 28 11.533 27.4 11.5 26.2C11.3 18 10.6 10.8 11.2 6.2C11.6 4.4 13 4 16 4ZM13 8H19V15H13Z",
  },
];

/** The desktop app's ICO: the sizes Windows asks for (a window's and the taskbar's at every scale, Explorer's). */
export const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256] as const;
/** The desktop app's PNG (`icons/icon.png`: a window's icon off Windows, the Linux bundles'): Tauri's own size. */
export const PNG_SIZE = 512;
/** The page's home-screen icon (`public/apple-touch-icon.png`): a phone's own size for it, on the square (a home screen
 *  fills transparency with black and rounds the corners itself). */
export const TOUCH_SIZE = 180;
/** The installable page's icons (`public/manifest.webmanifest`'s, purpose `any`), on the tile: the sizes a browser asks
 *  a web app for (192 for the home screen and the launcher, 512 for the splash screen and the install dialog). */
export const APP_SIZES = [192, 512] as const;
/** … and its maskable icon's (purpose `maskable`), on the square. */
export const MASKABLE_SIZE = 512;

function attributes(tag: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const m of tag.matchAll(/([\w:-]+)="([^"]*)"/g)) out.set(m[1] ?? "", m[2] ?? "");
  return out;
}

/** The mark of an SVG file's text (`public/favicon.svg`'s). */
export function readMark(svg: string): Drawing {
  const root = /<svg\b[^>]*>/.exec(svg)?.[0] ?? "";
  const box = /^0 0 (\d+(?:\.\d+)?) \1$/.exec(attributes(root).get("viewBox") ?? "");
  if (!box) throw new Error('the mark: its viewBox is not a square "0 0 n n"');
  if (/\stransform=/.test(svg))
    throw new Error("the mark: a transform, where its path is drawn in the box's own units");
  const paths = [...svg.matchAll(/<path\b[^>]*>/g)];
  if (paths.length !== 1) throw new Error(`the mark: ${paths.length} paths, where it draws one`);
  const path = attributes(paths[0]?.[0] ?? "");
  if (path.get("fill-rule") !== "evenodd") throw new Error("the mark: its path is filled even-odd (fill-rule)");
  return { box: Number(box[1]), d: path.get("d") ?? "" };
}

type Pt = [number, number];

/** A cubic's lines: enough that none strays 0.01 of a pixel at 512 pixels. */
const CUBIC_STEPS = 64;

/** The path's closed outlines, as points in the box's units. */
export function outlines(d: string): Pt[][] {
  const toks = d.match(/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g) ?? [];
  const subs: Pt[][] = [];
  let sub: Pt[] = [];
  let cmd = "";
  let cur: Pt = [0, 0];
  let start: Pt = [0, 0];
  let i = 0;
  const num = (): number => {
    const t = toks[i++];
    const v = Number(t);
    if (t === undefined || /[A-Za-z]/.test(t) || !Number.isFinite(v))
      throw new Error(`the mark's path: a number missing after ${cmd}`);
    return v;
  };
  const close = () => {
    if (sub.length > 2) subs.push(sub);
    sub = [];
  };
  while (i < toks.length) {
    const t = toks[i] ?? "";
    if (/[A-Za-z]/.test(t)) {
      if (!"MLHVCZ".includes(t)) throw new Error(`the mark's path: ${t} is not one of M L H V C Z (absolute)`);
      cmd = t;
      i++;
    } else if (cmd === "" || cmd === "Z") {
      throw new Error("the mark's path: a number where a command belongs");
    }
    switch (cmd) {
      case "M":
        close();
        cur = [num(), num()];
        start = cur;
        sub = [cur];
        cmd = "L"; // a moveto's further pairs are linetos
        break;
      case "L":
        cur = [num(), num()];
        sub.push(cur);
        break;
      case "H":
        cur = [num(), cur[1]];
        sub.push(cur);
        break;
      case "V":
        cur = [cur[0], num()];
        sub.push(cur);
        break;
      case "C": {
        const p0 = cur;
        const p1: Pt = [num(), num()];
        const p2: Pt = [num(), num()];
        const p3: Pt = [num(), num()];
        for (let s = 1; s <= CUBIC_STEPS; s++) {
          const u = s / CUBIC_STEPS;
          const v = 1 - u;
          const a = v * v * v;
          const b = 3 * v * v * u;
          const c = 3 * v * u * u;
          const e = u * u * u;
          sub.push([a * p0[0] + b * p1[0] + c * p2[0] + e * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + e * p3[1]]);
        }
        cur = p3;
        break;
      }
      case "Z":
        close();
        cur = start;
        break;
    }
  }
  close();
  return subs;
}

/** Lines down each pixel on which the coverage is sampled (along the row it is exact). */
const SAMPLES = 16;

/** The share of each of `size` × `size` pixels that `drawing` covers, row by row: its box over the whole picture, or
 *  `scale` of it about the middle. */
function coverage(drawing: Drawing, size: number, scale = 1): Float64Array {
  const k = (size / drawing.box) * scale;
  const px = (p: Pt): Pt => [size / 2 + (p[0] - drawing.box / 2) * k, size / 2 + (p[1] - drawing.box / 2) * k];
  const edges: [number, number, number, number][] = [];
  for (const poly of outlines(drawing.d)) {
    for (let j = 0; j < poly.length; j++) {
      const [ax, ay] = px(poly[j] ?? [0, 0]);
      const [bx, by] = px(poly[(j + 1) % poly.length] ?? [0, 0]);
      if (ay !== by) edges.push(ay < by ? [ax, ay, bx, by] : [bx, by, ax, ay]);
    }
  }
  const out = new Float64Array(size * size);
  const xs: number[] = [];
  const add = (row: number, a: number, b: number) => {
    a = Math.max(0, a);
    b = Math.min(size, b);
    if (b <= a) return;
    const ia = Math.floor(a);
    const ib = Math.floor(b);
    const w = 1 / SAMPLES;
    if (ia === ib) {
      out[row + ia] = (out[row + ia] ?? 0) + (b - a) * w;
      return;
    }
    out[row + ia] = (out[row + ia] ?? 0) + (ia + 1 - a) * w;
    for (let x = ia + 1; x < ib; x++) out[row + x] = (out[row + x] ?? 0) + w;
    if (ib < size) out[row + ib] = (out[row + ib] ?? 0) + (b - ib) * w;
  };
  for (let y = 0; y < size; y++) {
    for (let s = 0; s < SAMPLES; s++) {
      const sy = y + (s + 0.5) / SAMPLES;
      xs.length = 0;
      for (const [x0, y0, x1, y1] of edges) if (sy >= y0 && sy < y1) xs.push(x0 + ((sy - y0) * (x1 - x0)) / (y1 - y0));
      xs.sort((p, q) => p - q);
      for (let j = 0; j + 1 < xs.length; j += 2) add(y * size, xs[j] ?? 0, xs[j + 1] ?? 0);
    }
  }
  return out;
}

/** An icon's picture: `mark` at `scale` on `ground`, `size` × `size` pixels, RGBA, 8 bits a channel, not premultiplied,
 *  row by row; transparent outside the ground. */
export function pixelsOf(ground: Drawing, mark: Drawing, size: number, scale = 1): Uint8Array {
  const under = coverage(ground, size);
  const over = coverage(mark, size, scale);
  const out = new Uint8Array(size * size * 4);
  for (let i = 0; i < under.length; i++) {
    const alpha = Math.round(Math.min(1, under[i] ?? 0) * 255);
    if (alpha === 0) continue;
    const a = Math.min(1, over[i] ?? 0);
    for (let c = 0; c < 3; c++) out[i * 4 + c] = Math.round((INK[c] ?? 0) * a + (GROUND[c] ?? 0) * (1 - a));
    out[i * 4 + 3] = alpha;
  }
  return out;
}

// PNG and ICO, written and read for `scripts/icons.mjs`: RGBA, 8 bits a channel, with the caller's deflate and inflate.

let crcTable: Uint32Array | null = null;

function crc32(bytes: Uint8Array): number {
  if (!crcTable) {
    crcTable = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      crcTable[n] = c >>> 0;
    }
  }
  let c = 0xffffffff;
  for (const b of bytes) c = (crcTable[(c ^ b) & 0xff] ?? 0) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function concat(parts: readonly Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

function chunk(type: string, data: Uint8Array): Uint8Array {
  const body = new Uint8Array(4 + data.length);
  for (let i = 0; i < 4; i++) body[i] = type.charCodeAt(i);
  body.set(data, 4);
  const out = new Uint8Array(12 + data.length);
  const v = new DataView(out.buffer);
  v.setUint32(0, data.length);
  out.set(body, 4);
  v.setUint32(8 + data.length, crc32(body));
  return out;
}

const SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

/** A PNG of `size` × `size` RGBA pixels, each row with the filter whose bytes sum least (the usual choice). */
export function pngOf(size: number, rgba: Uint8Array, deflate: (raw: Uint8Array) => Uint8Array): Uint8Array {
  const stride = size * 4;
  const raw = new Uint8Array(size * (stride + 1));
  const trial = new Uint8Array(stride);
  for (let y = 0; y < size; y++) {
    const cur = rgba.subarray(y * stride, (y + 1) * stride);
    const up = y > 0 ? rgba.subarray((y - 1) * stride, y * stride) : new Uint8Array(stride);
    let bestSum = Infinity;
    for (let f = 0; f < 5; f++) {
      let sum = 0;
      for (let i = 0; i < stride; i++) {
        const a = i >= 4 ? (cur[i - 4] ?? 0) : 0;
        const b = up[i] ?? 0;
        const c = i >= 4 ? (up[i - 4] ?? 0) : 0;
        const x = cur[i] ?? 0;
        const pred = f === 0 ? 0 : f === 1 ? a : f === 2 ? b : f === 3 ? (a + b) >> 1 : paeth(a, b, c);
        const v = (x - pred) & 0xff;
        trial[i] = v;
        sum += v < 128 ? v : 256 - v;
      }
      if (sum < bestSum) {
        bestSum = sum;
        raw[y * (stride + 1)] = f;
        raw.set(trial, y * (stride + 1) + 1);
      }
    }
  }
  const head = new Uint8Array(13);
  const v = new DataView(head.buffer);
  v.setUint32(0, size);
  v.setUint32(4, size);
  head.set([8, 6, 0, 0, 0], 8);
  return concat([
    Uint8Array.from(SIGNATURE),
    chunk("IHDR", head),
    chunk("IDAT", deflate(raw)),
    chunk("IEND", new Uint8Array(0)),
  ]);
}

/** A PNG's pixels: RGBA, 8 bits a channel (the only kind `pngOf` writes; another is refused). */
export function rgbaOfPng(
  bytes: Uint8Array,
  inflate: (z: Uint8Array) => Uint8Array,
): { width: number; height: number; rgba: Uint8Array } {
  if (!SIGNATURE.every((b, i) => bytes[i] === b)) throw new Error("not a PNG");
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let width = 0;
  let height = 0;
  const idat: Uint8Array[] = [];
  for (let o = 8; o + 8 <= bytes.length;) {
    const len = v.getUint32(o);
    const type = String.fromCharCode(...bytes.subarray(o + 4, o + 8));
    const data = bytes.subarray(o + 8, o + 8 + len);
    if (type === "IHDR") {
      width = v.getUint32(o + 8);
      height = v.getUint32(o + 12);
      if (data[8] !== 8 || data[9] !== 6 || data[12] !== 0) throw new Error("a PNG not RGBA, 8 bits, not interlaced");
    } else if (type === "IDAT") {
      idat.push(data);
    }
    o += 12 + len;
  }
  const raw = inflate(concat(idat));
  const stride = width * 4;
  const rgba = new Uint8Array(height * stride);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)] ?? 0;
    for (let i = 0; i < stride; i++) {
      const x = raw[y * (stride + 1) + 1 + i] ?? 0;
      const a = i >= 4 ? (rgba[y * stride + i - 4] ?? 0) : 0;
      const b = y > 0 ? (rgba[(y - 1) * stride + i] ?? 0) : 0;
      const c = i >= 4 && y > 0 ? (rgba[(y - 1) * stride + i - 4] ?? 0) : 0;
      const pred = f === 0 ? 0 : f === 1 ? a : f === 2 ? b : f === 3 ? (a + b) >> 1 : paeth(a, b, c);
      rgba[y * stride + i] = (x + pred) & 0xff;
    }
  }
  return { width, height, rgba };
}

/** An ICO of PNG images (Windows reads them since Vista; tauri-build embeds it as the program's icon). */
export function icoOf(images: readonly { size: number; png: Uint8Array }[]): Uint8Array {
  const head = new Uint8Array(6 + 16 * images.length);
  const v = new DataView(head.buffer);
  v.setUint16(2, 1, true);
  v.setUint16(4, images.length, true);
  let offset = head.length;
  images.forEach(({ size, png }, i) => {
    const e = 6 + 16 * i;
    head[e] = size >= 256 ? 0 : size;
    head[e + 1] = size >= 256 ? 0 : size;
    v.setUint16(e + 4, 1, true);
    v.setUint16(e + 6, 32, true);
    v.setUint32(e + 8, png.length, true);
    v.setUint32(e + 12, offset, true);
    offset += png.length;
  });
  return concat([head, ...images.map((m) => m.png)]);
}

/** An ICO's images, in its order: each one's size and its PNG. */
export function imagesOfIco(bytes: Uint8Array): { size: number; png: Uint8Array }[] {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (v.getUint16(0, true) !== 0 || v.getUint16(2, true) !== 1) throw new Error("not an ICO");
  return Array.from({ length: v.getUint16(4, true) }, (_, i) => {
    const e = 6 + 16 * i;
    const len = v.getUint32(e + 8, true);
    const at = v.getUint32(e + 12, true);
    const w = bytes[e] ?? 0; // 0: 256 pixels
    return { size: w === 0 ? 256 : w, png: bytes.subarray(at, at + len) };
  });
}

/** The files made of the mark: the desktop app's `icon.ico` and `icon.png`, the page's `apple-touch-icon.png`, and the
 *  installable page's `icon-192.png`, `icon-512.png` (`app`, by size) and `icon-maskable-512.png`. */
export function iconsOf(
  svg: string,
  deflate: (raw: Uint8Array) => Uint8Array,
): {
  ico: Uint8Array;
  png: Uint8Array;
  touch: Uint8Array;
  app: { size: number; png: Uint8Array }[];
  maskable: Uint8Array;
} {
  const mark = readMark(svg);
  const onTile = (size: number) => {
    const small = SMALL.find((s) => s.box === size);
    return pngOf(size, small ? pixelsOf(TILE, small, size) : pixelsOf(TILE, mark, size, ON_TILE), deflate);
  };
  const onSquare = (size: number) => pngOf(size, pixelsOf(SQUARE, mark, size, ON_SQUARE), deflate);
  return {
    ico: icoOf(ICO_SIZES.map((size) => ({ size, png: onTile(size) }))),
    png: onTile(PNG_SIZE),
    touch: onSquare(TOUCH_SIZE),
    app: APP_SIZES.map((size) => ({ size, png: onTile(size) })),
    maskable: onSquare(MASKABLE_SIZE),
  };
}

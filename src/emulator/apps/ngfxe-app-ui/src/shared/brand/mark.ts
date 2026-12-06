// SPDX-License-Identifier: MPL-2.0
// The emulator's mark and its pictures: a sleek contour of the 6220, its silhouette. One source, `public/favicon.svg`:
// the 6220's outline, measured from the rh-20 skin's cutout (the body's width row by row, its domed top and corners,
// the screen) and drawn by hand as a few paths, the screen cut out. Made from it here, the same pixels on every
// machine: the desktop app's ICO (16 to 256 pixels) and PNG, the page's home-screen icon and the installable page's
// icons (its manifest's). The page's icon is the mark's one place in the app: the top bars show the wordmark alone.
// `scripts/icons.mjs` writes them (`npm run icons`); the unit test holds the committed files to what this makes.
//
// The drawing: the path flattened (curves and arcs to short lines), filled even-odd, each pixel's coverage exact along
// its row and sampled on 16 lines down it, coloured by the file's vertical gradient (two stops across the path's
// bounding box, mixed in sRGB as SVG mixes them). The file must be one path of absolute M, L, H, V, C, A and Z, filled
// even-odd by a two-stop vertical gradient or a colour; any other file is refused, never guessed. A style the file
// carries for browsers (a fill for each colour scheme) is the page's alone: the pictures take the path's own fill.
//
// Pure arithmetic, no page and no Node: the script and the test bring their own files and deflate.

/** A colour: red, green, blue, 0..255. */
export type Rgb = readonly [number, number, number];

/** The mark as the file draws it: its square box (`viewBox="0 0 box box"`), its path, and its fill from top to bottom
 *  (one colour: both the same). */
interface Mark {
  box: number;
  d: string;
  top: Rgb;
  bottom: Rgb;
}

/** The desktop app's ICO: the sizes Windows asks for (a window's and the taskbar's at every scale, Explorer's). */
export const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256] as const;
/** The desktop app's PNG (`icons/icon.png`: a window's icon off Windows, the Linux bundles'): Tauri's own size. */
export const PNG_SIZE = 512;
/** The page's home-screen icon (`public/apple-touch-icon.png`): a phone's own size for it, opaque (a home screen fills
 *  transparency with black), the mark at four fifths of it on white. */
export const TOUCH = { size: 180, scale: 0.8, ground: [255, 255, 255] as Rgb } as const;
/** The installable page's icons (`public/manifest.webmanifest`'s, purpose `any`): the mark alone at the sizes a browser
 *  asks a web app for (192 for the home screen and the launcher, 512 for the splash screen and the install dialog),
 *  transparent around the mark, as the desktop app's. */
export const APP_SIZES = [192, 512] as const;
/** … and its maskable icon (purpose `maskable`): opaque, the home-screen icon's white, the mark at 0.72 of it, so the
 *  whole outline (its farthest corner half its box from the middle) stays inside the 80 % circle every launcher's mask
 *  keeps. */
export const MASKABLE = { size: 512, scale: 0.72, ground: [255, 255, 255] as Rgb } as const;

function attributes(tag: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const m of tag.matchAll(/([\w:-]+)="([^"]*)"/g)) out.set(m[1] ?? "", m[2] ?? "");
  return out;
}

function hex(c: string | undefined, what: string): Rgb {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(c ?? "");
  if (!m) throw new Error(`the mark: ${what} is not a #rrggbb colour (${c ?? "none"})`);
  return [parseInt(m[1] ?? "", 16), parseInt(m[2] ?? "", 16), parseInt(m[3] ?? "", 16)];
}

/** The mark of an SVG file's text (`public/favicon.svg`'s). */
export function readMark(svg: string): Mark {
  const root = /<svg\b[^>]*>/.exec(svg)?.[0] ?? "";
  const box = /^0 0 (\d+(?:\.\d+)?) \1$/.exec(attributes(root).get("viewBox") ?? "");
  if (!box) throw new Error('the mark: its viewBox is not a square "0 0 n n"');
  const paths = [...svg.matchAll(/<path\b[^>]*>/g)];
  if (paths.length !== 1) throw new Error(`the mark: ${paths.length} paths, where it draws one`);
  const path = attributes(paths[0]?.[0] ?? "");
  if (path.get("fill-rule") !== "evenodd") throw new Error("the mark: its path is filled even-odd (fill-rule)");
  const d = path.get("d") ?? "";
  const fill = path.get("fill") ?? "";
  const ref = /^url\(#([\w-]+)\)$/.exec(fill);
  if (!ref) {
    const c = hex(fill, "the path's fill");
    return { box: Number(box[1]), d, top: c, bottom: c };
  }
  const grad = new RegExp(`<linearGradient\\b[^>]*\\bid="${ref[1] ?? ""}"[^>]*>([\\s\\S]*?)</linearGradient>`).exec(
    svg,
  );
  if (!grad) throw new Error(`the mark: no linearGradient #${ref[1] ?? ""}`);
  const g = attributes(/<linearGradient\b[^>]*>/.exec(grad[0])?.[0] ?? "");
  if (
    g.get("x1") !== "0" ||
    g.get("y1") !== "0" ||
    g.get("x2") !== "0" ||
    g.get("y2") !== "1" ||
    g.has("gradientUnits")
  )
    throw new Error("the mark: its gradient runs top to bottom of the path's box (x1 0 y1 0 x2 0 y2 1)");
  const stops = [...(grad[1] ?? "").matchAll(/<stop\b[^>]*>/g)].map((s) => attributes(s[0]));
  if (stops.length !== 2 || stops[0]?.get("offset") !== "0" || stops[1]?.get("offset") !== "1")
    throw new Error("the mark: its gradient has two stops, at 0 and 1");
  return {
    box: Number(box[1]),
    d,
    top: hex(stops[0].get("stop-color"), "a stop"),
    bottom: hex(stops[1].get("stop-color"), "a stop"),
  };
}

type Pt = [number, number];

/** A cubic's and an arc's lines: enough that none strays 0.01 of a pixel at 512 pixels. */
const CUBIC_STEPS = 48;
const ARC_STEP = Math.PI / 180;

function arc(from: Pt, rx: number, ry: number, rot: number, large: boolean, sweep: boolean, to: Pt, out: Pt[]): void {
  // the SVG specification's conversion from the endpoints to the centre (SVG 1.1, F.6.5 and F.6.6)
  if (rx === 0 || ry === 0) {
    out.push(to);
    return;
  }
  const phi = (rot * Math.PI) / 180;
  const [cos, sin] = [Math.cos(phi), Math.sin(phi)];
  const dx = (from[0] - to[0]) / 2;
  const dy = (from[1] - to[1]) / 2;
  const x1 = cos * dx + sin * dy;
  const y1 = -sin * dx + cos * dy;
  rx = Math.abs(rx);
  ry = Math.abs(ry);
  const lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
  if (lambda > 1) {
    rx *= Math.sqrt(lambda);
    ry *= Math.sqrt(lambda);
  }
  const num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
  const k = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, num / (rx * rx * y1 * y1 + ry * ry * x1 * x1)));
  const cx1 = (k * rx * y1) / ry;
  const cy1 = (-k * ry * x1) / rx;
  const cx = cos * cx1 - sin * cy1 + (from[0] + to[0]) / 2;
  const cy = sin * cx1 + cos * cy1 + (from[1] + to[1]) / 2;
  const angle = (ux: number, uy: number, vx: number, vy: number) => Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
  const t1 = angle(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry);
  let dt = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
  if (!sweep && dt > 0) dt -= 2 * Math.PI;
  if (sweep && dt < 0) dt += 2 * Math.PI;
  const n = Math.max(2, Math.ceil(Math.abs(dt) / ARC_STEP));
  for (let i = 1; i < n; i++) {
    const t = t1 + (dt * i) / n;
    const ex = rx * Math.cos(t);
    const ey = ry * Math.sin(t);
    out.push([cos * ex - sin * ey + cx, sin * ex + cos * ey + cy]);
  }
  out.push(to);
}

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
      if (!"MLHVCAZ".includes(t)) throw new Error(`the mark's path: ${t} is not one of M L H V C A Z (absolute)`);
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
      case "A": {
        const [rx, ry, rot, large, sweep] = [num(), num(), num(), num(), num()];
        const to: Pt = [num(), num()];
        arc(cur, rx, ry, rot, large !== 0, sweep !== 0, to, sub);
        cur = to;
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

/**
 * The mark drawn at `size` × `size` pixels: RGBA, 8 bits a channel, not premultiplied, row by row. `scale` draws it
 * smaller, about the middle (1: the file's own box fills the picture); `ground` lays it on a colour (opaque), else the
 * picture is transparent where the mark is not.
 */
export function pixelsOf(mark: Mark, size: number, scale = 1, ground: Rgb | null = null): Uint8Array {
  const polys = outlines(mark.d);
  const k = (size / mark.box) * scale;
  const px = (p: Pt): Pt => [size / 2 + (p[0] - mark.box / 2) * k, size / 2 + (p[1] - mark.box / 2) * k];
  let top = Infinity;
  let bottom = -Infinity;
  const edges: [number, number, number, number][] = [];
  for (const poly of polys) {
    for (let j = 0; j < poly.length; j++) {
      const a = poly[j] ?? [0, 0];
      const b = poly[(j + 1) % poly.length] ?? [0, 0];
      top = Math.min(top, a[1]);
      bottom = Math.max(bottom, a[1]);
      const [ax, ay] = px(a);
      const [bx, by] = px(b);
      if (ay !== by) edges.push(ay < by ? [ax, ay, bx, by] : [bx, by, ax, ay]);
    }
  }
  const out = new Uint8Array(size * size * 4);
  const row = new Float64Array(size);
  const xs: number[] = [];
  const add = (a: number, b: number) => {
    a = Math.max(0, a);
    b = Math.min(size, b);
    if (b <= a) return;
    const ia = Math.floor(a);
    const ib = Math.floor(b);
    const w = 1 / SAMPLES;
    if (ia === ib) {
      row[ia] = (row[ia] ?? 0) + (b - a) * w;
      return;
    }
    row[ia] = (row[ia] ?? 0) + (ia + 1 - a) * w;
    for (let x = ia + 1; x < ib; x++) row[x] = (row[x] ?? 0) + w;
    if (ib < size) row[ib] = (row[ib] ?? 0) + (b - ib) * w;
  };
  for (let y = 0; y < size; y++) {
    row.fill(0);
    for (let s = 0; s < SAMPLES; s++) {
      const sy = y + (s + 0.5) / SAMPLES;
      xs.length = 0;
      for (const [x0, y0, x1, y1] of edges) if (sy >= y0 && sy < y1) xs.push(x0 + ((sy - y0) * (x1 - x0)) / (y1 - y0));
      xs.sort((p, q) => p - q);
      for (let j = 0; j + 1 < xs.length; j += 2) add(xs[j] ?? 0, xs[j + 1] ?? 0);
    }
    // the gradient at the row's middle, across the path's own box (SVG's objectBoundingBox)
    const user = (y + 0.5 - size / 2) / k + mark.box / 2;
    const t = Math.min(1, Math.max(0, (user - top) / (bottom - top)));
    const colour = [0, 1, 2].map((c) =>
      Math.round((mark.top[c] ?? 0) + ((mark.bottom[c] ?? 0) - (mark.top[c] ?? 0)) * t),
    );
    for (let x = 0; x < size; x++) {
      const a = Math.min(1, row[x] ?? 0);
      const at = (y * size + x) * 4;
      if (ground) {
        for (let c = 0; c < 3; c++) out[at + c] = Math.round((colour[c] ?? 0) * a + (ground[c] ?? 0) * (1 - a));
        out[at + 3] = 255;
      } else if (a > 0) {
        const alpha = Math.round(a * 255);
        if (alpha > 0) {
          out.set(colour, at);
          out[at + 3] = alpha;
        }
      }
    }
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
  return {
    ico: icoOf(ICO_SIZES.map((size) => ({ size, png: pngOf(size, pixelsOf(mark, size), deflate) }))),
    png: pngOf(PNG_SIZE, pixelsOf(mark, PNG_SIZE), deflate),
    touch: pngOf(TOUCH.size, pixelsOf(mark, TOUCH.size, TOUCH.scale, TOUCH.ground), deflate),
    app: APP_SIZES.map((size) => ({ size, png: pngOf(size, pixelsOf(mark, size), deflate) })),
    maskable: pngOf(MASKABLE.size, pixelsOf(mark, MASKABLE.size, MASKABLE.scale, MASKABLE.ground), deflate),
  };
}

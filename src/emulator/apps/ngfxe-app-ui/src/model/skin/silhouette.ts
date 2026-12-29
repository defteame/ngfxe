// SPDX-License-Identifier: MPL-2.0
// How far the phone reaches in its picture: the outermost of it in each row and column, read once off the picture's own
// transparency, and how light it is where. What the page sets beside the case stands by the case's edge there, not by the
// picture's; what it sets on it has an ink that is read there.

/** The sides of a picture that something of the page stands beside. */
export type CaseSide = "left" | "right" | "top";

/** The phone's reach in a picture, picture pixels. */
export interface Silhouette {
  /** How many picture pixels one entry of the lists stands for. */
  readonly step: number;
  /** Of each row its first and its last, of each column its first; null for one with nothing of the phone. */
  readonly left: readonly (number | null)[];
  readonly right: readonly (number | null)[];
  readonly top: readonly (number | null)[];
  /** Null: not read. */
  readonly tone: Tone | null;
}

/** How light the phone is in its picture, in square cells `cell` picture pixels wide, row by row. */
export interface Tone {
  readonly cell: number;
  readonly across: number;
  /** Each cell's mean luminance, 0 to 1; less than 0 where some of it is not of the phone. */
  readonly light: Float32Array;
}

/** The most pixels a picture is read at along its longer side: one of them is a third of a CSS pixel or less on a phone
 *  as large as a computer's window shows it. */
const READ = 1024;

/** The least opacity of the phone itself, of 255: under it a cutout's soft edge. */
const SOLID = 128;

/** How many of the pixels read a tone's cell is wide: two or three CSS pixels, as a printed word's strokes are. */
const CELL = 8;

/** How light an sRGB value is, 0 to 1. */
const LIGHT = Array.from({ length: 256 }, (_, v) => {
  const c = v / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
});

/** The tone of the phone in `px` (`silhouetteIn`). */
export function toneIn(px: Uint8ClampedArray, w: number, h: number, step: number): Tone {
  const [across, down] = [Math.floor(w / CELL), Math.floor(h / CELL)];
  const light = new Float32Array(across * down);
  const at = (i: number) => LIGHT[px[i] ?? 0] ?? 0;
  for (let y = 0; y < down * CELL; y++)
    for (let x = 0; x < across * CELL; x++) {
      const cell = Math.floor(y / CELL) * across + Math.floor(x / CELL);
      const i = 4 * (y * w + x);
      const was = light[cell] ?? 0;
      light[cell] =
        was < 0 || (px[i + 3] ?? 0) < SOLID
          ? -1
          : was + (0.2126 * at(i) + 0.7152 * at(i + 1) + 0.0722 * at(i + 2)) / (CELL * CELL);
    }
  return { cell: CELL * step, across, light };
}

/** The darkest and the lightest of the phone in a box of its picture, picture pixels, each as a luminance; null where
 *  some of the box is not of the phone. */
export function toneOf(t: Tone, x0: number, y0: number, x1: number, y1: number): [number, number] | null {
  let [dark, light] = [1, 0];
  const [left, right] = [Math.floor(x0 / t.cell), Math.ceil(x1 / t.cell)];
  const [top, foot] = [Math.floor(y0 / t.cell), Math.ceil(y1 / t.cell)];
  if (left < 0 || top < 0 || right > t.across || foot * t.across > t.light.length) return null;
  for (let y = top; y < foot; y++)
    for (let x = left; x < right; x++) {
      const v = t.light[y * t.across + x] ?? -1;
      if (v < 0) return null;
      if (v < dark) dark = v;
      if (v > light) light = v;
    }
  return [dark, light];
}

/** The reach of the phone in `px`, the `w × h` pixels (four bytes each) of a picture, each `step` of the picture's. */
export function silhouetteIn(px: Uint8ClampedArray, w: number, h: number, step: number): Silhouette {
  const solid = (x: number, y: number) => (px[4 * (y * w + x) + 3] ?? 0) >= SOLID;
  /** The first of `n` places that is of the phone, looking inwards from an edge. */
  const first = (n: number, at: (i: number) => boolean): number | null => {
    for (let i = 0; i < n; i++) if (at(i)) return i;
    return null;
  };
  const times = (v: number | null, of: (v: number) => number) => (v === null ? null : of(v) * step);
  const rows = Array.from({ length: h }, (_, y) => y);
  return {
    step,
    left: rows.map((y) =>
      times(
        first(w, (x) => solid(x, y)),
        (x) => x,
      ),
    ),
    right: rows.map((y) =>
      times(
        first(w, (x) => solid(w - 1 - x, y)),
        (x) => w - x,
      ),
    ),
    top: Array.from({ length: w }, (_, x) =>
      times(
        first(h, (y) => solid(x, y)),
        (y) => y,
      ),
    ),
    tone: toneIn(px, w, h, step),
  };
}

/** The reach of the phone in a decoded picture; null where the page cannot read it back, or it has no ground cut away. */
export function silhouetteOf(img: HTMLImageElement): Silhouette | null {
  const long = Math.max(img.naturalWidth, img.naturalHeight);
  if (long === 0) return null;
  const step = Math.max(1, long / READ);
  const [w, h] = [Math.floor(img.naturalWidth / step), Math.floor(img.naturalHeight / step)];
  try {
    const c = document.createElement("canvas");
    [c.width, c.height] = [w, h];
    const g = c.getContext("2d", { willReadFrequently: true });
    if (g === null) return null;
    g.drawImage(img, 0, 0, w * step, h * step, 0, 0, w, h);
    const { data } = g.getImageData(0, 0, w, h);
    return (data[3] ?? 255) >= SOLID ? null : silhouetteIn(data, w, h, step);
  } catch {
    return null;
  }
}

/** The box of the whole phone in the picture, picture pixels: its left, top, right and bottom; null where there is none. */
export function reachIn(s: Silhouette): [number, number, number, number] | null {
  const [from, to] = [s.left.findIndex((v) => v !== null), s.left.findLastIndex((v) => v !== null)];
  const at = (side: CaseSide) => edgeOf(s, side, 0, Infinity);
  const [left, top, right] = [at("left"), at("top"), at("right")];
  return from < 0 || left === null || top === null || right === null ? null : [left, top, right, (to + 1) * s.step];
}

/** The outermost of the phone on `side` between two places along it, picture pixels; null where nothing of it is. */
export function edgeOf(s: Silhouette, side: CaseSide, from: number, to: number): number | null {
  const seen = s[side]
    .slice(Math.max(0, Math.floor(from / s.step)), Math.max(0, Math.ceil(to / s.step)))
    .filter((v) => v !== null);
  if (seen.length === 0) return null;
  return side === "right" ? Math.max(...seen) : Math.min(...seen);
}

// SPDX-License-Identifier: MPL-2.0
// How far the phone reaches in its picture: the outermost of it in each row and column, read once off the picture's own
// transparency. What the page sets beside the case stands by the case's edge there, not by the picture's.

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
}

/** The most pixels a picture is read at along its longer side: one of them is a third of a CSS pixel or less on a phone
 *  as large as a computer's window shows it. */
const READ = 1024;

/** The least opacity of the phone itself, of 255: under it a cutout's soft edge. */
const SOLID = 128;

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

// SPDX-License-Identifier: MPL-2.0
// The vibra look's geometry (`./useVibraLook.ts` lays it out, `./Face.module.css` draws it): where the echo goes along
// the phone's outline and where it moves onto the casing's rim, from the outline (a picture's alpha row by row, the
// drawn body's rounded box) and the clipping box. Nothing is drawn beside the phone. Client pixels throughout; nothing
// of the page is read here.
// - The echo: three bands per side from the outline (0-2, 2-5 and 5-8 px), drawn as a few strips along each side
//   (`edgeStrips`), so each buzz step repaints those strips alone: one phone-size layer repainted per step cost 214 ms
//   of raster a second at the 3220's largest size, against 16 with the look off and 19 with the strips [C:run].
// - The rim: where a side's room outside (`roomOutside`) is less than the echo's width, the echo moves just inside the
//   edge, onto the casing's rim (`rimDepth`: never as far as the screen or a key), black over a light rim and white
//   over a dark one (`inkOf`).

import { luminanceRgb } from "@ngfxe/ui-tokens/color";

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export type Side = "left" | "right";

export const SIDES: readonly Side[] = ["left", "right"];

/** The outline's edges at a row: its leftmost and rightmost points, or null where the row holds none. */
export type EdgeAt = (y: number) => readonly [number, number] | null;

/** An outline: its edges per row, and its first and last rows. */
export interface Outline {
  at: EdgeAt;
  top: number;
  bottom: number;
}

/** A picture's opaque extent per row (alpha over half): each row's first and last opaque pixel (-1 for none), the first
 *  and last rows holding any (-1 for none), and each side rim's mean luminance (opaque pixels 1 to 6 in from the edge
 *  over the middle rows: what the rim's ink stands against). */
export interface Rows {
  width: number;
  height: number;
  x0: Int32Array;
  x1: Int32Array;
  top: number;
  bottom: number;
  rim: Record<Side, number>;
}

/** A pixel's relative luminance (WCAG) from RGBA bytes at `i`. */
export function luminanceAt(d: ArrayLike<number>, i: number): number {
  return luminanceRgb((d[i] ?? 0) / 255, (d[i + 1] ?? 0) / 255, (d[i + 2] ?? 0) / 255);
}

/** A picture's `Rows` from its RGBA bytes. The rim's depth scales with the picture's width (a 1200-pixel picture reads
 *  3 to 18 pixels in): a few CSS pixels at its shown size. */
export function alphaRows(d: ArrayLike<number>, width: number, height: number): Rows {
  const x0 = new Int32Array(height).fill(-1);
  const x1 = new Int32Array(height).fill(-1);
  let top = -1;
  let bottom = -1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if ((d[(y * width + x) * 4 + 3] ?? 0) > 128) {
        if (x0[y] === -1) x0[y] = x;
        x1[y] = x;
      }
    }
    if (x0[y] !== -1) {
      if (top === -1) top = y;
      bottom = y;
    }
  }
  const k = Math.max(1, Math.round(width / 400));
  let leftSum = 0;
  let leftN = 0;
  let rightSum = 0;
  let rightN = 0;
  if (top !== -1) {
    for (let y = Math.floor(top + (bottom - top) * 0.3); y < top + (bottom - top) * 0.7; y += 2) {
      const a = x0[y] ?? -1;
      const b = x1[y] ?? -1;
      if (a === -1) continue;
      for (let j = k; j <= 6 * k; j++) {
        const l = (y * width + a + j) * 4;
        const r = (y * width + b - j) * 4;
        if ((d[l + 3] ?? 0) > 200) {
          leftSum += luminanceAt(d, l);
          leftN++;
        }
        if ((d[r + 3] ?? 0) > 200) {
          rightSum += luminanceAt(d, r);
          rightN++;
        }
      }
    }
  }
  const rim = { left: leftN > 0 ? leftSum / leftN : 0.5, right: rightN > 0 ? rightSum / rightN : 0.5 };
  return { width, height, x0, x1, top, bottom, rim };
}

/** Where a picture is shown: its top-left corner and scale (client pixels per picture pixel). */
export interface Placement {
  x: number;
  y: number;
  scale: number;
}

/** A picture's outline: its rows as the face shows the picture. */
export function photoOutline(rows: Rows, at: Placement): Outline {
  const { x, y, scale } = at;
  return {
    at: (Y) => {
      const row = Math.floor((Y - y) / scale);
      if (row < 0 || row >= rows.height) return null;
      const a = rows.x0[row] ?? -1;
      if (a === -1) return null;
      return [x + a * scale, x + ((rows.x1[row] ?? a) + 1) * scale];
    },
    top: y + rows.top * scale,
    bottom: y + (rows.bottom + 1) * scale,
  };
}

/** The drawn phone's outline: its body's box, top corners rounded by `rt`, bottom ones by `rb`. */
export function boxOutline(b: Box, rt: number, rb: number): Outline {
  return {
    at: (Y) => {
      if (Y < b.top || Y > b.bottom) return null;
      let inset = 0;
      if (Y < b.top + rt) {
        const d = b.top + rt - Y;
        inset = rt - Math.sqrt(Math.max(0, rt * rt - d * d));
      } else if (Y > b.bottom - rb) {
        const d = Y - (b.bottom - rb);
        inset = rb - Math.sqrt(Math.max(0, rb * rb - d * d));
      }
      return [b.left + inset, b.right - inset];
    },
    top: b.top,
    bottom: b.bottom,
  };
}

/** How far the echo reaches out from the outline (its 8 px bands and a margin), CSS pixels. */
export const ECHO_REACH = 11;

/** The echo's own width: a side with less room outside moves its echo onto the rim. */
export const ECHO_WIDTH = 8;

/** The rim band at its widest, and the least worth drawing, CSS pixels. */
export const RIM_MOST = 6;
export const RIM_LEAST = 2;

/** How far the rim band keeps off the screen and keys, CSS pixels. */
export const RIM_CLEAR = 2;

/** Each side's room outside the outline: the least over its middle rows (a fifth of its height in from either end),
 *  from its edge to the clipping box's. */
export function roomOutside(o: Outline, clip: Box): Record<Side, number> {
  const room = { left: Infinity, right: Infinity };
  const h = o.bottom - o.top;
  for (let y = o.top + h * 0.2; y <= o.top + h * 0.8; y += 2) {
    const e = o.at(y);
    if (!e) continue;
    room.left = Math.min(room.left, e[0] - clip.left);
    room.right = Math.min(room.right, clip.right - e[1]);
  }
  return room;
}

/** Each side's rim: from the outline's edge in to the nearest of `parts` (screen and key boxes) over the rows each
 *  spans; Infinity where none lies beside that side. */
export function rimDepth(o: Outline, parts: readonly Box[]): Record<Side, number> {
  const rim = { left: Infinity, right: Infinity };
  for (const p of parts) {
    for (let y = p.top; y <= p.bottom; y += 2) {
      const e = o.at(y);
      if (!e) continue;
      rim.left = Math.min(rim.left, p.left - e[0]);
      rim.right = Math.min(rim.right, e[1] - p.right);
    }
  }
  return rim;
}

/** Where a side's echo goes: outside (`out`), on the rim (`rim`, its band's width), or nowhere (too little room and too
 *  narrow a rim). */
export type EchoPlace = { at: "out" } | { at: "rim"; width: number } | { at: "none" };

/** Where each side's echo goes: outside while its room holds the echo's width, else on the rim, as wide as the rim
 *  allows short of the screen and keys (RIM_CLEAR), at most RIM_MOST, where that is at least RIM_LEAST. */
export function echoPlaces(room: Record<Side, number>, rim: Record<Side, number>): Record<Side, EchoPlace> {
  const place = (side: Side): EchoPlace => {
    if (room[side] >= ECHO_WIDTH) return { at: "out" };
    const width = Math.min(RIM_MOST, rim[side] - RIM_CLEAR);
    return width >= RIM_LEAST ? { at: "rim", width } : { at: "none" };
  };
  return { left: place("left"), right: place("right") };
}

/** The rim's ink: black over a light rim, white over a dark one (mean luminance over 0.3, about mid-grey). */
export function inkOf(rimLuminance: number): "dark" | "light" {
  return rimLuminance > 0.3 ? "dark" : "light";
}

/** A strip of a side's edge: the rows it spans and the range its edge takes over them. */
export interface Strip {
  top: number;
  bottom: number;
  lo: number;
  hi: number;
}

/** A side's edge cut into `n` strips of rows, each with its edge's range over them (none where the rows hold no
 *  outline). A strip's box is that range, `out` beyond it and `inside` within: the echo's reach out, the rim's in. */
export function edgeStrips(o: Outline, side: Side, n: number): Strip[] {
  const strips: Strip[] = [];
  const h = o.bottom - o.top;
  for (let k = 0; k < n; k++) {
    const top = o.top + (h * k) / n;
    const bottom = o.top + (h * (k + 1)) / n;
    let lo = Infinity;
    let hi = -Infinity;
    for (let y = top; y <= bottom; y += 1) {
      const e = o.at(Math.min(y, bottom - 0.01));
      if (!e) continue;
      const x = side === "left" ? e[0] : e[1];
      lo = Math.min(lo, x);
      hi = Math.max(hi, x);
    }
    if (lo !== Infinity) strips.push({ top, bottom, lo, hi });
  }
  return strips;
}

/** A strip's box: its edge's range with `out` beyond it (away from the phone) and `inside` within. */
export function stripBox(s: Strip, side: Side, out: number, inside: number): Box {
  return side === "left"
    ? { left: s.lo - out, top: s.top, right: s.hi + inside, bottom: s.bottom }
    : { left: s.lo - inside, top: s.top, right: s.hi + out, bottom: s.bottom };
}

/** A box and its corners (top left, top right, bottom right, bottom left) in the face's own pixels: a key on the drawn
 *  body's side, or a piece of that side's echo. */
export interface Rounded {
  x: number;
  y: number;
  w: number;
  h: number;
  r: [number, number, number, number];
}

/** The drawn body's side as echo pieces: a strip `w` wide along the body's edge (`body`, corners `top` and `bottom`),
 *  stepped out round each key on that side (`keys`), so the bands pass outside the keys. */
export function sidePieces(
  body: { x: number; y: number; w: number; h: number },
  top: number,
  bottom: number,
  w: number,
  side: Side,
  keys: readonly Rounded[],
): Rounded[] {
  const left = side === "left";
  const x = left ? body.x : body.x + body.w - w;
  const edge = (y0: number, y1: number, first: boolean, last: boolean): Rounded => {
    const t = first ? top : 0;
    const b = last ? bottom : 0;
    return { x, y: y0, w, h: y1 - y0, r: left ? [t, 0, 0, b] : [0, t, b, 0] };
  };
  const out: Rounded[] = [];
  let y = body.y;
  for (const k of [...keys].sort((p, q) => p.y - q.y)) {
    if (k.y > y) out.push(edge(y, k.y, y === body.y, false));
    // the key's box, reaching in under the body as far as the strip does
    out.push(left ? { ...k, w: k.w + w } : { ...k, x: k.x - w, w: k.w + w });
    y = Math.max(y, k.y + k.h);
  }
  if (y < body.y + body.h) out.push(edge(y, body.y + body.h, y === body.y, true));
  return out;
}

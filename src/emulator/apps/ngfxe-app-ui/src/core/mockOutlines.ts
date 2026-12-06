// SPDX-License-Identifier: MPL-2.0
// The demo core's outlines: its shapes written as `ngfxe.skin/5` rings, as its manifests spell them (corners `[x, y]`,
// rounded ones `[x, y, r]`, an ellipse as four smooth curve points, every number in hundredths), and each ring as the
// face carries it (`SkinOutline`: SVG path data and chord ring), drawn by the page's port of the crate's drawing
// (`../model/skin/ring.ts`) since the demo has no skin crate. So the page and the editor meet the demo's outlines as
// they meet a package's.

import type { Skin5Outline, Skin5Point } from "@ngfxe/core";

import { chords, hundredths, ringD } from "../model/skin/ring";
import type { SkinOutline } from "./types";

type Pt = [number, number];

/** A shape of the demo's, in a picture's pixels: a rectangle (its corners rounded to `r` where given) or the ellipse
 *  inscribed in one (`[x, y, w, h]`), or a polygon's corners. */
export type DemoShape =
  | { rect: [number, number, number, number]; r?: number }
  | { ellipse: [number, number, number, number] }
  | { polygon: Pt[] };

/** A number as the manifest writes it: in hundredths of a pixel. */
export function px(x: number): number {
  return hundredths(x) / 100;
}

/** A position or a handle in hundredths. */
function xy(p: readonly [number, number]): Pt {
  return [px(p[0]), px(p[1])];
}

/** How far an ellipse quarter's handles reach, as a share of its half axis: the circular cubic's. */
const QUARTER = 0.5523;

/** A shape of the demo's as a ring: a rectangle's four corners from its top left, clockwise, each `[x, y, r]` where
 *  rounded; an ellipse's four smooth curve points from its top, clockwise, each handle 0.5523 of its half axis; a
 *  polygon's corners. */
export function ringOf(s: DemoShape): Skin5Outline {
  if ("rect" in s) {
    const [x, y, w, h] = s.rect;
    const corner = (p: Pt): Skin5Point => (s.r === undefined ? xy(p) : [...xy(p), px(s.r)]);
    return [corner([x, y]), corner([x + w, y]), corner([x + w, y + h]), corner([x, y + h])];
  }
  if ("ellipse" in s) {
    const [x, y, w, h] = s.ellipse;
    const [cx, cy, a, b] = [x + w / 2, y + h / 2, (QUARTER * w) / 2, (QUARTER * h) / 2];
    const point = (at: Pt, out: Pt): Skin5Point => ({
      at: xy(at),
      in: xy([-out[0], -out[1]]),
      out: xy(out),
      smooth: true,
    });
    return [point([cx, y], [a, 0]), point([x + w, cy], [0, b]), point([cx, y + h], [-a, 0]), point([x, cy], [0, -b])];
  }
  return s.polygon.map(xy);
}

/** A ring as the face carries it: the path data and the chord ring the crate would send. */
export function faceOutline(ring: readonly Skin5Point[]): SkinOutline {
  return { d: ringD(ring), chords: chords(ring) };
}

/** A shape of the demo's as the face carries it. */
export function outlineOf(s: DemoShape): SkinOutline {
  return faceOutline(ringOf(s));
}

/** A ring moved by `(dx, dy)`, its handles and radii with it. */
export function moveRing(ring: readonly Skin5Point[], dx: number, dy: number): Skin5Outline {
  return ring.map((p): Skin5Point => {
    if (Array.isArray(p)) {
      const [x = 0, y = 0, r] = p as readonly number[];
      const m = xy([x + dx, y + dy]);
      return r === undefined ? m : [m[0], m[1], r];
    }
    const c = p;
    return { ...c, at: xy([c.at[0] + dx, c.at[1] + dy]) };
  });
}

/** A ring mirrored across the vertical line `x = axis`: each position and handle reflected, each radius kept (the
 *  points in the same order, so the ring runs the other way round, which a ring may). */
export function mirrorRing(ring: readonly Skin5Point[], axis: number): Skin5Outline {
  const at = (p: readonly [number, number]): Pt => [px(2 * axis - p[0]), p[1]];
  const handle = (h: readonly [number, number] | undefined): Pt | undefined => (h ? [px(-h[0]), h[1]] : undefined);
  return ring.map((p): Skin5Point => {
    if (Array.isArray(p)) {
      const [x = 0, y = 0, r] = p as readonly number[];
      const m = at([x, y]);
      return r === undefined ? m : [m[0], m[1], r];
    }
    const c = p;
    const hin = handle(c.in);
    const hout = handle(c.out);
    return {
      at: at(c.at),
      ...(hin === undefined ? {} : { in: hin }),
      ...(hout === undefined ? {} : { out: hout }),
      ...(c.smooth === true ? { smooth: true } : {}),
    };
  });
}

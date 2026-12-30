// SPDX-License-Identifier: MPL-2.0
// The display of a close up (`./closeUp.ts`) by itself, larger or smaller than it is there at Fit. The keys round it
// stay where and as large as they are: it grows in its frame (`displayRoom`), all the room there is for it between them,
// and is cut off at the frame's edges, never over a key. As far as it is smaller than the frame it stays about the place
// it has at Fit, inside the frame; as far as it is larger the frame scrolls over it (`displayIn`). Lengths are CSS pixels,
// and at every size but Fit the display begins at a whole device pixel: between two of them its own pixels would come
// out unequal.

import type { Box } from "./scene";

/** The stage a display's frame is cut from: its size, what stays free at its ends and its foot, the corner that isn't its
 *  own, and the gap between a frame and a key. */
export interface FrameStage {
  readonly w: number;
  readonly h: number;
  readonly ends: readonly [number, number];
  readonly foot: number;
  readonly corner: Box | null;
  readonly gap: number;
}

interface Edges {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

const edgesOf = ({ x, y, w, h }: Box): Edges => ({ x0: x, y0: y, x1: x + w, y1: y + h });
const boxOf = ({ x0, y0, x1, y1 }: Edges): Box => ({ x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
/** Layouts are in parts of a pixel. */
const EPS = 0.01;

/** All the room there is round `display` between the `taken` boxes: the larger of what comes of it going across first,
 *  then up and down, and the other way about. The display's own place is always in it. */
export function displayRoom(display: Box, taken: readonly Box[], stage: FrameStage): Box {
  const all = [...taken, ...(stage.corner === null || stage.corner.w <= 0 ? [] : [stage.corner])].map(edgesOf);
  const own = edgesOf(display);
  const most: Edges = {
    x0: Math.min(own.x0, stage.ends[0]),
    y0: Math.min(own.y0, stage.gap / 2),
    x1: Math.max(own.x1, stage.w - stage.ends[1]),
    y1: Math.max(own.y1, stage.h - Math.max(stage.foot, stage.gap / 2)),
  };
  const across = (r: Edges): Edges => {
    let { x0, x1 } = most;
    for (const o of all) {
      if (o.y0 - stage.gap >= r.y1 - EPS || o.y1 + stage.gap <= r.y0 + EPS) continue;
      if (o.x1 <= own.x0 + EPS) x0 = Math.max(x0, o.x1 + stage.gap);
      else if (o.x0 >= own.x1 - EPS) x1 = Math.min(x1, o.x0 - stage.gap);
    }
    return { ...r, x0: Math.min(x0, own.x0), x1: Math.max(x1, own.x1) };
  };
  const down = (r: Edges): Edges => {
    let { y0, y1 } = most;
    for (const o of all) {
      if (o.x0 - stage.gap >= r.x1 - EPS || o.x1 + stage.gap <= r.x0 + EPS) continue;
      if (o.y1 <= own.y0 + EPS) y0 = Math.max(y0, o.y1 + stage.gap);
      else if (o.y0 >= own.y1 - EPS) y1 = Math.min(y1, o.y0 - stage.gap);
    }
    return { ...r, y0: Math.min(y0, own.y0), y1: Math.max(y1, own.y1) };
  };
  const [a, b] = [boxOf(down(across(own))), boxOf(across(down(own)))];
  return a.w * a.h >= b.w * b.h ? a : b;
}

/** A display laid out in its frame. */
export interface DisplayIn {
  /** The frame, in the stage. */
  readonly frame: Box;
  /** What of the frame shows it: all but a scroll bar beside or under it. */
  readonly pane: { readonly w: number; readonly h: number };
  /** What the frame scrolls over: no smaller than `pane`. */
  readonly content: { readonly w: number; readonly h: number };
  /** The display's box in that. */
  readonly at: Box;
  /** Which ways it is larger than the frame. */
  readonly larger: { readonly x: boolean; readonly y: boolean };
  readonly dpr: number;
}

/** A place as a whole device pixel: the nearest, the next and the last one. */
const near = (v: number, dpr: number) => Math.round(v * dpr) / dpr;
const next = (v: number, dpr: number) => Math.ceil(v * dpr - EPS) / dpr;
const last = (v: number, dpr: number) => Math.floor(v * dpr + EPS) / dpr;

/** Where a display as large as `size` is in `frame`, `fit` its place at Fit (both in the stage); `bar`: how wide a scroll
 *  bar is there that takes room (0: none does); `from`: the stage's own place, which may be between two device pixels. */
export function displayIn(
  frame: Box,
  fit: Box,
  size: { readonly w: number; readonly h: number },
  bar: number,
  dpr: number,
  from: { readonly x: number; readonly y: number } = { x: 0, y: 0 },
): DisplayIn {
  let [x, y] = [size.w > frame.w + EPS, size.h > frame.h + EPS];
  // a bar for one way takes room of the other
  if (y && size.w > frame.w - bar + EPS) x = true;
  if (x && size.h > frame.h - bar + EPS) y = true;
  const pane = { w: frame.w - (y ? bar : 0), h: frame.h - (x ? bar : 0) };
  /** Along one side: the display's place, and how long what holds it is. Smaller than the pane it is about the middle it
   *  has at Fit; larger, scrolled to either end it still begins or ends at a whole pixel. */
  const side = (over: boolean, edge: number, at: number, long: number, pane: number, own: number) => {
    if (own === long && !over) return { at: at - edge, held: pane };
    const [first, end] = [next(edge, dpr) - edge, last(edge + pane, dpr) - edge];
    if (over) return { at: first, held: first + own + pane - end };
    return { at: Math.max(first, Math.min(near(at + long / 2 - own / 2, dpr) - edge, end - own)), held: pane };
  };
  const across = side(x, from.x + frame.x, from.x + fit.x, fit.w, pane.w, size.w);
  const down = side(y, from.y + frame.y, from.y + fit.y, fit.h, pane.h, size.h);
  return {
    frame,
    pane,
    content: { w: across.held, h: down.held },
    at: { x: across.at, y: down.at, ...size },
    larger: { x, y },
    dpr,
  };
}

/** A place on the display, in shares of its width and height, and where in the frame it is to be. */
export interface Held {
  readonly u: number;
  readonly v: number;
  readonly x: number;
  readonly y: number;
}

/** The display's middle in the frame's: where it is first shown larger than its frame. */
export const middleOf = ({ pane }: DisplayIn): Held => ({ u: 0.5, v: 0.5, x: pane.w / 2, y: pane.h / 2 });

/** How far the frame is scrolled for a held place to be where it is to be, or as near that as there is display. */
export function scrollTo({ pane, content, at, larger, dpr }: DisplayIn, held: Held): { x: number; y: number } {
  const along = (over: boolean, by: number, most: number) => (over ? Math.max(0, Math.min(near(by, dpr), most)) : 0);
  return {
    x: along(larger.x, at.x + held.u * at.w - held.x, content.w - pane.w),
    y: along(larger.y, at.y + held.v * at.h - held.y, content.h - pane.h),
  };
}

/** The place of the display at a point of the frame scrolled as far as `scroll`. */
export function heldAt({ at }: DisplayIn, scroll: { x: number; y: number }, point: { x: number; y: number }): Held {
  return { u: (scroll.x + point.x - at.x) / at.w, v: (scroll.y + point.y - at.y) / at.h, x: point.x, y: point.y };
}

/** What stays in the frame's middle as the display changes its size: what is there; a way it is no larger than the frame,
 *  its own middle. */
export function middleHeld(on: DisplayIn, scroll: { x: number; y: number }): Held {
  const middle = middleOf(on);
  const there = heldAt(on, scroll, middle);
  return { ...middle, u: on.larger.x ? there.u : 0.5, v: on.larger.y ? there.v : 0.5 };
}

/** What stays in the frame's middle after a scroll: what stayed there before if that is less than a pixel away, for a
 *  browser may scroll by whole pixels alone, and each layout would lose a part of one. */
export function middleAfter(on: DisplayIn, scroll: { x: number; y: number }, was: Held | null): Held {
  const now = middleHeld(on, scroll);
  if (was === null || Math.abs(now.u - was.u) * on.at.w >= 1 || Math.abs(now.v - was.v) * on.at.h >= 1) return now;
  return { ...now, u: was.u, v: was.v };
}

/** What was in the middle of the frame, in the middle of the frame as it is now: it may have changed its own size. */
export const stillMiddle = (on: DisplayIn, { u, v }: Held): Held => ({ ...middleOf(on), u, v });

/** A display as it is seen: its whole box in the stage, and the part of it that its frame shows. */
export interface DisplaySeen {
  readonly whole: Box;
  readonly seen: Box;
}

export function displaySeen({ frame, pane, at }: DisplayIn, scroll: { x: number; y: number }): DisplaySeen {
  const whole = { ...at, x: frame.x + at.x - scroll.x, y: frame.y + at.y - scroll.y };
  return { whole, seen: within(whole, { x: frame.x, y: frame.y, ...pane }) ?? { ...whole, w: 0, h: 0 } };
}

/** The part of box `a` that is in `b`; null: none is. */
export function within(a: Box, b: Box): Box | null {
  const x = Math.max(a.x, b.x);
  const y = Math.max(a.y, b.y);
  const w = Math.min(a.x + a.w, b.x + b.w) - x;
  const h = Math.min(a.y + a.h, b.y + b.h) - y;
  return w > 0 && h > 0 ? { x, y, w, h } : null;
}

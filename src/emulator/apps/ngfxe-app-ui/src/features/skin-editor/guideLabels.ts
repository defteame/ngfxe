// SPDX-License-Identifier: MPL-2.0
// Where a snap guide's label stands on the screen: at its line's middle where that is clear, else beside the line, the
// first place clear of every mark (`avoid`) and of boxes already taken (`boxes`), whole inside the canvas (`room`).
// Screen pixels.

import { dist } from "../../model/geom";
import type { ChipPlace } from "./CanvasChip";
import type { Pair } from "./viewport";

/** A box on the screen: `[x, y, w, h]`. */
export type Box = readonly [number, number, number, number];

/** A label's size on the screen, CSS pixels: its height, the width a character takes in its type, its padding. */
const LABEL = { h: 18, ch: 6.5, pad: 10 } as const;

/** How far a label keeps from a mark's middle beyond its own edge, CSS pixels. */
const CLEAR = 8;

/** How far a label keeps from a box kept clear, CSS pixels. */
const BOX_GAP = 2;

/** How far a label keeps inside the canvas's edge, CSS pixels. */
const EDGE_GAP = 4;

/** The steps off the line tried, in labels' sizes, nearest first. */
const STEPS = [0, 1, -1, 2, -2] as const;

/** The size on the screen of a label of `words`, CSS pixels. */
export function labelSize(words: string): Pair {
  return [words.length * LABEL.ch + LABEL.pad, LABEL.h];
}

/** The box of a label of `words` standing at `at` (its middle). */
export function labelBox(at: Pair, words: string): Box {
  const [w, h] = labelSize(words);
  return [at[0] - w / 2, at[1] - h / 2, w, h];
}

/** Where the label `words` of the guide from `from` to `to` stands, its middle, on a canvas of `room` (none: no edge
 *  kept): the first place clear of `avoid` and `boxes`, else the middle brought inside the canvas where that is clear
 *  of `boxes`, else null. */
function spotOf(
  from: Pair,
  to: Pair,
  words: string,
  avoid: readonly Pair[],
  boxes: readonly Box[],
  room: Pair | undefined,
): Pair | null {
  const mid: Pair = [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2];
  const len = dist(to, from);
  // across the line (upward for a level one)
  const n: Pair = len === 0 ? [0, -1] : [(to[1] - from[1]) / len, -(to[0] - from[0]) / len];
  const across: Pair = n[1] > 0 || (n[1] === 0 && n[0] < 0) ? [-n[0], -n[1]] : n;
  const [w, h] = labelSize(words);
  // a step: the label's own extent across the line, and a little more
  const step = Math.abs(across[0]) * w + Math.abs(across[1]) * h + 4;
  // whole inside the canvas: its middle kept far enough from each edge
  const inside = (c: Pair): Pair =>
    room === undefined
      ? c
      : [
          Math.min(Math.max(c[0], w / 2 + EDGE_GAP), Math.max(room[0] - w / 2 - EDGE_GAP, w / 2 + EDGE_GAP)),
          Math.min(Math.max(c[1], h / 2 + EDGE_GAP), Math.max(room[1] - h / 2 - EDGE_GAP, h / 2 + EDGE_GAP)),
        ];
  const clearOfBoxes = (c: Pair) =>
    boxes.every(
      ([x, y, bw, bh]) =>
        c[0] + w / 2 + BOX_GAP <= x ||
        c[0] - w / 2 - BOX_GAP >= x + bw ||
        c[1] + h / 2 + BOX_GAP <= y ||
        c[1] - h / 2 - BOX_GAP >= y + bh,
    );
  const clear = (c: Pair) =>
    clearOfBoxes(c) &&
    avoid.every(([x, y]) => Math.abs(x - c[0]) > w / 2 + CLEAR || Math.abs(y - c[1]) > h / 2 + CLEAR);
  for (const k of STEPS) {
    const c = inside([mid[0] + across[0] * step * k, mid[1] + across[1] * step * k]);
    if (clear(c)) return c;
  }
  const c = inside(mid);
  return clearOfBoxes(c) ? c : null;
}

/** Where the label `words` of the guide from `from` to `to` stands, its middle: the first place clear of `avoid`, else
 *  the middle, brought inside a canvas of `room`. */
export function labelAt(from: Pair, to: Pair, words: string, avoid: readonly Pair[], room?: Pair): Pair {
  return spotOf(from, to, words, avoid, [], room) ?? [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2];
}

/** Each guide's label, longest guide first, each clear of those placed before; null for one with no clear place. */
export function labelsAt(
  guides: readonly { readonly from: Pair; readonly to: Pair; readonly words: string }[],
  avoid: readonly Pair[],
  boxes: readonly Box[],
  room?: Pair,
): (Pair | null)[] {
  const order = guides.map((g, i) => ({ g, i })).sort((a, b) => dist(b.g.to, b.g.from) - dist(a.g.to, a.g.from));
  const placed: Box[] = [...boxes];
  const out: (Pair | null)[] = guides.map(() => null);
  for (const { g, i } of order) {
    const at = spotOf(g.from, g.to, g.words, avoid, placed, room);
    out[i] = at;
    if (at !== null) placed.push(labelBox(at, g.words));
  }
  return out;
}

/** A chip's box's corner from its point, in its size, by its place (`./CanvasChip.tsx`'s). */
const FROM: Readonly<Record<ChipPlace, Pair>> = {
  middle: [-0.5, -0.5],
  above: [-0.5, -1],
  "above-start": [0, -1],
  "above-end": [-1, -1],
  below: [-0.5, 0],
  "below-start": [0, 0],
  "below-end": [-1, 0],
};

/** A spot a chip may take: its point and its place against it. */
export interface ChipSpot {
  readonly at: Pair;
  readonly place: ChipPlace;
}

/** The first of `spots` where a chip stands whole inside `room`, clear of `avoid` (by `clear` px) and `boxes`; null
 *  where none is (left out rather than drawn over a mark, a chip, a bar or the edge). */
export function chipSpot(
  spots: readonly ChipSpot[],
  words: string,
  avoid: readonly Pair[],
  boxes: readonly Box[],
  room: Box,
  clear = CLEAR,
): (ChipSpot & { readonly box: Box }) | null {
  const [w, h] = labelSize(words);
  for (const s of spots) {
    const [fx, fy] = FROM[s.place];
    const box: Box = [s.at[0] + fx * w, s.at[1] + fy * h, w, h];
    const inside =
      box[0] >= room[0] && box[1] >= room[1] && box[0] + w <= room[0] + room[2] && box[1] + h <= room[1] + room[3];
    const apart = boxes.every(
      ([x, y, bw, bh]) =>
        box[0] + w + BOX_GAP <= x ||
        box[0] - BOX_GAP >= x + bw ||
        box[1] + h + BOX_GAP <= y ||
        box[1] - BOX_GAP >= y + bh,
    );
    const clearOf = avoid.every(
      ([x, y]) => x < box[0] - clear || x > box[0] + w + clear || y < box[1] - clear || y > box[1] + h + clear,
    );
    if (inside && apart && clearOf) return { ...s, box };
  }
  return null;
}

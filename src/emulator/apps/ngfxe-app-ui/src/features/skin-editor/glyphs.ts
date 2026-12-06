// SPDX-License-Identifier: MPL-2.0
// How the canvas draws its marks: one colour per role (blue points, orange what shapes a curve, teal the mirror,
// magenta guides, red findings), the same in every theme (`edit-*` tokens); shape tells the kind, fill whether it is
// selected. Every mark and line is cased in a dark and a light rim so it reads on any picture. Sizes are CSS pixels at
// every zoom, 1.4 times larger under a finger (`MarkScale`). The element a press takes and the tests find
// (`data-handle`, `data-shape`) is the mark itself, drawn over its casing.

import { createContext, useContext } from "react";

/** How much larger every mark is drawn under a finger (its size, its hover ring's gap, the ×). */
export const FINGER_SCALE = 1.4;

/** The marks' scale on the canvas drawn now: 1, or `FINGER_SCALE` where the person works by touch. */
export const MarkScale = createContext(1);

/** The marks' scale where it is read. */
export function useMarkScale(): number {
  return useContext(MarkScale);
}

/** What a mark or a line is for: its colour (`neutral`: a box's corner, a selection's handle, white edged in black). */
export type MarkRole = "point" | "control" | "mirror" | "guide" | "finding" | "neutral";

/** A mark's outline: a square, a square with one rounded corner (turned so that corner faces its outline's corner), a
 *  circle, a diamond, a ring with a dot at its middle (◎). */
export type Glyph = "square" | "rounded" | "circle" | "diamond" | "ring";

/** Every mark: colour, shape and size, CSS pixels. Within a colour no two share a shape, and across colours no two
 *  share shape and size, so a mark is told apart without its colour. */
export const MARKS = {
  /** a corner of the outline edited (a curve point that is not smooth too) */
  corner: { role: "point", glyph: "square", size: 9 },
  /** a rounded corner, on its arc's middle, its rounded corner facing the corner it rounds */
  rounded: { role: "point", glyph: "rounded", size: 9 },
  /** a smooth point */
  smooth: { role: "point", glyph: "circle", size: 10 },
  /** a curve's handle, at the end of its line */
  handle: { role: "control", glyph: "circle", size: 7 },
  /** a corner's radius dot */
  radius: { role: "control", glyph: "ring", size: 9 },
  /** a fair curve's control point, over the point it stands for */
  control: { role: "control", glyph: "diamond", size: 8 },
  /** a box's corner (a screen's, the frame's), and a selection's handle to scale it */
  box: { role: "neutral", glyph: "square", size: 7 },
  /** a selection's knob to turn it */
  turn: { role: "neutral", glyph: "circle", size: 11 },
  /** what a snap's guide holds to */
  target: { role: "guide", glyph: "circle", size: 5 },
  /** the mirror's axis's knob */
  knob: { role: "mirror", glyph: "circle", size: 12 },
} as const satisfies Readonly<Record<string, { role: MarkRole; glyph: Glyph; size: number }>>;

/** A mark's kind (`MARKS`'). */
export type MarkKind = keyof typeof MARKS;

/** A hovered mark's ring: how far outside the mark it stands and its width, CSS pixels; a point's image across the
 *  axis, its ×'s size. */
export const HOVER = { gap: 3, width: 2 } as const;

export const CROSS = 7;

/** A mark's line width, CSS pixels: the glyph's own edge. */
export const EDGE = 1.5;

/** A rim's width, CSS pixels, each. */
export const RIM = 1;

export const FILL: Readonly<Record<MarkRole, string>> = {
  point: "fill-edit-point",
  control: "fill-edit-control",
  mirror: "fill-edit-mirror",
  guide: "fill-edit-guide",
  finding: "fill-edit-finding",
  neutral: "fill-edit-rim-dark",
};

export const STROKE: Readonly<Record<MarkRole, string>> = {
  point: "stroke-edit-point",
  control: "stroke-edit-control",
  mirror: "stroke-edit-mirror",
  guide: "stroke-edit-guide",
  finding: "stroke-edit-finding",
  neutral: "stroke-edit-rim-dark",
};

/** A line's colour for `role`: the role's own, a neutral one white (over its dark under-stroke). */
export function lineStroke(role: MarkRole): string {
  return role === "neutral" ? "stroke-edit-rim-light" : STROKE[role];
}

/** What a casing takes: nothing (the press is the mark's), no word for a screen reader. */
export const DECOR = { "aria-hidden": true, pointerEvents: "none", "data-casing": "" } as const;

export type Data = Readonly<Record<`data-${string}`, string | undefined>>;

/** A line's under-stroke: a pixel wider each side than `width`, dark. */
export function casingWidth(width: number): number {
  return width + 2 * RIM;
}

/** A square `2h` across at `at` with its corner `toward` (a direction) rounded by a third of its side, as path data:
 *  the square turned so that its rounded corner faces that way. */
export function roundedSquare(at: readonly [number, number], h: number, toward: readonly [number, number]): string {
  const n = Math.sqrt(toward[0] * toward[0] + toward[1] * toward[1]);
  const [ux, uy] = n > 0 ? [toward[0] / n, toward[1] / n] : [Math.SQRT1_2, Math.SQRT1_2];
  // the square's axes: its rounded corner (h, h) along `toward`
  const a: [number, number] = [(ux - uy) * Math.SQRT1_2, (uy + ux) * Math.SQRT1_2];
  const b: [number, number] = [(ux + uy) * Math.SQRT1_2, (uy - ux) * Math.SQRT1_2];
  const p = (s: number, t: number) => {
    const x = at[0] + (a[0] * s + b[0] * t) * h;
    const y = at[1] + (a[1] * s + b[1] * t) * h;
    return `${String(x)} ${String(y)}`;
  };
  const r = 2 / 3;
  // round from (1, -1) up the side to the rounded corner (1, 1), across it, and on round the square
  return `M ${p(1, -1)} L ${p(1, 1 - r)} Q ${p(1, 1)} ${p(1 - r, 1)} L ${p(-1, 1)} L ${p(-1, -1)} Z`;
}

/** A glyph's outline at `at`, `size` CSS pixels across (`k`: a screen pixel in picture pixels), as SVG attributes. */
export function glyphOf(
  glyph: Exclude<Glyph, "ring">,
  at: readonly [number, number],
  size: number,
  k: number,
  toward: readonly [number, number] = [1, 1],
) {
  const h = (size / 2) * k;
  const [x, y] = at;
  if (glyph === "square") return { tag: "rect" as const, attrs: { x: x - h, y: y - h, width: 2 * h, height: 2 * h } };
  if (glyph === "rounded") return { tag: "path" as const, attrs: { d: roundedSquare(at, h, toward) } };
  if (glyph === "circle") return { tag: "circle" as const, attrs: { cx: x, cy: y, r: h } };
  const d = (r: number) =>
    `M ${String(x)} ${String(y - r)} L ${String(x + r)} ${String(y)} L ${String(x)} ${String(y + r)} L ${String(x - r)} ${String(y)} Z`;
  return { tag: "path" as const, attrs: { d: d(h * 1.3) } };
}

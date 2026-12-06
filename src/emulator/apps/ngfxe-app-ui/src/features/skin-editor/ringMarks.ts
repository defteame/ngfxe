// SPDX-License-Identifier: MPL-2.0
// How the canvas draws an outline being edited and what a tool shows while it works, from the editing model's lists
// (`model/skin-edit/marks.ts`'s `marksOf`, a tool's `ToolOut`) in `./glyphs.ts`'s glyphs: an outline's marks (handles
// and dots drawn first, so points are on top, as a press takes them), the Pen's open outline with its rubber band and
// close ring, mirror ghosts, Reshape's reach, the radius readout and the selection's transform handles, each in its own
// file. This module holds their shared path data, mark kinds and drawing order.

import type { Pt } from "../../model/skin-edit/document";
import type { Glyph as EditGlyph } from "../../model/skin-edit/marks";
import type { MarkKind } from "./glyphs";

/** A mark kind of the editing model's (`marks.ts`'s `Glyph`) as the canvas draws it. */
export const KIND: Readonly<Record<EditGlyph, MarkKind>> = {
  corner: "corner",
  rounded: "rounded",
  smooth: "smooth",
  handle: "handle",
  radius: "radius",
  control: "control",
  box: "box",
};

/** The order marks are drawn in, bottom first: a radius dot, a control point, a handle, then a point (what lies on top
 *  is taken first). */
export const LAYER: Readonly<Record<EditGlyph, number>> = {
  radius: 0,
  control: 1,
  handle: 2,
  box: 3,
  corner: 3,
  rounded: 3,
  smooth: 3,
};

/** How far the close ring stands out from the first point's mark, CSS pixels. */
export const CLOSE_RING_GAP = 4;

/** A circle of radius `r` round `at` as path data. */
export function circleD(at: Pt, r: number): string {
  return `M ${String(at[0] - r)} ${String(at[1])} a ${String(r)} ${String(r)} 0 1 0 ${String(2 * r)} 0 a ${String(r)} ${String(r)} 0 1 0 ${String(-2 * r)} 0`;
}

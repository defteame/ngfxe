// SPDX-License-Identifier: MPL-2.0
// On `ngfxe.skin/5`, the scale tool: two clicks, two points of the picture a known length apart (each snapped); the
// second, once let go, gives the pixels between them (`ToolOut.measured`), and the page asks the millimetres they are,
// setting the view's `scale`; the tool is then done, the canvas given back to the select tool. A line follows the
// pointer from the first point, and the second point follows the press until it is let go; Escape gives the first
// point up.

import type { Pt } from "../document";
import { dist } from "../geom";
import { released, snapFor } from "./common";
import type { Tool, ToolOut } from "./tool";

/** The scale tool's state: no point yet, its first point, or its second pressed and not yet let go. */
export type ScaleState =
  | { readonly kind: "idle" }
  | { readonly kind: "first"; readonly at: Pt }
  | { readonly kind: "second"; readonly from: Pt; readonly at: Pt };

const IDLE: ScaleState = { kind: "idle" };

/** The scale tool's words for the hint line: before its first point, and after. */
export const SCALE_WORDS = "Scale: click two points a known distance apart";
const SECOND_WORDS = "Scale: click the second point · Escape: cancel";

export const scaleTool: Tool<ScaleState> = {
  id: "scale",
  words: SCALE_WORDS,
  start: () => IDLE,

  pointer(s, e, ctx): ToolOut<ScaleState> {
    const p = snapFor(e.at, e, ctx, []);
    const hover = (words: string) => (e.type === "move" ? { hover: { target: null, cursor: "crosshair", words } } : {});
    if (s.kind === "idle") {
      return e.type === "down"
        ? { state: { kind: "first", at: p.at }, guides: p.guides, hover: null }
        : { state: s, guides: p.guides, cursor: "crosshair", ...hover(SCALE_WORDS) };
    }
    if (s.kind === "second") {
      if (e.type === "cancel") return { state: IDLE, guides: [] };
      // let go: measured once, the dialog asked only now (a finger's tap ends on what it would open), back to Select
      if (released(e)) {
        const px = dist(s.from, p.at);
        if (px === 0) return { state: { kind: "first", at: s.from }, guides: [] };
        return { state: IDLE, measured: { from: s.from, to: p.at, px }, guides: [], tool: "select" };
      }
      const held = { kind: "line", from: s.from, to: p.at } as const;
      return { state: { ...s, at: p.at }, guides: [held, ...p.guides], cursor: "crosshair" };
    }
    const line = { kind: "line", from: s.at, to: p.at } as const;
    if (e.type === "down") return { state: { kind: "second", from: s.at, at: p.at }, guides: [line, ...p.guides] };
    if (e.type === "cancel") return { state: IDLE, guides: [] };
    return { state: s, guides: [line, ...p.guides], cursor: "crosshair", ...hover(SECOND_WORDS) };
  },

  key(s, e): ToolOut<ScaleState> {
    if (e.type === "down" && e.key === "Escape" && s.kind !== "idle") return { state: IDLE, guides: [], handled: true };
    return { state: s };
  },
};

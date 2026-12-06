// SPDX-License-Identifier: MPL-2.0
// On `ngfxe.skin/5`, the hand tool (H, or Space held): a drag pans the canvas, the picture's point under the pointer
// staying under it; the arrows pan it (Shift ten times as far, as everywhere in the editor).

import type { Pt } from "../document";
import { arrowPan, released } from "./common";
import type { Tool, ToolOut } from "./tool";

/** The hand's state: nothing under way, or a pan from the picture's point `from`. */
export type HandState = { readonly kind: "idle" } | { readonly kind: "pan"; readonly from: Pt };

const IDLE: HandState = { kind: "idle" };

/** The hand's words for the hint line. */
export const HAND_WORDS = "Hand: drag to pan · the arrows pan too";

export const handTool: Tool<HandState> = {
  id: "hand",
  words: HAND_WORDS,
  start: () => IDLE,

  pointer(s, e, ctx): ToolOut<HandState> {
    if (e.type === "down") return { state: { kind: "pan", from: e.at }, cursor: "grabbing", hover: null };
    if (s.kind !== "pan") {
      const hover = { target: null, cursor: "grab", words: HAND_WORDS };
      return { state: s, cursor: "grab", ...(e.type === "move" ? { hover } : {}) };
    }
    if (e.type === "move" && !released(e)) {
      // the canvas moved by the pointer's way from where it took the picture, in screen pixels: that point stays
      // under the pointer, and the next event's comes back to it
      return {
        state: s,
        pan: [(e.at[0] - s.from[0]) * ctx.zoom, (e.at[1] - s.from[1]) * ctx.zoom],
        cursor: "grabbing",
      };
    }
    return { state: IDLE, cursor: "grab" };
  },

  key(s, e): ToolOut<HandState> {
    const pan = e.type === "down" ? arrowPan(e.key, e.shift) : undefined;
    return pan === undefined ? { state: s } : { state: s, pan, handled: true };
  },
};

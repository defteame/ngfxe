// SPDX-License-Identifier: MPL-2.0
// The hand tool: a drag pans, the picture's point under the pointer staying there; the arrows pan (Shift ten times as
// far, as everywhere in the editor).

import { describe, expect, it } from "vitest";

import { ctxOf, keyIn, ptr } from "../../../test/skinTools";
import { handTool } from "./hand";

describe("the hand tool", () => {
  it("pans as the pointer drags, the picture's point under it staying there; the arrows pan too", () => {
    const c = ctxOf(undefined, { zoom: 2 });
    const down = handTool.pointer(handTool.start(), ptr("down", [100, 100]), c);
    expect(handTool.pointer(down.state, ptr("move", [105, 98]), c).pan).toEqual([10, -4]);
    expect(handTool.pointer(down.state, ptr("up", [105, 98]), c).state).toEqual({ kind: "idle" });
    expect(handTool.key(handTool.start(), keyIn("ArrowRight"), c).pan).toEqual([-40, 0]);
    expect(handTool.key(handTool.start(), keyIn("ArrowDown", { shift: true }), c).pan).toEqual([0, -400]);
  });
});

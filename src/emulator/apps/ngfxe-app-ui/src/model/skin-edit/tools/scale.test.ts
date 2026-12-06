// SPDX-License-Identifier: MPL-2.0
// The scale tool: two clicks, the pixels between them given once the second is let go for the page to ask their
// millimetres, then back to Select.

import { describe, expect, it } from "vitest";

import { ctxOf, keyIn, ptr } from "../../../test/skinTools";
import { scaleTool } from "./scale";

describe("the scale tool", () => {
  it("measures between two clicks, a line following the pointer from the first", () => {
    const c = ctxOf();
    const first = scaleTool.pointer(scaleTool.start(), ptr("down", [0, 0]), c);
    expect(first.state).toEqual({ kind: "first", at: [0, 0] });
    const moving = scaleTool.pointer(first.state, ptr("move", [30, 40]), c);
    expect(moving.guides).toEqual([{ kind: "line", from: [0, 0], to: [30, 40] }]);
    // the second pressed: nothing measured, nothing asked, while it is held
    const pressed = scaleTool.pointer(moving.state, ptr("down", [30, 40]), c);
    expect(pressed.measured).toBeUndefined();
    expect(pressed.tool).toBeUndefined();
    // let go: measured once, back to Select (a second measure is the tool taken again)
    const second = scaleTool.pointer(pressed.state, ptr("up", [30, 40]), c);
    expect(second).toMatchObject({ state: { kind: "idle" }, measured: { from: [0, 0], to: [30, 40], px: 50 } });
    expect(second.tool).toBe("select");
    // the second click on the first point: no length, the first point kept
    const same = scaleTool.pointer(scaleTool.pointer(first.state, ptr("down", [0, 0]), c).state, ptr("up", [0, 0]), c);
    expect(same.measured).toBeUndefined();
    expect(same.state).toEqual({ kind: "first", at: [0, 0] });
  });

  it("lets the second point follow the press until it is let go, and Escape gives it up", () => {
    const c = ctxOf();
    const first = scaleTool.pointer(scaleTool.start(), ptr("down", [0, 0]), c);
    const pressed = scaleTool.pointer(first.state, ptr("down", [30, 40]), c);
    const held = scaleTool.pointer(pressed.state, ptr("move", [60, 80]), c);
    expect(held.measured).toBeUndefined();
    expect(held.guides?.[0]).toEqual({ kind: "line", from: [0, 0], to: [60, 80] });
    expect(scaleTool.pointer(held.state, ptr("up", [60, 80]), c).measured?.px).toBe(100);
    expect(scaleTool.key(held.state, keyIn("Escape"), c)).toMatchObject({ state: { kind: "idle" }, handled: true });
  });

  it("gives the first point up with Escape", () => {
    const c = ctxOf();
    const first = scaleTool.pointer(scaleTool.start(), ptr("down", [0, 0]), c);
    expect(scaleTool.key(first.state, keyIn("Escape"), c)).toMatchObject({ state: { kind: "idle" }, handled: true });
    expect(scaleTool.key(scaleTool.start(), keyIn("Escape"), c).handled).toBeUndefined();
  });
});

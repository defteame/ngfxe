// SPDX-License-Identifier: MPL-2.0
// Placing (`./place.ts`): the row placed and the chain on from it (the rows after it, then those before); after a shape
// is drawn, the next row the view does not place yet, skipping a partner the mirror drew; none left at the end.

import { describe, expect, it } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { ctxOf, FRONT, keyAt, ptr } from "../../test/skinTools";
import { docOf, placedShape, type Outline, type SkinDoc } from "./document";
import { axisUpright } from "./axis";
import { expectedBox, keypadBox, nextPlacing, placedOn, placingFrom, type PlaceItem } from "./place";
import { rectTool } from "./tools/draw";
import type { ToolCtx, ToolOut } from "./tools/tool";

/** A key's row. */
const row = (key: string): PlaceItem => ({ target: { kind: "key", key }, name: key });

/** A rectangle drawn from (100, 700) to (140, 740). */
function drawn(c: ToolCtx): ToolOut<unknown> {
  const down = rectTool.pointer(rectTool.start(), ptr("down", [100, 700]), c);
  const move = rectTool.pointer(down.state, ptr("move", [140, 740]), c);
  return rectTool.pointer(move.state, ptr("up", [140, 740]), c);
}

describe("placing", () => {
  it("places a row and chains on through the rows after it, then those before it", () => {
    const rows = ["volup", "voldown", "power", "hook"].map(row);
    expect(placingFrom(rows, 2)).toEqual({ ...row("power"), chain: [row("hook"), row("volup"), row("voldown")] });
    expect(placingFrom(rows, 9)).toBeNull();
  });

  it("the chain skips a partner the mirror drew", () => {
    // keys 4, 6 and 8 left out of the tests' front: 4 placed, under the mirror, draws 6 with it
    const doc = docOf(testPackage());
    const placing = placingFrom([row("4"), row("6"), row("8")], 0);
    if (placing === null) throw new Error("no placing");
    const c = ctxOf(doc, { target: placing.target, mirror: true });
    const up = drawn(c);
    const after = up.doc ?? doc;
    expect(up.placed).toEqual(keyAt(4));
    expect(placedOn(after, FRONT, row("4"))).toBe(true);
    expect(placedOn(after, FRONT, row("6"))).toBe(true);
    // on to 8, 6 passed over; once 8 is placed, none left
    expect(nextPlacing(after, FRONT, placing)).toEqual({ ...row("8"), chain: [] });
    expect(nextPlacing(after, FRONT, { ...row("8"), chain: [] })).toBeNull();
    // the mirror off: 6 not drawn, the chain on to it
    const alone = drawn({ ...c, mirror: false });
    expect(nextPlacing(alone.doc ?? doc, FRONT, placing)?.name).toBe("6");
  });

  it("expects a keypad key where the keys placed lay the keypad's grid out, its partner not placed", () => {
    // the tests' front: 1 and 2 on the keypad's first row; 4 and 8 added a row and two rows down
    const box = (x: number, y: number): Outline => ({
      kind: "ring",
      ring: [
        [x, y],
        [x + 80, y],
        [x + 80, y + 50],
        [x, y + 50],
      ],
    });
    let doc: SkinDoc = docOf(testPackage());
    doc = placedShape(doc, FRONT, { kind: "key", key: "4" }, box(100, 700)).doc;
    doc = placedShape(doc, FRONT, { kind: "key", key: "8" }, box(260, 800)).doc;
    const five = keypadBox(doc, FRONT, "5");
    if (five === undefined) throw new Error("no box for 5");
    // its middle a column right of 4 and a row down of 2, its size the keys'
    expect((five[0] + five[2]) / 2).toBeCloseTo(300, 0);
    expect((five[1] + five[3]) / 2).toBeCloseTo(725, 0);
    expect(five[2] - five[0]).toBeCloseTo(80, 6);
    // a key whose partner is not placed (7's, 9): the grid says; a key off the keypad: nothing
    const axis = axisUpright(300, 0);
    const seven = expectedBox(doc, FRONT, { ...row("7"), chain: [] }, axis);
    expect(seven).toEqual(keypadBox(doc, FRONT, "7"));
    expect(expectedBox(doc, FRONT, { ...row("volup"), chain: [] }, axis)).toBeUndefined();
    // too few keys to lay a grid out: none
    expect(keypadBox(docOf(testPackage()), FRONT, "5")).toBeUndefined();
  });
});

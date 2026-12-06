// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { docOf, type ShapeRef } from "./document";
import { lockedAt, lockedWords, pick, pickBelow, stackAt, type LayerView, type PickCtx } from "./pick";

const FRONT = { look: 0, view: 0 } as const;
const at = (kind: ShapeRef["kind"], index: number): ShapeRef => ({ ...FRONT, kind, index });
const ALL: LayerView = {
  shown: { frame: true, screens: true, keys: true, caps: true, lights: true, moves: true },
  locked: { frame: false, screens: false, keys: false, caps: false, lights: false, moves: false },
};
const ctx = (over: Partial<PickCtx> = {}): PickCtx => ({
  doc: docOf(testPackage()),
  view: FRONT,
  layers: ALL,
  zoom: 1,
  pointer: "mouse",
  ...over,
});

describe("the pick on ngfxe.skin/5", () => {
  it("takes the smallest shape holding the point, a cap not through its hole, the frame by its border", () => {
    expect(pick(ctx(), [140, 625])).toEqual(at("key", 0));
    // the ellipse key 2, inside its curve
    expect(pick(ctx(), [300, 625])).toEqual(at("key", 1));
    // the cap of up and down: on it, and not through its hole
    expect(pick(ctx(), [260, 510])).toEqual(at("cap", 0));
    expect(pick(ctx(), [300, 530])).toBeUndefined();
    // inside the frame, away from everything: nothing; on its border: the frame
    expect(pick(ctx(), [60, 300])).toBeUndefined();
    expect(pick(ctx(), [12, 300])).toEqual({ ...FRONT, kind: "frame", index: 0 });
  });

  it("walks the stack down from the selection, and takes nothing on a locked layer", () => {
    // the keypad light (100..500, 580..590) and the move (10..590, 20..60) do not meet; the screen and the display
    // light share their box: the light, drawn above, first
    const stack = stackAt(ctx(), [300, 300]);
    expect(stack).toEqual([at("light", 1), at("screen", 0)]);
    expect(pickBelow(ctx(), [300, 300], [at("light", 1)])).toEqual(at("screen", 0));
    const locked: LayerView = { ...ALL, locked: { ...ALL.locked, lights: true } };
    expect(pick(ctx({ layers: locked }), [300, 300])).toEqual(at("screen", 0));
  });

  it("says a press lands on a locked list's shape where it takes nothing else", () => {
    const keys: LayerView = { ...ALL, locked: { ...ALL.locked, keys: true } };
    // key 1 locked: nothing taken, its list said
    expect(pick(ctx({ layers: keys }), [140, 625])).toBeUndefined();
    expect(lockedAt(ctx({ layers: keys }), [140, 625])).toBe("keys");
    expect(lockedWords("keys")).toBe("Keys are locked: unlock them in Structure to edit them");
    expect(lockedWords("frame")).toBe("The frame is locked: unlock it in Structure to edit it");
    // unlocked, or on nothing, or where the press takes an unlocked shape (the screen under the locked light): none
    expect(lockedAt(ctx(), [140, 625])).toBeUndefined();
    expect(lockedAt(ctx({ layers: keys }), [60, 300])).toBeUndefined();
    const lights: LayerView = { ...ALL, locked: { ...ALL.locked, lights: true } };
    expect(lockedAt(ctx({ layers: lights }), [300, 300])).toBeUndefined();
    // a hidden list is not there to land on
    const hidden: LayerView = { shown: { ...ALL.shown, keys: false }, locked: keys.locked };
    expect(lockedAt(ctx({ layers: hidden }), [140, 625])).toBeUndefined();
  });
});

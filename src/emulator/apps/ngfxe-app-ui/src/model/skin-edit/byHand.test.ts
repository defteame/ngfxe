// SPDX-License-Identifier: MPL-2.0
// Outlines set by hand (`./byHand.ts`), over the tests' package: what a reshape, a move or a drawing marks, what it
// leaves, and a shape matched by its name where its list changed length.

import { describe, expect, it } from "vitest";

import { testPackage } from "../../test/skinDoc";
import { setByHand } from "./byHand";
import { docOf, movedShapes, placedShape, viewAt, withOutline, withoutShape } from "./document";

const FRONT = { look: 0, view: 0 } as const;
const doc = () => docOf(testPackage());

describe("outlines set by hand", () => {
  it("sets a key moved or reshaped by hand, and leaves the rest as they were", () => {
    const before = doc();
    const moved = movedShapes(before, [{ ...FRONT, kind: "key", index: 0 }], [5, 0]);
    const r = setByHand(before, moved, FRONT);
    const keys = viewAt(r.doc, FRONT)?.keys ?? [];
    expect(keys[0]?.pinned).toBe(true);
    expect(keys.slice(1, 3).map((k) => k.pinned)).toEqual([undefined, undefined]);
    expect(r.pinned).toEqual(["key 1"]);
  });

  it("leaves a key set by hand already as it is, and says nothing of it", () => {
    const before = doc();
    // the power key is pinned in the tests' package
    expect(viewAt(before, FRONT)?.keys?.[3]?.pinned).toBe(true);
    const moved = movedShapes(before, [{ ...FRONT, kind: "key", index: 3 }], [0, 4]);
    const r = setByHand(before, moved, FRONT);
    expect(r.pinned).toEqual([]);
    expect(r.doc).toBe(moved);
  });

  it("sets a key drawn anew, matched by its name where its list grew", () => {
    const before = doc();
    const drawn = placedShape(
      before,
      FRONT,
      { kind: "key", key: "7" },
      {
        kind: "ring",
        ring: [
          [10, 900],
          [40, 900],
          [40, 930],
        ],
      },
    ).doc;
    const r = setByHand(before, drawn, FRONT);
    const keys = viewAt(r.doc, FRONT)?.keys ?? [];
    expect(keys.at(-1)).toMatchObject({ key: "7", pinned: true });
    expect(keys.slice(0, 3).every((k) => k.pinned === undefined)).toBe(true);
    expect(r.pinned).toEqual(["key 7"]);
  });

  it("sets a cap whose outline or hole changed; a key taken out sets nothing", () => {
    const before = doc();
    const cap = { ...FRONT, kind: "cap", index: 0 } as const;
    const holed = withOutline(
      before,
      cap,
      {
        kind: "ring",
        ring: [
          [291, 521],
          [309, 521],
          [309, 539],
          [291, 539],
        ],
      },
      true,
    );
    const r = setByHand(before, holed, FRONT);
    expect(viewAt(r.doc, FRONT)?.caps?.[0]?.pinned).toBe(true);
    expect(r.pinned).toEqual(["the cap of up and down"]);
    const gone = withoutShape(before, { ...FRONT, kind: "key", index: 1 });
    expect(setByHand(before, gone, FRONT).pinned).toEqual([]);
  });

  it("leaves lights and screens, which carry no mark, as they were", () => {
    const before = doc();
    const moved = movedShapes(
      before,
      [
        { ...FRONT, kind: "light", index: 0 },
        { ...FRONT, kind: "screen", index: 0 },
      ],
      [3, 3],
    );
    const r = setByHand(before, moved, FRONT);
    expect(r.doc).toBe(moved);
    expect(r.pinned).toEqual([]);
  });
});

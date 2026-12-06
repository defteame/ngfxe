// SPDX-License-Identifier: MPL-2.0
// A view's mirror frame (`./axis.ts`'s `viewFrameOf`): its parts by the face's pairs and middle column (a pinned key
// left out, a pinned cap counted), each part's middle the area centroid of its chord ring.
import type { Skin5Key, Skin5View } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { axisMirror, middleOfPart, partsOfView, viewFrameOf, type Pt } from "./axis";

/** A key `name` as a box `[x, y, w, h]`, its corners rounded to `r`, starting at `from` (0: its top left). */
function key(name: string, [x, y, w, h]: readonly number[], r = 0, from = 0, pinned = false): Skin5Key {
  const corners: [number, number][] = [
    [x ?? 0, y ?? 0],
    [(x ?? 0) + (w ?? 0), y ?? 0],
    [(x ?? 0) + (w ?? 0), (y ?? 0) + (h ?? 0)],
    [x ?? 0, (y ?? 0) + (h ?? 0)],
  ];
  const ring = [...corners.slice(from), ...corners.slice(0, from)].map(([a, b]) =>
    r > 0 ? ([a, b, r] as [number, number, number]) : ([a, b] as [number, number]),
  );
  return { key: name, outline: ring, ...(pinned ? { pinned: true } : {}) };
}

/** A keypad mirrored about x = 100: three pairs and the middle column, each key 16 × 10. */
function keypad(more: readonly Skin5Key[] = []): Skin5View {
  const row = (y: number, l: string, m: string, r: string): Skin5Key[] => [
    key(l, [60, y, 16, 10], 2),
    key(m, [92, y, 16, 10], 2, 2),
    key(r, [124, y, 16, 10], 2, 1),
  ];
  return {
    side: "front",
    frame: [0, 0, 200, 300],
    picture: { file: "front.webp", credit: "the test's" },
    keys: [...row(100, "1", "2", "3"), ...row(120, "4", "5", "6"), ...row(140, "7", "8", "9"), ...more],
  };
}

const near = (a: Pt | undefined, b: Pt, within: number) =>
  a !== undefined && Math.hypot(a[0] - b[0], a[1] - b[1]) <= within;

describe("the mirror frame of a /5 view", () => {
  it("finds the axis from the pairs' and the middle column's area centroids, wherever a ring starts", () => {
    const view = keypad();
    const parts = partsOfView(view);
    expect(parts.pairs.length).toBe(3);
    expect(parts.centres.length).toBe(3);
    // key 2 starts at its bottom right, key 3 at its top right: their middles as a box's
    expect(near(middleOfPart(view, { key: 1 }), [100, 105], 1e-9)).toBe(true);
    expect(near(middleOfPart(view, { key: 2 }), [132, 105], 1e-9)).toBe(true);
    const f = viewFrameOf(view);
    expect(f?.pairs).toBe(3);
    const axis = f?.axis;
    if (axis === undefined) throw new Error("a frame");
    expect(near(axisMirror(axis, [68, 105]), [132, 105], 1e-6)).toBe(true);
    expect(near(axisMirror(axis, [100, 300]), [100, 300], 1e-6)).toBe(true);
  });

  it("leaves a pinned key out, counts a pinned cap, and takes a cap's keys as the cap's", () => {
    // key 5 moved off the axis: counted, it tilts the frame; pinned, it is left out
    const off = keypad();
    const moved = (pinned: boolean): Skin5View => ({
      ...off,
      keys: (off.keys ?? []).map((k) => (k.key === "5" ? key("5", [97, 120, 16, 10], 2, 0, pinned) : k)),
    });
    expect(partsOfView(moved(false)).centres.length).toBe(3);
    expect(partsOfView(moved(true)).centres.length).toBe(2);
    const axis = viewFrameOf(moved(true))?.axis;
    if (axis === undefined) throw new Error("a frame");
    expect(near(axisMirror(axis, [68, 125]), [132, 125], 1e-6)).toBe(true);
    // a key a cap carries is the cap's part, not its own
    const capped: Skin5View = {
      ...off,
      keys: [...(off.keys ?? []), key("up", [92, 60, 16, 8]), key("down", [92, 80, 16, 8])],
      caps: [{ keys: ["up", "down"], outline: key("", [90, 58, 20, 32], 3).outline }],
    };
    const parts = partsOfView(capped);
    expect(parts.centres).toContainEqual({ cap: 0 });
    expect(parts.centres.some((p) => "key" in p && capped.keys?.[p.key]?.key === "up")).toBe(false);
    const pinnedCap: Skin5View = {
      ...capped,
      caps: [{ ...(capped.caps?.[0] ?? { keys: [], outline: [] }), pinned: true }],
    };
    expect(partsOfView(pinnedCap).centres).toContainEqual({ cap: 0 });
  });
});

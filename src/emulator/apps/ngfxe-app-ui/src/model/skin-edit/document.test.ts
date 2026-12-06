// SPDX-License-Identifier: MPL-2.0
// The skin document (`./document.ts`): its shapes in the checklist's order and their fields, outlines written and
// refused, shapes deleted, placed and moved, and every change leaving what it did not touch shared.

import { describe, expect, it } from "vitest";

import type { Skin5Package, Skin5Point } from "@ngfxe/core";

import {
  capKeysOf,
  docOf,
  fieldAt,
  inHundredths,
  lookAt,
  movedShapes,
  nameOf,
  outlineOf,
  placedShape,
  sameShape,
  setField,
  shapePath,
  shapesOf,
  viewAt,
  withOutline,
  withoutShape,
  withoutShapes,
  type ShapeKind,
  type ShapeRef,
} from "./document";

/** A curve point with two handles, smooth. */
const SMOOTH: Skin5Point = { at: [130, 60], in: [-5, 0], out: [5, 0], smooth: true };

/** A package of two looks: a picture look of one front view holding one shape of each kind, and a generic look. */
function pkg(): Skin5Package {
  return {
    schema: "ngfxe.skin/5",
    id: "demo",
    title: "Demo",
    version: 1,
    author: "ngfxe",
    description: "A package for the tests.",
    fits: ["RH-20"],
    looks: [
      {
        kind: "picture",
        id: "grey",
        title: "Grey",
        views: [
          {
            side: "front",
            picture: {
              file: "front.webp",
              credit: "A. Person, 2026",
              licence: "CC-BY-4.0",
              cutout: {
                holes: [
                  [
                    [1, 1],
                    [9, 1],
                    [9, 9],
                  ],
                ],
              },
            },
            frame: [10, 20, 400, 800],
            screens: [{ display: "main", rect: [100, 100, 200, 160] }],
            keys: [
              {
                key: "lsk",
                outline: [
                  [100, 400, 4],
                  [160, 400, 4],
                  [160, 440, 4],
                  [100, 440, 4],
                ],
              },
              { key: "1", outline: [[120, 500], SMOOTH, [140, 540]], pinned: true },
            ],
            caps: [
              {
                keys: ["up", "down"],
                outline: [
                  [200, 400],
                  [260, 400],
                  [260, 460],
                  [200, 460],
                ],
                hole: [
                  [220, 420],
                  [240, 420],
                  [240, 440],
                ],
              },
            ],
            lights: [
              {
                light: "keypad",
                glow: 12,
                outline: [
                  [10, 10],
                  [20, 10],
                  [20, 20],
                ],
              },
            ],
            moves: [
              {
                to: "open",
                outline: [
                  [300, 30],
                  [340, 30],
                  [340, 50],
                ],
              },
            ],
          },
        ],
      },
      { kind: "generic", id: "plain", title: "Plain", colours: {} },
    ],
  };
}

const VIEW = { look: 0, view: 0 };
const ref = (kind: ShapeKind, index = 0): ShapeRef => ({ ...VIEW, kind, index });

describe("the /5 document", () => {
  it("lists a view's shapes in the checklist's order, and a look with no views none", () => {
    const doc = docOf(pkg());
    expect(shapesOf(doc, VIEW).map((r) => `${r.kind}${String(r.index)}`)).toEqual([
      "frame0",
      "screen0",
      "key0",
      "key1",
      "cap0",
      "light0",
      "move0",
      "hole0",
    ]);
    expect(shapesOf(doc, { look: 1, view: 0 })).toEqual([]);
    expect(viewAt(doc, { look: 1, view: 0 })).toBeUndefined();
    expect(lookAt(doc, 1)?.kind).toBe("generic");
  });

  it("gives each shape's outline: a box for the frame and a screen, a ring as the file spells it for the rest", () => {
    const doc = docOf(pkg());
    expect(outlineOf(doc, ref("frame"))).toEqual({ kind: "box", box: [10, 20, 400, 800] });
    expect(outlineOf(doc, ref("screen"))).toEqual({ kind: "box", box: [100, 100, 200, 160] });
    expect(outlineOf(doc, ref("key", 1))).toEqual({ kind: "ring", ring: [[120, 500], SMOOTH, [140, 540]] });
    expect(outlineOf(doc, ref("cap"))?.kind).toBe("ring");
    expect(outlineOf(doc, ref("cap"), true)).toEqual({
      kind: "ring",
      ring: [
        [220, 420],
        [240, 420],
        [240, 440],
      ],
    });
    expect(outlineOf(doc, ref("key"), true)).toBeUndefined();
    expect(outlineOf(doc, ref("hole"))).toEqual({
      kind: "ring",
      ring: [
        [1, 1],
        [9, 1],
        [9, 9],
      ],
    });
    expect(outlineOf(doc, ref("key", 5))).toBeUndefined();
  });

  it("names each shape by the face's names, and a cap by its keys", () => {
    const doc = docOf(pkg());
    expect(
      ["key", "cap", "light", "move", "screen", "frame", "hole"].map((k) => nameOf(doc, ref(k as ShapeKind))),
    ).toEqual(["lsk", "up_down", "keypad", "open", "main", undefined, undefined]);
    expect(capKeysOf(doc, ref("cap"))).toEqual(["up", "down"]);
    expect(capKeysOf(doc, ref("key"))).toEqual([]);
  });

  it("writes an outline as given, touching nothing else, and refuses one its kind does not take", () => {
    const doc = docOf(pkg());
    const ring: Skin5Point[] = [[0, 0], { at: [10, 0], out: [1, 2] }, [10, 10, 2]];
    const next = withOutline(doc, ref("key", 1), { kind: "ring", ring });
    expect(outlineOf(next, ref("key", 1))).toEqual({ kind: "ring", ring });
    // the rest of the key kept, and every other shape shared
    expect(viewAt(next, VIEW)?.keys?.[1]).toEqual({ key: "1", outline: ring, pinned: true });
    expect(viewAt(next, VIEW)?.keys?.[0]).toBe(viewAt(doc, VIEW)?.keys?.[0]);
    expect(viewAt(next, VIEW)?.caps).toBe(viewAt(doc, VIEW)?.caps);
    // the same outline: the same document
    expect(withOutline(doc, ref("key", 1), { kind: "ring", ring: [[120, 500], SMOOTH, [140, 540]] })).toBe(doc);
    // a cap's hole, a hole, a screen's box and the frame's
    const hole: Skin5Point[] = [
      [221, 421],
      [239, 421],
      [239, 439],
    ];
    expect(outlineOf(withOutline(doc, ref("cap"), { kind: "ring", ring: hole }, true), ref("cap"), true)?.kind).toBe(
      "ring",
    );
    expect(fieldAt(withOutline(doc, ref("hole"), { kind: "ring", ring: hole }), shapePath(ref("hole")))).toEqual(hole);
    expect(viewAt(withOutline(doc, ref("screen"), { kind: "box", box: [1, 2, 3, 4] }), VIEW)?.screens?.[0]).toEqual({
      display: "main",
      rect: [1, 2, 3, 4],
    });
    expect(viewAt(withOutline(doc, ref("frame"), { kind: "box", box: [0, 0, 9, 9] }), VIEW)?.frame).toEqual([
      0, 0, 9, 9,
    ]);
    // refused, in words
    expect(() => withOutline(doc, ref("screen"), { kind: "ring", ring })).toThrow("a screen is a box");
    expect(() => withOutline(doc, ref("key"), { kind: "box", box: [0, 0, 1, 1] })).toThrow("ring of points");
    expect(() => withOutline(doc, ref("key"), { kind: "ring", ring }, true)).toThrow("only a cap has a hole");
    expect(() => withOutline(doc, ref("key", 9), { kind: "ring", ring })).toThrow("the view has no key 9");
    const many: Skin5Point[] = Array.from({ length: 257 }, (_, i) => [i, i % 2]);
    expect(() => withOutline(doc, ref("key"), { kind: "ring", ring: many })).toThrow("256 points at most");
  });

  it("takes several shapes out at once, each once, and a list left empty with them; never the frame", () => {
    const doc = docOf(pkg());
    const both = withoutShapes(doc, [ref("key", 0), ref("key", 1), ref("key", 0)]);
    expect(viewAt(both, VIEW)?.keys).toBeUndefined();
    const one = withoutShape(doc, ref("key", 0));
    expect(viewAt(one, VIEW)?.keys?.map((k) => k.key)).toEqual(["1"]);
    const holes = withoutShape(doc, ref("hole"));
    expect(viewAt(holes, VIEW)?.picture.cutout).toEqual({});
    expect(() => withoutShapes(doc, [ref("frame")])).toThrow("a view keeps its frame");
    expect(() => withoutShape(doc, ref("move", 3))).toThrow("the view has no move 3");
  });

  it("places a shape at the end of its kind's list, a light's glow and a screen's turn written only off their defaults", () => {
    const doc = docOf(pkg());
    const ring: Skin5Point[] = [
      [0, 0],
      [5, 0],
      [5, 5],
    ];
    const key = placedShape(doc, VIEW, { kind: "key", key: "2" }, { kind: "ring", ring });
    expect(sameShape(key.ref, ref("key", 2))).toBe(true);
    expect(viewAt(key.doc, VIEW)?.keys?.[2]).toEqual({ key: "2", outline: ring });
    const light = placedShape(doc, VIEW, { kind: "light", light: "lcd", glow: 8 }, { kind: "ring", ring });
    expect(viewAt(light.doc, VIEW)?.lights?.[1]).toEqual({ light: "lcd", outline: ring });
    const screen = placedShape(
      doc,
      VIEW,
      { kind: "screen", display: "sub", rotate: 90 },
      { kind: "box", box: [1, 1, 8, 6] },
    );
    expect(viewAt(screen.doc, VIEW)?.screens?.[1]).toEqual({ display: "sub", rect: [1, 1, 8, 6], rotate: 90 });
    const cap = placedShape(doc, VIEW, { kind: "cap", keys: ["4", "6"] }, { kind: "ring", ring });
    expect(viewAt(cap.doc, VIEW)?.caps?.[1]).toEqual({ keys: ["4", "6"], outline: ring });
    const hole = placedShape(doc, VIEW, { kind: "hole" }, { kind: "ring", ring });
    expect(viewAt(hole.doc, VIEW)?.picture.cutout?.holes?.[1]).toEqual(ring);
    // a move on a view with none yet starts the list
    const bare = withoutShape(doc, ref("move"));
    expect(placedShape(bare, VIEW, { kind: "move", to: "closed" }, { kind: "ring", ring }).ref.index).toBe(0);
    expect(() => placedShape(doc, VIEW, { kind: "screen", display: "x" }, { kind: "ring", ring })).toThrow(
      "a screen is a box",
    );
    expect(() => placedShape(doc, { look: 1, view: 0 }, { kind: "key", key: "2" }, { kind: "ring", ring })).toThrow(
      "the look 1 has no view 0",
    );
  });

  it("moves shapes by their points, handles and radii coming with them, a cap with its hole, a box kept in range", () => {
    const doc = docOf(pkg());
    const moved = movedShapes(doc, [ref("key", 1), ref("cap"), ref("key", 1)], [0.125, -2.004]);
    expect(outlineOf(moved, ref("key", 1))).toEqual({
      kind: "ring",
      ring: [[120.13, 498], { at: [130.13, 58], in: [-5, 0], out: [5, 0], smooth: true }, [140.13, 538]],
    });
    expect(outlineOf(moved, ref("cap"), true)).toEqual({
      kind: "ring",
      ring: [
        [220.13, 418],
        [240.13, 418],
        [240.13, 438],
      ],
    });
    expect(outlineOf(movedShapes(doc, [ref("key", 0)], [1, 1]), ref("key", 0))).toEqual({
      kind: "ring",
      ring: [
        [101, 401, 4],
        [161, 401, 4],
        [161, 441, 4],
        [101, 441, 4],
      ],
    });
    // a box by whole pixels, cut short at 0
    expect(outlineOf(movedShapes(doc, [ref("screen")], [-150.4, 2.6]), ref("screen"))).toEqual({
      kind: "box",
      box: [0, 103, 200, 160],
    });
    expect(movedShapes(doc, [ref("key", 0)], [0, 0])).toBe(doc);
  });

  it("sets and reads a field by its path, the same document where nothing changes", () => {
    const doc = docOf(pkg());
    const next = setField(doc, ["description"], "Another note.");
    expect(fieldAt(next, ["description"])).toBe("Another note.");
    expect(next.manifest.looks).toBe(doc.manifest.looks);
    expect(setField(doc, ["fits"], doc.manifest.fits)).toBe(doc);
    expect(fieldAt(setField(doc, ["description"], undefined), ["description"])).toBeUndefined();
    expect(fieldAt(doc, ["looks", 0, "views", 0, "frame", 2])).toBe(400);
    expect(() => setField(doc, ["looks", "x"], 1)).toThrow('its items go by their index, not "x"');
  });

  it("writes numbers in whole hundredths, halves away from zero, never -0", () => {
    expect([0.125, -0.125, 2.344, -0.004, 0.375].map(inHundredths)).toEqual([0.13, -0.13, 2.34, 0, 0.38]);
    expect(Object.is(inHundredths(-0.001), 0)).toBe(true);
  });
});

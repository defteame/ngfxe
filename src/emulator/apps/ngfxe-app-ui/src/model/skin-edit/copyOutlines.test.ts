// SPDX-License-Identifier: MPL-2.0
// Outlines copied from one view to another, fitted from one frame to the other (`./copyOutlines.ts`): one frame (a
// colour of the same body) or two (a second photo of the phone: points and handles mapped, a radius scaled where the
// map keeps shapes, else its corner written as its tangent points); as one step, written back by the canonical writer.

import { describe, expect, it } from "vitest";

import type { Skin5Package, Skin5PictureLook } from "@ngfxe/core";

import { canonicalText } from "./canonical";
import { frameMap } from "./copyOutlines";
import { docOf, viewAt, type SkinDoc } from "./document";
import { copyOutlines as copy, isRefused, type OpResult } from "./structureOps";

/** Blue and Red, one body in two colours, and a second photo of it (Blue's front again, larger, its frame elsewhere). */
function pkg(): Skin5Package {
  const front = {
    side: "front" as const,
    frame: [10, 20, 400, 800] as [number, number, number, number],
  };
  return {
    schema: "ngfxe.skin/5",
    id: "nokia-5140",
    title: "Nokia 5140",
    version: 1,
    author: "the tests",
    fits: ["NPL-5"],
    looks: [
      {
        kind: "picture",
        id: "blue",
        title: "Blue",
        views: [
          {
            ...front,
            picture: { file: "blue-front.webp", credit: "the tests" },
            screens: [{ display: "main", rect: [110, 120, 200, 160] }],
            keys: [
              {
                key: "lsk",
                outline: [
                  [110, 420, 8],
                  [190, 420, 8],
                  [190, 460, 8],
                  [110, 460, 8],
                ],
              },
              {
                key: "5",
                outline: [
                  { at: [210, 500], in: [0, 10], out: [0, -10], smooth: true },
                  { at: [230, 480], in: [-10, 0], out: [10, 0], smooth: true },
                  { at: [250, 500], in: [0, -10], out: [0, 10], smooth: true },
                  { at: [230, 520], in: [10, 0], out: [-10, 0], smooth: true },
                ],
              },
            ],
            caps: [
              {
                keys: ["lsk", "5"],
                outline: [
                  [100, 410],
                  [260, 410],
                  [260, 530],
                  [100, 530],
                ],
              },
            ],
            lights: [
              {
                light: "keypad",
                outline: [
                  [100, 400],
                  [300, 400],
                  [300, 410],
                  [100, 410],
                ],
              },
            ],
          },
        ],
      },
      {
        kind: "picture",
        id: "red",
        title: "Red",
        views: [
          {
            ...front,
            picture: { file: "red-front.webp", credit: "the tests" },
            keys: [
              {
                key: "lsk",
                outline: [
                  [111, 421],
                  [191, 421],
                  [191, 461],
                  [111, 461],
                ],
              },
            ],
          },
        ],
      },
      {
        kind: "picture",
        id: "photo",
        title: "Second photo",
        views: [
          {
            side: "front",
            picture: { file: "photo-front.webp", credit: "the tests" },
            frame: [0, 0, 800, 1600],
          },
        ],
      },
      {
        kind: "picture",
        id: "wide",
        title: "Wide",
        views: [
          {
            side: "front",
            picture: { file: "wide-front.webp", credit: "the tests" },
            frame: [50, 60, 600, 1600],
          },
        ],
      },
    ],
  };
}

const BLUE = { look: 0, view: 0 } as const;
const RED = { look: 1, view: 0 } as const;
const PHOTO = { look: 2, view: 0 } as const;
const WIDE = { look: 3, view: 0 } as const;
const ALL = ["screen", "key", "cap", "light", "move"] as const;

type Done = Exclude<OpResult, { readonly refused: string }>;

function done(o: OpResult): Done {
  if (isRefused(o)) throw new Error(`refused: ${o.refused}`);
  return o;
}

/** The view `from`'s lists `lists` copied onto the view `to` (`./structureOps.ts`'s `copyOutlines`). */
const copyOutlines = (
  doc: SkinDoc,
  from: { look: number; view: number },
  to: { look: number; view: number },
  a: { lists: readonly ("screen" | "key" | "cap" | "light" | "move")[]; mode: "missing" | "replace" },
): OpResult => copy(doc, to, { from, ...a });

/** The view's lists written back byte for byte by the canonical writer. */
function writesBack(doc: SkinDoc): void {
  const text = canonicalText(doc.manifest);
  expect(canonicalText(JSON.parse(text))).toBe(text);
}

describe("the map from one frame to another", () => {
  it("moves and scales each way; a map that keeps shapes is a similarity", () => {
    const same = frameMap([10, 20, 400, 800], [10, 20, 400, 800]);
    expect(same.at([110, 420])).toEqual([110, 420]);
    expect(same.similar).toBe(true);
    const twice = frameMap([10, 20, 400, 800], [0, 0, 800, 1600]);
    expect(twice.at([110, 420])).toEqual([200, 800]);
    expect([twice.sx, twice.sy, twice.similar]).toEqual([2, 2, true]);
    const wide = frameMap([10, 20, 400, 800], [50, 60, 600, 1600]);
    expect([wide.sx, wide.sy, wide.similar]).toEqual([1.5, 2, false]);
  });
});

describe("outlines copied from another look's view", () => {
  it("of the same body in another colour: the missing ones as they are, said with what was copied", () => {
    const r = done(copyOutlines(docOf(pkg()), BLUE, RED, { lists: ALL, mode: "missing" }));
    const red = viewAt(r.doc, RED);
    // Red's own lsk kept; Blue's 5, its screen, cap and light copied as they are
    expect(red?.keys?.map((k) => k.key)).toEqual(["lsk", "5"]);
    expect(red?.keys?.[0]?.outline[0]).toEqual([111, 421]);
    expect(red?.keys?.[1]).toEqual(viewAt(docOf(pkg()), BLUE)?.keys?.[1]);
    expect(red?.screens).toEqual([{ display: "main", rect: [110, 120, 200, 160] }]);
    expect(red?.caps?.[0]?.keys).toEqual(["lsk", "5"]);
    expect(r.step).toBe("copy outlines from Blue's front to Red's front");
    expect(r.said).toBe("1 key, 1 cap, 1 screen and 1 light copied from Blue's front: check them on this picture.");
    writesBack(r.doc);
  });

  it("keeps each outline's mark: one set by hand stays so, the others not", () => {
    const m = pkg();
    const blueKeys = (m.looks[0] as Skin5PictureLook).views[0]?.keys;
    if (blueKeys?.[1] !== undefined) blueKeys[1].pinned = true;
    const r = done(copyOutlines(docOf(m), BLUE, PHOTO, { lists: ["key"], mode: "missing" }));
    expect(viewAt(r.doc, PHOTO)?.keys?.map((k) => k.pinned)).toEqual([undefined, true]);
  });

  it("leaves a light's own picture with the picture it was made for", () => {
    const m = pkg();
    const light = (m.looks[0] as Skin5PictureLook).views[0]?.lights?.[0];
    if (light === undefined) throw new Error("no light");
    light.lit = { file: "lit.webp", credit: "A. Person, 2026" };
    const r = done(copyOutlines(docOf(m), BLUE, RED, { lists: ["light"], mode: "replace" }));
    const { lit: _lit, ...rest } = light;
    expect(viewAt(r.doc, RED)?.lights).toEqual([rest]);
  });

  it("replacing all of a list chosen alone", () => {
    const r = done(copyOutlines(docOf(pkg()), BLUE, RED, { lists: ["key"], mode: "replace" }));
    const red = viewAt(r.doc, RED);
    expect(red?.keys).toEqual(viewAt(docOf(pkg()), BLUE)?.keys);
    expect(red).not.toHaveProperty("screens");
    expect(r.said).toBe("2 keys copied from Blue's front: check them on this picture.");
  });

  it("onto a second photo twice as large: every point and handle mapped, each radius scaled, said fitted", () => {
    const r = done(copyOutlines(docOf(pkg()), BLUE, PHOTO, { lists: ALL, mode: "missing" }));
    const photo = viewAt(r.doc, PHOTO);
    expect(photo?.keys?.[0]?.outline).toEqual([
      [200, 800, 16],
      [360, 800, 16],
      [360, 880, 16],
      [200, 880, 16],
    ]);
    expect(photo?.keys?.[1]?.outline[0]).toEqual({ at: [400, 960], in: [0, 20], out: [0, -20], smooth: true });
    expect(photo?.screens?.[0]?.rect).toEqual([200, 200, 400, 320]);
    expect(r.said).toBe(
      "2 keys, 1 cap, 1 screen and 1 light copied from Blue's front, fitted from its frame to this one's: check them on this picture.",
    );
    writesBack(r.doc);
  });

  it("onto a frame of other proportions: a rounded corner written as its tangent points, a screen in proportion", () => {
    const r = done(copyOutlines(docOf(pkg()), BLUE, WIDE, { lists: ["key", "screen"], mode: "missing" }));
    // the screen keeps its display's proportions, its middle mapped: 200 × 160 scaled alike both ways
    const [, , w, h] = viewAt(r.doc, WIDE)?.screens?.[0]?.rect ?? [0, 0, 0, 0];
    expect(Math.abs(w / h - 200 / 160)).toBeLessThan(0.01);
    const lsk = viewAt(r.doc, WIDE)?.keys?.[0]?.outline ?? [];
    // four corners, each now two tangent points: no radius left
    expect(lsk).toHaveLength(8);
    expect(lsk.some((p) => Array.isArray(p) && p.length === 3)).toBe(false);
    // the box's extent mapped: x from 110 to 190 → 200 to 320, y from 420 to 460 → 860 to 940
    const xs = lsk.map((p) => (Array.isArray(p) ? p[0] : p.at[0]));
    const ys = lsk.map((p) => (Array.isArray(p) ? p[1] : p.at[1]));
    expect([Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]).toEqual([200, 320, 860, 940]);
    writesBack(r.doc);
  });

  it("refused onto itself, and where there is nothing to copy", () => {
    const self = copyOutlines(docOf(pkg()), BLUE, BLUE, { lists: ALL, mode: "missing" });
    expect(isRefused(self) && self.refused).toBe("A view's outlines are copied from another view.");
    const none = copyOutlines(docOf(pkg()), PHOTO, RED, { lists: ALL, mode: "missing" });
    expect(isRefused(none) && none.refused).toBe("Second photo's front places nothing Red's front lacks.");
  });

  it("leaves out a move to a pose the view shows, and says so", () => {
    const m = pkg();
    const looks = m.looks as Skin5PictureLook[];
    const blue = looks[0]?.views[0];
    const red = looks[1]?.views[0];
    if (blue === undefined || red === undefined) throw new Error("no views");
    Object.assign(blue, {
      pose: "closed",
      scale: 10,
      moves: [
        {
          to: "open",
          outline: [
            [10, 20],
            [410, 20],
            [410, 60],
          ],
        },
      ],
    });
    Object.assign(red, { pose: "open", scale: 10 });
    for (const l of looks.slice(2)) Object.assign(l.views[0] ?? {}, { pose: "closed", scale: 10 });
    const only = copyOutlines(docOf(m), BLUE, RED, { lists: ["move"], mode: "missing" });
    expect(isRefused(only) && only.refused).toBe(
      "Nothing to copy: Blue's closed front's move to open leads to a pose Red's open front shows.",
    );
    const r = done(copyOutlines(docOf(m), BLUE, RED, { lists: ["key", "move"], mode: "missing" }));
    expect(viewAt(r.doc, RED)).not.toHaveProperty("moves");
    expect(r.said).toBe(
      "1 key copied from Blue's closed front: check them on this picture. Its move to open stays out: it leads to a pose this view shows.",
    );
  });
});

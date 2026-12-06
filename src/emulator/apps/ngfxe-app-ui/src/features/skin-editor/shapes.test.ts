// SPDX-License-Identifier: MPL-2.0
// What the editor shows of a view: every shape the document places on its layer, bottom first (a cap under its keys),
// with its words and path data; the checklist's rows and states; a view's words and its picture's size.

import { describe, expect, it, vi } from "vitest";

import type { Skin5Package, Skin5View, SkinFaceRow } from "@ngfxe/core";

import { docOf, type NewPicture } from "../../model/skin-edit/document";
import { checklistOf, faceChecklistOf, faceRowWords, placedCount, rowWords } from "./rows";
import { drawnShapes, pathData, pictureSize, pictureUrl, refId, viewWords } from "./shapes";

const SQUARE = (x: number, y: number, w: number): [number, number][] => [
  [x, y],
  [x + w, y],
  [x + w, y + w],
  [x, y + w],
];

const VIEW: Skin5View = {
  side: "front",
  picture: { file: "front.webp", credit: "A. Person, 2026" },
  frame: [40, 60, 520, 1280],
  screens: [
    { display: "main", rect: [172, 300, 256, 256] },
    { display: "sub", rect: [10, 10, 20, 20] },
  ],
  caps: [{ keys: ["1", "2"], outline: SQUARE(0, 0, 10), hole: SQUARE(4, 4, 2) }],
  keys: [
    { key: "lsk", outline: SQUARE(120, 640, 50) },
    {
      key: "send",
      outline: [
        [120, 720, 10],
        [230, 720, 10],
        [230, 776, 10],
        [120, 776, 10],
      ],
    },
    {
      key: "end",
      outline: [
        [0, 0],
        [5, 0],
        [0, 5],
      ],
    },
    { key: "5", outline: SQUARE(1, 1, 8) },
    { key: "lsk", outline: SQUARE(1, 1, 2) },
  ],
  lights: [
    { light: "keypad", outline: SQUARE(0, 0, 5) },
    { light: "display", outline: SQUARE(3, 4, 7) },
  ],
  moves: [{ to: "open", outline: SQUARE(1, 2, 3) }],
};

const DOC = docOf({
  schema: "ngfxe.skin/5",
  id: "p",
  version: 1,
  title: "P",
  author: "a",
  fits: ["AB-12"],
  looks: [{ id: "grey", kind: "picture", title: "Grey", views: [VIEW] }],
} satisfies Skin5Package);

const AT = { look: 0, view: 0 };

describe("a view's shapes", () => {
  it("are drawn bottom first, each on its layer with its words: the frame, the screens, a cap (its own layer) under its keys", () => {
    const shapes = drawnShapes(DOC, AT);
    expect(shapes.map((s) => [refId(s.ref), s.layer, s.words])).toEqual([
      ["frame:0", "frame", "the frame"],
      ["screen:0", "screens", "screen main"],
      ["screen:1", "screens", "screen sub"],
      ["cap:0", "caps", "the cap of 1, 2"],
      ["key:0", "keys", "key lsk"],
      ["key:1", "keys", "key send"],
      ["key:2", "keys", "key end"],
      ["key:3", "keys", "key 5"],
      ["key:4", "keys", "key lsk"],
      ["light:0", "lights", "light keypad"],
      ["light:1", "lights", "light display"],
      ["move:0", "moves", "move to open"],
    ]);
    // a cap with its hole, each with its path data
    expect(shapes[3]?.hole).toEqual({ kind: "ring", ring: SQUARE(4, 4, 2) });
    expect(shapes[3]?.holeD).toBe("M 4 4 L 6 4 L 6 6 L 4 6 Z");
    // a ring's path data is the drawing's, the same list kept by the ring
    expect(drawnShapes(DOC, AT)[4]?.d).toBe(shapes[4]?.d);
  });

  it("are drawn as SVG's path data: a box's four sides, a ring's drawing", () => {
    expect(pathData({ kind: "box", box: [1, 2, 3, 4] })).toBe("M 1 2 H 4 V 6 H 1 Z");
    expect(
      pathData({
        kind: "ring",
        ring: [
          [0, 0],
          [5, 0],
          [0, 5],
        ],
      }),
    ).toBe("M 0 0 L 5 0 L 0 5 Z");
    expect(
      pathData({
        kind: "ring",
        ring: [
          [0, 0, 2],
          [10, 0, 2],
          [10, 10],
          [0, 10],
        ],
      }),
    ).toMatch(/^M 0 2 C [^L]* L 8 0 C /);
  });

  it("are listed by the package's names, a name placed twice said so", () => {
    const groups = checklistOf(DOC, AT);
    expect(groups.map((g) => [g.kind, g.rows.length])).toEqual([
      ["screen", 2],
      ["key", 5],
      ["cap", 1],
      ["light", 2],
      ["move", 1],
    ]);
    const keys = groups[1]?.rows ?? [];
    expect(keys.map(rowWords)).toEqual([
      "lsk, placed twice",
      "send, placed",
      "end, placed",
      "5, placed",
      "lsk, placed twice",
    ]);
    expect(groups[2]?.rows.map(rowWords)).toEqual(["1, 2, a cap, placed"]);
  });

  it("are listed against the phone's face once checked: what the view leaves out, a name the phone lacks", () => {
    const face = (rows: SkinFaceRow[]) => ({ findings: [], board: "ab12-0100", views: [{ skin: 0, view: 0, rows }] });
    expect(faceChecklistOf(null, AT)).toBeNull();
    expect(faceChecklistOf(face([]), { look: 0, view: 1 })).toBeNull();
    const groups = faceChecklistOf(
      face([
        { kind: "display", name: "main", function: null, state: "placed", shapes: [0] },
        { kind: "key", name: "5", function: null, state: "placed", shapes: [3] },
        { kind: "key", name: "end", function: "power", state: "twice", shapes: [1, 2] },
        { kind: "key", name: "volup", function: null, state: "unplaced", shapes: [] },
        { kind: "key", name: "x", function: null, state: "not_on_phone", shapes: [4] },
        { kind: "light", name: "keypad", function: null, state: "unplaced", shapes: [] },
      ]),
      AT,
    );
    expect(groups?.map((g) => g.kind)).toEqual(["display", "key", "light"]);
    expect(placedCount(groups?.[1]?.rows ?? [])).toBe("2 of 3");
    expect(groups?.[1]?.rows.map(faceRowWords)).toEqual([
      "5, placed",
      "end, power, placed twice",
      "volup, not placed",
      "x, not on this phone",
    ]);
    // a row selects the shapes that place it, of its kind: a display's screens, a key's outlines; a name left out none
    expect(groups?.[0]?.rows[0]?.refs).toEqual([{ ...AT, kind: "screen", index: 0 }]);
    expect(groups?.[1]?.rows[1]?.refs).toEqual([
      { ...AT, kind: "key", index: 1 },
      { ...AT, kind: "key", index: 2 },
    ]);
    expect(groups?.[1]?.rows[2]?.refs).toEqual([]);
  });

  it("select the shapes the view places now and say their state so, the check a moment behind", () => {
    const face = (rows: SkinFaceRow[]) => ({ findings: [], board: "ab12-0100", views: [{ skin: 0, view: 0, rows }] });
    // the check, before key 1 was taken out: 1 at 0, 5 at 3
    const checked = face([
      { kind: "key", name: "1", function: null, state: "placed", shapes: [0] },
      { kind: "key", name: "5", function: null, state: "placed", shapes: [3] },
      { kind: "key", name: "x", function: null, state: "not_on_phone", shapes: [4] },
    ]);
    // the view now: 1 gone, 5 at 2
    const groups = faceChecklistOf(checked, AT, { screen: [], key: ["2", "3", "5", "x"], light: [], move: [] });
    const keys = groups?.find((g) => g.kind === "key")?.rows ?? [];
    expect(keys.map(faceRowWords)).toEqual(["1, not placed", "5, placed", "x, not on this phone"]);
    expect(keys.map((r) => r.refs.map((x) => x.index))).toEqual([[], [2], [3]]);
    expect(keys[0]?.place).toEqual({ kind: "key", key: "1" });
  });

  it("say what Place draws for a row the view leaves out, and list the moves by the pose they lead to", () => {
    const face = (rows: SkinFaceRow[]) => ({ findings: [], board: "ab12-0100", views: [{ skin: 0, view: 0, rows }] });
    const groups = faceChecklistOf(
      face([
        { kind: "display", name: "sub", function: null, state: "unplaced", shapes: [] },
        { kind: "key", name: "volup", function: null, state: "unplaced", shapes: [] },
        { kind: "light", name: "keypad", function: null, state: "unplaced", shapes: [] },
        // a clamshell's: the view shows it closed; open and flipped are a move away
        { kind: "pose", name: "closed", function: null, state: "placed", shapes: [] },
        { kind: "pose", name: "open", function: null, state: "unplaced", shapes: [] },
        { kind: "pose", name: "flipped", function: null, state: "unplaced", shapes: [] },
        { kind: "pose", name: "folded", function: null, state: "not_on_phone", shapes: [] },
      ]),
      AT,
      { screen: [], key: [], light: [], move: ["open", "closed", "spun"] },
    );
    expect(groups?.map((g) => g.kind)).toEqual(["display", "key", "light", "move", "pose"]);
    expect(placedCount(groups?.[1]?.rows ?? [])).toBe("0 of 1");
    expect(groups?.map((g) => g.rows.map((r) => r.place))).toEqual([
      [{ kind: "screen", display: "sub" }],
      [{ kind: "key", key: "volup" }],
      [{ kind: "light", light: "keypad" }],
      [undefined, { kind: "move", to: "flipped" }, undefined, undefined],
      [undefined],
    ]);
    // each pose the view does not show a row of the moves that lead there; a move to a pose the view shows, or to one
    // the phone lacks, a fault
    const moves = groups?.[3]?.rows ?? [];
    expect(moves.map(faceRowWords)).toEqual([
      "to open, placed",
      "to flipped, not placed",
      "to closed, a pose this view shows",
      "to spun, not on this phone",
    ]);
    expect(moves.map((r) => r.refs.map((x) => x.index))).toEqual([[0], [], [1], [2]]);
    expect(moves[0]?.refs[0]?.kind).toBe("move");
    // the poses: only one the view names that the phone lacks
    expect(groups?.[4]?.rows.map(faceRowWords)).toEqual(["folded, not on this phone"]);
  });

  it("are named on their tab by their side, their poses first on a phone of several", () => {
    expect(viewWords(VIEW)).toBe("Front");
    expect(viewWords({ ...VIEW, side: "back", pose: ["open", "closed"] })).toBe("Open, closed · Back");
  });

  it("are drawn over a picture of its own size: as it loaded, or as the editor read a new one; never the frame's", () => {
    // as it loaded (624 × 1020, the frame reaching 560 × 1340): its own size
    expect(pictureSize(DOC, VIEW, { "front.webp": [624, 1020] })).toEqual([624, 1020]);
    const added: NewPicture = { bytes: new Uint8Array(), format: "webp", size: [600, 1400] };
    expect(pictureSize(docOf(DOC.manifest, new Map([["front.webp", added]])), VIEW)).toEqual([600, 1400]);
    // a picture that never loaded, so is not drawn: as large as the frame reaches
    expect(pictureSize(DOC, VIEW)).toEqual([560, 1340]);
    // a copy of a package file: the size its file loaded at
    const copied = docOf(DOC.manifest, new Map(), new Set(), new Map([["front.webp", "other.webp"]]));
    expect(pictureSize(copied, VIEW, { "other.webp": [700, 1500] })).toEqual([700, 1500]);
  });

  it("load from the package, a new picture's bytes or the file a copy copies", () => {
    const made = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:new");
    const added: NewPicture = { bytes: new Uint8Array([1]), format: "png", size: [1, 1] };
    const doc = docOf(DOC.manifest, new Map([["new.png", added]]), new Set(), new Map([["copy.webp", "front.webp"]]));
    const urls = { "front.webp": "https://pictures/front.webp" };
    expect(pictureUrl(doc, urls, "front.webp")).toBe("https://pictures/front.webp");
    expect(pictureUrl(doc, urls, "copy.webp")).toBe("https://pictures/front.webp");
    expect(pictureUrl(doc, urls, "new.png")).toBe("blob:new");
    // made once a picture
    expect(pictureUrl(doc, urls, "new.png")).toBe("blob:new");
    expect(made).toHaveBeenCalledTimes(1);
    made.mockRestore();
  });
});

// SPDX-License-Identifier: MPL-2.0
// The Structure panel's channels (`./structureState.ts`): selecting nodes and shapes from the tree and the canvas, rows
// brought into sight, hidden lists shown again, and an operation done as one undo step, said, or refused in words.

import { describe, expect, it } from "vitest";

import type { Skin5Package, Skin5View, SkinPackage } from "@ngfxe/core";

import { setField } from "../../model/skin-edit/document";
import { docNow, createSession } from "./session";
import {
  applyOp,
  askStructure,
  chooseShapes,
  followSelection,
  lossWords,
  requestDelete,
  requestKind,
  revealRows,
  selectedPartners,
  selectNode,
  showNode,
  structureOf,
} from "./structureState";
import { rowAsksOf } from "./rowAsks";
import { voiceOf } from "./voice";

const RING: [number, number][] = [
  [1, 1],
  [3, 1],
  [3, 3],
];

const view = (side: Skin5View["side"]): Skin5View => ({
  side,
  picture: { file: `${side}.webp`, credit: "A. Person, 2026" },
  frame: [0, 0, 10, 10],
  keys: [
    { key: "4", outline: RING },
    { key: "6", outline: RING },
  ],
});

const DOC: Skin5Package = {
  schema: "ngfxe.skin/5",
  id: "p",
  version: 1,
  title: "P",
  author: "a",
  fits: ["AB-12"],
  looks: [
    { id: "grey", kind: "picture", title: "Grey", views: [view("front"), view("back")] },
    { id: "blue", kind: "picture", title: "Blue", views: [view("front")] },
  ],
};

const PKG: SkinPackage = {
  id: "p",
  title: "P",
  built_in: false,
  skins: [],
  fits: ["AB-12"],
  findings: [],
  files: [],
  front: null,
};

const key = (index: number) => ({ look: 0, view: 0, kind: "key", index }) as const;

describe("the Structure panel's channels", () => {
  it("selects a node apart from the shapes, and shows a look's or a view's on the canvas", () => {
    const s = createSession(PKG, DOC, {});
    s.getState().select({ shapes: [key(0)], nodes: [] });
    selectNode(s, { kind: "package" });
    expect(structureOf(s).getState().node).toEqual({ kind: "package" });
    expect(s.getState().selection.shapes).toEqual([]);
    showNode(s, { kind: "view", look: 0, view: 1 });
    expect(s.getState().view).toEqual({ look: 0, view: 1 });
    showNode(s, { kind: "look", look: 1 });
    expect(s.getState().view).toEqual({ look: 1, view: 0 });
    expect(structureOf(s).getState().node).toEqual({ kind: "look", look: 1 });
  });

  it("chooses shapes from their rows, a modifier adding or taking one, and brings a canvas's selection's row into sight", () => {
    const s = createSession(PKG, DOC, {});
    selectNode(s, { kind: "package" });
    chooseShapes(s, [key(0)]);
    expect(structureOf(s).getState().node).toBeNull();
    expect(s.getState().selection.shapes).toEqual([key(0)]);
    chooseShapes(s, [key(1)], true);
    expect(s.getState().selection.shapes).toEqual([key(0), key(1)]);
    chooseShapes(s, [key(0)], true);
    expect(s.getState().selection.shapes).toEqual([key(1)]);
    revealRows(s, [key(1)]);
    const st = structureOf(s).getState();
    expect(st.reveal?.id).toBe("shape:key:1");
    expect(st.open["list:0/0/key"]).toBe(true);
    askStructure(s, { kind: "view", look: 0 });
    expect(structureOf(s).getState().ask).toEqual({ kind: "view", look: 0 });
  });

  it("follows the canvas's selection into the tree, never its own: the shape newly added brought into sight", () => {
    const s = createSession(PKG, DOC, {});
    const off = followSelection(s);
    // a click on the canvas (any selection the tree did not make): its row asked into sight, its list opened
    s.getState().select({ shapes: [key(0)], nodes: [] });
    expect(structureOf(s).getState().reveal?.id).toBe("shape:key:0");
    // a second shape added (Shift+click, a marquee): the one added
    s.getState().select({ shapes: [key(0), key(1)], nodes: [] });
    expect(structureOf(s).getState().reveal?.id).toBe("shape:key:1");
    // chosen from its row: the tree has it in sight already, nothing asked
    const n = structureOf(s).getState().reveal?.n;
    chooseShapes(s, [key(0)]);
    expect(structureOf(s).getState().reveal?.n).toBe(n);
    // stopped: no more
    off();
    s.getState().select({ shapes: [key(1)], nodes: [] });
    expect(structureOf(s).getState().reveal?.id).toBe("shape:key:1");
    expect(structureOf(s).getState().reveal?.n).toBe(n);
  });

  it("shows another view's shape's view first, a hidden list again (said), and asks the row's shapes into sight", () => {
    const s = createSession(PKG, DOC, {});
    // the keys hidden; Grey's back's key 1 chosen from the front
    s.getState().showLayer("keys", false);
    const back = { look: 0, view: 1, kind: "key", index: 1 } as const;
    chooseShapes(s, [back]);
    expect(s.getState().view).toEqual({ look: 0, view: 1 });
    expect(s.getState().layers.keys).toBe(true);
    expect(s.getState().selection.shapes).toEqual([back]);
    expect(voiceOf(s).getState().said.words).toBe("Keys shown again");
    expect(rowAsksOf(s).getState().ask).toMatchObject({ kind: "show", refs: [back] });
    // a modifier taking the last one out: nothing to bring into sight
    const n = rowAsksOf(s).getState().ask?.n;
    chooseShapes(s, [back], true);
    expect(s.getState().selection.shapes).toEqual([]);
    expect(rowAsksOf(s).getState().ask?.n).toBe(n);
  });

  it("names the selected shapes' mirror partners for their rows, none with mirror mode off", () => {
    const s = createSession(PKG, DOC, {});
    s.getState().setMirror(true);
    s.getState().select({ shapes: [key(0)], nodes: [] });
    expect(selectedPartners(s.getState())).toEqual([key(1)]);
    // both selected: neither is the other's partner to mark
    s.getState().select({ shapes: [key(0), key(1)], nodes: [] });
    expect(selectedPartners(s.getState())).toEqual([]);
    s.getState().select({ shapes: [key(0)], nodes: [] });
    s.getState().setMirror(false);
    expect(selectedPartners(s.getState())).toEqual([]);
  });

  it("asks first before a deletion or a kind change takes placed work out, and says what goes", () => {
    const s = createSession(PKG, DOC, {});
    requestDelete(s, { kind: "view", look: 0, view: 1 });
    expect(structureOf(s).getState().ask).toEqual({ kind: "delete", node: { kind: "view", look: 0, view: 1 } });
    requestKind(s, 1, "generic");
    expect(structureOf(s).getState().ask).toEqual({ kind: "kind", look: 1, to: "generic" });
    requestKind(s, 1, "picture");
    expect(structureOf(s).getState().ask).toEqual({ kind: "kind", look: 1, to: "picture" });
    expect(lossWords({ views: 1, outlines: 29, pictures: 1 })).toBe("its view, its 29 outlines and its picture");
    expect(lossWords({ views: 3, outlines: 0, pictures: 2 })).toBe("its 3 views and its 2 pictures");
    expect(lossWords({ views: 0, outlines: 1, pictures: 0 })).toBe("its 1 outline");
  });

  it("does an operation as one step under its words, says it, and says a refusal without a change", () => {
    const s = createSession(PKG, DOC, {});
    const before = docNow(s.getState());
    const doc = setField(before, ["looks", 1, "title"], "Navy");
    expect(applyOp(s, { refused: "A skin holds 16 looks at most." })).toBe(false);
    expect(docNow(s.getState())).toBe(before);
    expect(voiceOf(s).getState().notice?.words).toBe("A skin holds 16 looks at most.");
    expect(
      applyOp(s, {
        doc,
        step: "rename the look Blue to Navy",
        said: "Blue renamed Navy",
        show: { look: 1, view: 0 },
        node: { kind: "look", look: 1 },
      }),
    ).toBe(true);
    expect(docNow(s.getState()).manifest.looks[1]?.title).toBe("Navy");
    expect(s.getState().view).toEqual({ look: 1, view: 0 });
    expect(structureOf(s).getState().node).toEqual({ kind: "look", look: 1 });
    expect(voiceOf(s).getState().said.words).toBe("Blue renamed Navy");
    s.getState().undo();
    expect(docNow(s.getState())).toBe(before);
  });
});

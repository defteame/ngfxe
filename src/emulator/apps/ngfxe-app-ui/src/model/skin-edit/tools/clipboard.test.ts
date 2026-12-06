// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ctxOf, drive, keyAt, keyIn, sel, shapeAt, testDoc } from "../../../test/skinTools";
import { axisUpright } from "../axis";
import { nameOf, outlineOf, shapesOf, type SkinDoc } from "../document";
import { clipKey, clipOf, paste } from "./clipboard";
import { pointsTool } from "./points";
import { selectTool } from "./select";

const keys = (doc: SkinDoc) => shapesOf(doc, { look: 0, view: 0 }).filter((s) => s.kind === "key");
const copyKey = (k: string, over = {}) => keyIn(k, { mod: true, ...over });

describe("copy, cut and paste", () => {
  it("reads the keys on any layout", () => {
    expect(clipKey({ key: "c", mod: true })).toBe("copy");
    expect(clipKey({ key: "с", code: "KeyC", mod: true })).toBe("copy");
    expect(clipKey({ key: "x", mod: true })).toBe("cut");
    expect(clipKey({ key: "v", mod: false })).toBeUndefined();
  });

  it("copies a key, its outline as it is; pastes it on its view 10 px off, selected, one step", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)) });
    const r = drive(selectTool, ctx, [copyKey("c")]);
    const clip = r.outs[0]?.clipboard;
    expect(clip?.shapes).toEqual([{ target: { kind: "key", key: "1" }, outline: outlineOf(testDoc(), keyAt(0)) }]);
    expect(r.outs[0]?.doc).toBeUndefined();
    const p = drive(selectTool, ctxOf(testDoc(), { ...(clip === undefined ? {} : { clipboard: clip }) }), [
      copyKey("v"),
    ]);
    const doc = p.ctx.doc;
    expect(keys(doc).length).toBe(5);
    const pasted = shapeAt("key", 4);
    expect(nameOf(doc, pasted)).toBe("1");
    expect(outlineOf(doc, pasted)).toEqual({
      kind: "ring",
      ring: [
        [110, 610],
        [190, 610],
        [190, 660],
        [110, 660],
      ],
    });
    expect(p.outs[0]?.step?.label).toBe("paste key 1");
    expect(p.ctx.selection.shapes).toEqual([pasted]);
  });

  it("cuts a key and its partner in mirror mode, in one step; pastes onto the row being placed where it was", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(keyAt(0)), mirror: true, axis: axisUpright(300, 0) });
    const r = drive(selectTool, ctx, [copyKey("x")]);
    expect(r.outs[0]?.step?.label).toBe("cut 1 and 3");
    expect(r.outs[0]?.hover?.words).toBe("Cut 1 and 3 · Undo: Ctrl+Z");
    expect(r.outs[0]?.said).toBeUndefined();
    expect(keys(r.ctx.doc).map((k) => nameOf(r.ctx.doc, k))).toEqual(["2", "power"]);
    const clip = r.outs[0]?.clipboard;
    expect(clip?.shapes.length).toBe(2);
    // one shape kept, a row being placed: placed as that row where it was
    const one = clipOf(testDoc(), { look: 0, view: 0 }, [keyAt(0)], null);
    if (one === undefined) throw new Error("a clip");
    const asRow = paste(testDoc(), { look: 0, view: 0 }, one, { kind: "key", key: "4" });
    expect(nameOf(asRow.doc, shapeAt("key", 4))).toBe("4");
    expect(outlineOf(asRow.doc, shapeAt("key", 4))).toEqual(outlineOf(testDoc(), keyAt(0)));
  });

  it("the points tool copies its shapes too; paste with nothing kept says so", () => {
    const ctx = ctxOf(testDoc(), { selection: sel(shapeAt("cap", 0)) });
    const r = drive(pointsTool, ctx, [copyKey("c")]);
    expect(r.outs[0]?.clipboard?.shapes[0]?.hole).toEqual(outlineOf(testDoc(), shapeAt("cap", 0), true));
    expect(drive(selectTool, ctxOf(testDoc()), [copyKey("v")]).outs[0]?.said).toBe("Nothing copied to paste");
  });

  it("says why nothing is copied or cut: nothing selected, or the frame alone, which is never copied", () => {
    const none = drive(selectTool, ctxOf(testDoc()), [copyKey("c"), copyKey("x")]);
    expect(none.outs.map((o) => o.said)).toEqual(["Select the shapes to copy", "Select the shapes to cut"]);
    // the frame alone, under Select and the points tool: nothing kept, nothing taken out, why said
    const frame = ctxOf(testDoc(), { selection: sel(shapeAt("frame", 0)) });
    const what = (outs: readonly { said?: string; clipboard?: unknown; doc?: unknown }[]) =>
      outs.map((o) => [o.said, o.clipboard, o.doc]);
    const want = [
      ["Can't copy the frame: select shapes", undefined, undefined],
      ["Can't cut the frame: select shapes", undefined, undefined],
    ];
    expect(what(drive(selectTool, frame, [copyKey("c"), copyKey("x")]).outs)).toEqual(want);
    expect(what(drive(pointsTool, frame, [copyKey("c"), copyKey("x")]).outs)).toEqual(want);
  });
});

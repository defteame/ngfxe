// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ALL_LAYERS, ctxOf, drive, dragOf, keyAt, keyIn, ptr, sel, shapeAt, testDoc } from "../../../test/skinTools";
import { axisUpright } from "../axis";
import { outlineOf, type ShapeRef, type SkinDoc } from "../document";
import { readRing } from "../ring-edit";
import { lockedWords } from "../pick";
import { selectTool } from "./select";

const firstAt = (doc: SkinDoc, ref: ShapeRef) => {
  const o = outlineOf(doc, ref);
  return o?.kind === "ring" ? readRing(o.ring)[0]?.at : undefined;
};

/** The keys' list locked. */
const KEYS_LOCKED = { ...ALL_LAYERS, locked: { ...ALL_LAYERS.locked, keys: true } };

describe("a locked list under the select tool", () => {
  it("takes no press on its shapes: over one the hint says so, a click keeps the selection and says so", () => {
    const ctx = ctxOf(testDoc(), { layers: KEYS_LOCKED, selection: sel(shapeAt("screen", 0)) });
    const r = drive(selectTool, ctx, [
      ptr("move", [140, 625], { buttons: 0 }),
      ptr("down", [140, 625]),
      ptr("up", [140, 625]),
    ]);
    expect(r.outs[0]?.hover?.words).toBe(lockedWords("keys"));
    expect(r.outs[2]?.said).toBe("Keys are locked: unlock them in Structure to edit them");
    expect(r.ctx.selection).toEqual(sel(shapeAt("screen", 0)));
    // a drag from it draws a marquee, which holds no locked shape
    const m = drive(selectTool, ctxOf(testDoc(), { layers: KEYS_LOCKED }), dragOf([90, 590], [190, 660]));
    expect(m.ctx.selection.shapes).toEqual([]);
    expect(m.outs[2]?.said).toBeUndefined();
  });

  it("has no handles round a selection holding a locked shape (selected from the structure)", () => {
    // key 1 (100..180, 600..650) selected: its right side's middle handle at [180, 625] would scale it
    const free = drive(selectTool, ctxOf(testDoc(), { selection: sel(keyAt(0)) }), [
      ptr("move", [180, 625], { buttons: 0 }),
    ]);
    expect(free.outs[0]?.hover?.cursor).toBe("ew-resize");
    const r = drive(selectTool, ctxOf(testDoc(), { layers: KEYS_LOCKED, selection: sel(keyAt(0)) }), [
      ptr("move", [180, 625], { buttons: 0 }),
    ]);
    expect(r.outs[0]?.hover?.cursor).toBe("default");
  });
});

describe("the select tool on ngfxe.skin/5", () => {
  it("drags a shape, one step; in mirror mode its partner by the mirrored step, the step naming both", () => {
    const r = drive(selectTool, ctxOf(testDoc()), dragOf([140, 625], [150, 630]));
    expect(firstAt(r.ctx.doc, keyAt(0))).toEqual([110, 605]);
    expect(r.outs[1]?.step).toEqual({ label: "move key 1", group: "drag" });
    const m = drive(
      selectTool,
      ctxOf(testDoc(), { mirror: true, axis: axisUpright(300, 0) }),
      dragOf([140, 625], [150, 630]),
    );
    expect(firstAt(m.ctx.doc, keyAt(2))).toEqual([410, 605]);
    expect(m.outs[1]?.step?.label).toBe("move 1 and 3");
    expect(m.outs[1]?.partners).toEqual([keyAt(2)]);
  });

  it("a click selects, a double-click goes to the points tool, Delete takes partners out with their shapes", () => {
    const click = drive(selectTool, ctxOf(testDoc()), [ptr("down", [140, 625]), ptr("up", [140, 625])]);
    expect(click.ctx.selection).toEqual(sel(keyAt(0)));
    const twice = drive(selectTool, ctxOf(testDoc()), [ptr("down", [140, 625], { clicks: 2 })]);
    expect(twice.outs[0]?.tool).toBe("points");
    const gone = drive(selectTool, ctxOf(testDoc(), { selection: sel(keyAt(0)), mirror: true }), [keyIn("Delete")]);
    expect(gone.outs[0]?.step?.label).toBe("delete 1 and 3");
    expect(gone.outs[0]?.hover?.words).toBe("Delete 1 and 3 · Undo: Ctrl+Z");
    expect(gone.outs[0]?.said).toBeUndefined();
    expect(outlineOf(gone.ctx.doc, keyAt(2))).toBeUndefined();
  });

  it("the arrows nudge by 1, 10 and 0.1 px; Tab walks the shapes", () => {
    const r = drive(selectTool, ctxOf(testDoc(), { selection: sel(keyAt(0)) }), [
      keyIn("ArrowRight"),
      keyIn("ArrowDown", { shift: true }),
      keyIn("ArrowLeft", { alt: true }),
    ]);
    expect(firstAt(r.ctx.doc, keyAt(0))).toEqual([100.9, 610]);
    const tab = drive(selectTool, ctxOf(testDoc(), { selection: sel(shapeAt("frame", 0)) }), [keyIn("Tab")]);
    expect(tab.ctx.selection).toEqual(sel(shapeAt("screen", 0)));
  });

  it("in mirror mode the axis's line, where no shape is, drags across", () => {
    const ctx = ctxOf(testDoc(), { mirror: true, axis: axisUpright(300, 0) });
    const r = drive(selectTool, ctx, dragOf([300, 800], [305, 800]));
    const axis = r.outs[1]?.axis;
    expect(axis?.at[0]).toBeCloseTo(305, 9);
  });

  it("a marquee on nothing selects the shapes it holds wholly; Shift adds, Alt takes away; a click lets go", () => {
    // round keys 1 (100..180 × 600..650) and 2 (260..340), not 3 (420..500); started off the keypad light (580..590)
    const m = drive(selectTool, ctxOf(testDoc()), dragOf([90, 590], [350, 660]));
    expect(m.outs[1]?.marquee).toEqual([90, 590, 350, 660]);
    expect(m.ctx.selection).toEqual(sel(keyAt(0), keyAt(1)));
    expect(m.outs[2]?.marquee).toBeNull();
    const more = drive(selectTool, m.ctx, dragOf([410, 596], [510, 660], { shift: true }));
    expect(more.ctx.selection).toEqual(sel(keyAt(0), keyAt(1), keyAt(2)));
    const less = drive(selectTool, more.ctx, dragOf([250, 596], [350, 660], { alt: true }));
    expect(less.ctx.selection).toEqual(sel(keyAt(0), keyAt(2)));
    const click = drive(selectTool, less.ctx, [ptr("down", [60, 800]), ptr("up", [60, 800])]);
    expect(click.ctx.selection).toEqual(sel());
  });
});

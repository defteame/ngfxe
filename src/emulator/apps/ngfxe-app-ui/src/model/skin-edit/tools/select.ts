// SPDX-License-Identifier: MPL-2.0
// The select tool (V). A press selects the shape the pick takes (`../pick.ts`; with Alt, the one below the selection),
// Shift adds or removes, a press on nothing deselects, a drag from nothing draws a marquee. A press becomes a drag only
// past its threshold (`./common.ts`'s `SLOP_PX`); a drag moves the selection, snapped by its own sides and anchors
// (`../snap.ts`'s `snapMove`), one step. A double click enters the shape's points. In mirror mode partners move by the
// mirrored step and the axis itself can be dragged or tilted unless locked (double-click resets it). The arrows nudge,
// Tab steps through shapes, Delete deletes. Turn and scale handles are `./transform.ts`; a handle is taken inside a
// selected shape only on its own mark, so a finger's tap on a small key takes the key.

import { len } from "../../geom";
import { axisUpright, type Axis } from "../axis";
import {
  outlineOf,
  sameShape,
  shapesOf,
  viewAt,
  withoutShapes,
  type Pt,
  type ShapeRef,
  type SkinDoc,
} from "../document";
import { dist, extentOf, inOutline, nearestOnSegment, type Extent } from "../geom";
import { axisXAt, viewAxisOf } from "../partners";
import { lockedWords, takeable, type Layer } from "../pick";
import type { Held } from "../snap";
import {
  ARROWS,
  lockedAxis,
  NONE,
  panOf,
  pastSlop,
  reachOf,
  released,
  lockedUnder,
  shapeAt,
  shapeWords,
  snapMoveFor,
  nudgeGroup,
  stepShapesWords,
  stepWords,
  undoOffer,
} from "./common";
import { clipboardKey } from "./clipboard";
import { mirrorFor, moveBoth, partnerTake, type Mirror } from "./mirrored";
import { extentOfShapes, transformBoth, transformHandlesOf, transformOf, type TransformId } from "./transform";
import type { Hover, PointerIn, Selection, Tool, ToolCtx, ToolOut } from "./tool";

/** The partners mirror mode moves or deletes with `shapes`: each one's partner that is another shape and not among
 *  them. */
function partnersOf(m: Mirror | null, doc: SkinDoc, shapes: readonly ShapeRef[]): ShapeRef[] {
  const out: ShapeRef[] = [];
  for (const r of shapes) {
    const t = partnerTake(m, doc, r);
    if (t === undefined || t.self || shapes.some((x) => sameShape(x, t.ref)) || out.some((x) => sameShape(x, t.ref)))
      continue;
    out.push(t.ref);
  }
  return out;
}

/** The tool's state: idle, or a press on the selection from `at` on `base` (a drag once `dragging`). */
export type SelectState =
  | { readonly kind: "idle" }
  | {
      readonly kind: "press";
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly base: SkinDoc;
      readonly shapes: readonly ShapeRef[];
      readonly click: Selection;
      readonly label: string;
      readonly dragging: boolean;
      /** What the drag's snap holds to. */
      readonly held: Held;
      /** The mirror its links were decided at, at the press (none: off). */
      readonly mirror: Mirror | null;
    }
  | {
      readonly kind: "marquee";
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly add: boolean;
      readonly take: boolean;
      readonly dragging: boolean;
      /** The locked layer the press landed on (a click there is said so). */
      readonly locked?: Layer;
    }
  | {
      readonly kind: "transform";
      readonly id: TransformId;
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly extent: Extent;
      readonly base: SkinDoc;
      readonly shapes: readonly ShapeRef[];
      readonly dragging: boolean;
      readonly mirror: Mirror | null;
    }
  | {
      readonly kind: "axis";
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      /** The axis as the press found it, and whether its knob was taken (a tilt) or its line (a shift). */
      readonly from: Axis;
      readonly knob: boolean;
      readonly dragging: boolean;
    };

const IDLE: SelectState = { kind: "idle" };

/** The tool's words while the pointer is over nothing. */
export const SELECT_WORDS =
  "Select: click to select, drag to move · Shift+click: add or remove · Space: pan · + and −: zoom";

/** The axis's line across the frame: its ends (the top one its knob), and the height it tilts about. */
function axisEnds(ctx: ToolCtx, axis: Axis): { readonly top: Pt; readonly bottom: Pt; readonly pivot: number } {
  const f = viewAt(ctx.doc, ctx.view)?.frame ?? [0, 0, 0, 0];
  const [y0, y1] = [f[1], f[1] + f[3]];
  return { top: [axisXAt(axis, y0), y0], bottom: [axisXAt(axis, y1), y1], pivot: (y0 + y1) / 2 };
}

/** The axis as the session holds it (else the view's as it opens). */
const axisOf = (ctx: ToolCtx): Axis => ctx.axis ?? viewAxisOf(ctx.doc, ctx.view).axis;

/** What of the axis a press at `e` takes (mirror on, axis unlocked): its knob wherever it is, else its line where no
 *  shape is. */
function axisAt(e: PointerIn, ctx: ToolCtx, hit: ShapeRef | undefined): { knob: boolean } | undefined {
  if (!ctx.mirror || ctx.axisLocked === true) return undefined;
  const reach = reachOf(e, ctx);
  const { top, bottom } = axisEnds(ctx, axisOf(ctx));
  if (dist(top, e.at) <= reach * 1.5) return { knob: true };
  if (hit !== undefined) return undefined;
  return dist(nearestOnSegment(e.at, top, bottom), e.at) <= reach ? { knob: false } : undefined;
}

/** The axis dragged (a plain reflection): shifted by the pointer's step, or tilted about the frame's middle height
 *  (Shift: upright). */
function axisDragged(ctx: ToolCtx, s: Extract<SelectState, { kind: "axis" }>, at: Pt, shift: boolean): Axis {
  const { pivot } = axisEnds(ctx, s.from);
  const x = axisXAt(s.from, pivot);
  if (s.knob) {
    const dy = at[1] - pivot;
    if (shift || Math.abs(dy) < 1) return axisUpright(x, 0);
    const b = (at[0] - x) / dy;
    return { at: [x - b * pivot, 0], dir: unitOf([b, 1]), keystone: 0, skew: 0 };
  }
  const across = [s.from.dir[1], -s.from.dir[0]] as const;
  const k = (at[0] - s.at[0]) * across[0] + (at[1] - s.at[1]) * across[1];
  return { at: [s.from.at[0] + k * across[0], s.from.at[1] + k * across[1]], dir: s.from.dir, keystone: 0, skew: 0 };
}

/** A way made a unit's length. */
function unitOf(a: Pt): Pt {
  const n = len(a);
  return n > 1e-12 ? [a[0] / n, a[1] / n] : [0, 1];
}

/** The shapes a marquee's box holds wholly, on the layers that may be taken (the frame never). */
function shapesWithin(ctx: ToolCtx, box: Extent): ShapeRef[] {
  return shapesOf(ctx.doc, ctx.view).filter((r) => {
    if (r.kind === "frame" || !takeable(ctx.layers, r.kind)) return false;
    const o = outlineOf(ctx.doc, r);
    if (o === undefined) return false;
    const e = extentOf(o);
    return e[0] >= box[0] && e[1] >= box[1] && e[2] <= box[2] && e[3] <= box[3];
  });
}

/** The handle round the selection a press at `e` takes, where one is within reach. */
function handleAt(e: PointerIn, ctx: ToolCtx): TransformId | undefined {
  // a selection holding a locked list's shape (selected from the structure) has no handles
  if (ctx.selection.shapes.some((r) => !takeable(ctx.layers, r.kind))) return undefined;
  // inside a selected shape a press is the shape's unless it lands on a handle's own mark (a finger's reach would cover
  // a small key)
  const inside = ctx.selection.shapes.some((r) => {
    const o = r.kind === "frame" ? undefined : outlineOf(ctx.doc, r);
    return o !== undefined && inOutline(o, e.at);
  });
  const reach = inside ? HANDLE_MARK_PX / Math.max(ctx.zoom, 1e-6) : reachOf(e, ctx);
  let best: { id: TransformId; d: number } | undefined;
  for (const h of transformHandlesOf(ctx.doc, ctx.selection.shapes, ctx.zoom)) {
    const d = dist(h.at, e.at);
    if (d <= reach && (best === undefined || d < best.d)) best = { id: h.id, d };
  }
  return best?.id;
}

/** How far from a handle's middle its own mark reaches, screen pixels: a press inside a selected shape takes a handle
 *  only this near it. */
export const HANDLE_MARK_PX = 5;

/** The pointer's look over a handle round the selection. */
const HANDLE_CURSORS: Readonly<Record<TransformId, string>> = {
  nw: "nwse-resize",
  se: "nwse-resize",
  ne: "nesw-resize",
  sw: "nesw-resize",
  n: "ns-resize",
  s: "ns-resize",
  e: "ew-resize",
  w: "ew-resize",
  turn: "grab",
};

/** What a press at the pointer would take, in words. */
function hoverAt(e: PointerIn, ctx: ToolCtx): Hover {
  const handle = handleAt(e, ctx);
  if (handle !== undefined)
    return {
      target: null,
      cursor: HANDLE_CURSORS[handle],
      words:
        handle === "turn"
          ? "Drag: turn · Shift: 15° steps"
          : "Drag: scale · Shift: keep its shape · Alt: from its middle",
    };
  const hit = shapeAt(e, ctx);
  const axis = axisAt(e, ctx, hit);
  if (axis !== undefined) {
    return {
      target: { kind: "axis", knob: axis.knob },
      cursor: axis.knob ? "grab" : "ew-resize",
      words: axis.knob
        ? "The axis's knob: drag to tilt it · Shift: upright · double-click: reset"
        : "The axis: drag to move it · double-click: reset",
    };
  }
  if (hit === undefined) {
    // over a locked list's shape: what a press does not take, and why
    const locked = lockedUnder(e, ctx);
    return { target: null, cursor: "default", words: locked === undefined ? SELECT_WORDS : lockedWords(locked) };
  }
  return {
    target: { kind: "shape", ref: hit },
    cursor: "move",
    words: `${shapeWords(ctx.doc, hit)}: drag to move it · double-click: its points · Alt+click: the shape below`,
  };
}

export const selectTool: Tool<SelectState> = {
  id: "select",
  words: SELECT_WORDS,
  start: () => IDLE,

  pointer(s, e, ctx): ToolOut<SelectState> {
    if (e.type === "down") {
      const handle = handleAt(e, ctx);
      const extent = extentOfShapes(ctx.doc, ctx.selection.shapes);
      if (handle !== undefined && extent !== undefined) {
        const state: SelectState = {
          kind: "transform",
          id: handle,
          at: e.at,
          pointer: e.pointer,
          extent,
          base: ctx.doc,
          shapes: ctx.selection.shapes,
          dragging: false,
          mirror: mirrorFor(ctx),
        };
        return { state, cursor: HANDLE_CURSORS[handle], hover: null };
      }
      const hit = shapeAt(e, ctx);
      const axis = axisAt(e, ctx, hit);
      if (axis !== undefined) {
        if (e.clicks >= 2) return { state: IDLE, axis: null, hover: null };
        const state: SelectState = {
          kind: "axis",
          at: e.at,
          pointer: e.pointer,
          from: axisOf(ctx),
          knob: axis.knob,
          dragging: false,
        };
        return { state, cursor: axis.knob ? "grabbing" : "ew-resize", hover: null };
      }
      // on nothing: a marquee, once the press strays past its threshold (a click lets the selection go)
      if (hit === undefined) {
        const locked = lockedUnder(e, ctx);
        const state: SelectState = {
          kind: "marquee",
          at: e.at,
          pointer: e.pointer,
          add: e.shift,
          take: e.alt,
          dragging: false,
          ...(locked === undefined ? {} : { locked }),
        };
        return { state, hover: null };
      }
      if (e.clicks >= 2) return { state: IDLE, selection: { shapes: [hit], nodes: [] }, tool: "points", hover: null };
      const selected = ctx.selection.shapes.some((x) => sameShape(x, hit));
      if (e.shift && selected) {
        return {
          state: IDLE,
          selection: { shapes: ctx.selection.shapes.filter((x) => !sameShape(x, hit)), nodes: [] },
          hover: null,
        };
      }
      const shapes = e.shift ? [...ctx.selection.shapes, hit] : selected ? ctx.selection.shapes : [hit];
      // the mirror's links decided now, for the whole gesture
      const mirror = mirrorFor(ctx);
      const state: SelectState = {
        kind: "press",
        at: e.at,
        pointer: e.pointer,
        base: ctx.doc,
        shapes,
        click: { shapes: e.shift ? shapes : [hit], nodes: [] },
        label: stepWords(ctx.doc, "move", shapes, partnersOf(mirror, ctx.doc, shapes)),
        dragging: false,
        held: {},
        mirror,
      };
      return { state, selection: { shapes, nodes: [] }, cursor: "move", hover: null };
    }
    if (s.kind === "marquee") {
      const box: Extent = [
        Math.min(s.at[0], e.at[0]),
        Math.min(s.at[1], e.at[1]),
        Math.max(s.at[0], e.at[0]),
        Math.max(s.at[1], e.at[1]),
      ];
      if (e.type === "cancel") return { state: IDLE, marquee: null };
      if (released(e)) {
        // a click on a locked list's shape: nothing taken, the selection kept, why said
        if (!s.dragging && s.locked !== undefined) return { state: IDLE, said: lockedWords(s.locked), marquee: null };
        if (!s.dragging) return { state: IDLE, selection: s.add ? ctx.selection : NONE, marquee: null };
        const inside = shapesWithin(ctx, box);
        const was = ctx.selection.shapes;
        const shapes = s.take
          ? was.filter((x) => !inside.some((y) => sameShape(x, y)))
          : s.add
            ? [...was, ...inside.filter((y) => !was.some((x) => sameShape(x, y)))]
            : inside;
        return { state: IDLE, selection: { shapes, nodes: [] }, marquee: null };
      }
      if (!s.dragging && !pastSlop(s, e.at, ctx.zoom)) return { state: s };
      return { state: { ...s, dragging: true }, marquee: box, cursor: "crosshair" };
    }
    if (s.kind === "transform") {
      if (e.type === "cancel") return s.dragging ? { state: IDLE, discard: true } : { state: IDLE };
      if (released(e)) return s.dragging ? { state: IDLE, close: true } : { state: IDLE };
      if (!s.dragging && !pastSlop(s, e.at, ctx.zoom)) return { state: s };
      const t = transformOf(s.id, s.extent, s.at, e.at, e.shift, e.alt);
      const done = transformBoth(s.base, s.shapes, t, s.mirror);
      const label = stepWords(s.base, t.kind === "turn" ? "turn" : "scale", s.shapes, done.partners);
      return {
        state: { ...s, dragging: true },
        doc: done.doc,
        step: { label, group: "drag" },
        cursor: HANDLE_CURSORS[s.id],
        ...(done.partners.length === 0 ? {} : { partners: done.partners }),
        ...(done.said === undefined || s.dragging ? {} : { said: done.said }),
      };
    }
    if (s.kind === "axis") {
      if (e.type === "cancel") return { state: IDLE, ...(s.dragging ? { axis: s.from } : {}) };
      if (released(e)) return { state: IDLE };
      if (!s.dragging && !pastSlop(s, e.at, ctx.zoom)) return { state: s };
      return { state: { ...s, dragging: true }, axis: axisDragged(ctx, s, e.at, e.shift), cursor: "grabbing" };
    }
    if (s.kind !== "press") return e.type === "move" ? { state: s, hover: hoverAt(e, ctx) } : { state: s };
    if (e.type === "cancel") return s.dragging ? { state: IDLE, discard: true, guides: [] } : { state: IDLE };
    if (released(e)) return s.dragging ? { state: IDLE, close: true, guides: [] } : { state: IDLE, selection: s.click };
    // a move: nothing until the press passes its threshold, then the drag from where it was grabbed
    if (!s.dragging && !pastSlop(s, e.at, ctx.zoom)) return { state: s };
    const raw: Pt = [e.at[0] - s.at[0], e.at[1] - s.at[1]];
    const lock = e.shift ? lockedAxis(raw) : undefined;
    const by: Pt = lock === undefined ? raw : lock === 0 ? [raw[0], 0] : [0, raw[1]];
    // the partners the mirror moves are no targets: they move with it
    const exclude = [...s.shapes, ...partnersOf(s.mirror, s.base, s.shapes)];
    const snapped = snapMoveFor(by, e, ctx, s.shapes, exclude, s.base, s.held, lock);
    const moved = moveBoth(s.base, s.shapes, snapped.by, s.mirror);
    return {
      state: { ...s, dragging: true, held: snapped.held },
      doc: moved.doc,
      step: { label: s.label, group: "drag" },
      guides: snapped.guides,
      cursor: "move",
      ...(moved.partners.length === 0 ? {} : { partners: moved.partners }),
      ...(moved.said === undefined || s.dragging ? {} : { said: moved.said }),
    };
  },

  key(s, e, ctx): ToolOut<SelectState> {
    const arrow = ARROWS[e.key];
    if (e.type === "up") return arrow === undefined ? { state: s } : { state: s, close: true, handled: true };
    if (e.key === "Escape") {
      if (s.kind === "axis") return { state: IDLE, ...(s.dragging ? { axis: s.from } : {}), handled: true };
      if (s.kind === "marquee") return { state: IDLE, marquee: null, handled: true };
      if (s.kind === "press" || s.kind === "transform")
        return { state: IDLE, ...(s.dragging ? { discard: true } : {}), guides: [], handled: true };
      const any = ctx.selection.shapes.length > 0 || ctx.selection.nodes.length > 0;
      return any ? { state: IDLE, selection: NONE, handled: true } : { state: s };
    }
    const clip = clipboardKey(e, ctx, mirrorFor(ctx), stepShapesWords);
    if (clip !== undefined) return { state: s, ...clip };
    const shapes = ctx.selection.shapes;
    if (arrow !== undefined) {
      if (shapes.length === 0) return { state: s, pan: panOf(arrow, e.shift), handled: true };
      const n = e.shift ? 10 : e.alt ? 0.1 : 1;
      const m = mirrorFor(ctx);
      const moved = moveBoth(ctx.doc, shapes, [arrow[0] * n, arrow[1] * n], m);
      const label = stepWords(ctx.doc, "nudge", shapes, moved.partners);
      return {
        state: s,
        doc: moved.doc,
        step: { label, group: nudgeGroup(ctx.selection) },
        handled: true,
        ...(moved.partners.length === 0 ? {} : { partners: moved.partners }),
        ...(moved.said === undefined || e.repeat ? {} : { said: moved.said }),
      };
    }

    if (e.key === "Tab") {
      const all = shapesOf(ctx.doc, ctx.view);
      if (all.length === 0) return { state: s, handled: true };
      const at = all.findIndex((x) => shapes.some((y) => sameShape(x, y)));
      const next = all[e.shift ? (at <= 0 ? all.length - 1 : at - 1) : (at + 1) % all.length];
      return { state: s, selection: next === undefined ? NONE : { shapes: [next], nodes: [] }, handled: true };
    }
    if (e.key === "Delete" || e.key === "Backspace") {
      const gone = shapes.filter((x) => x.kind !== "frame");
      if (gone.length === 0) return { state: s, handled: true };
      const partners = partnersOf(mirrorFor(ctx), ctx.doc, gone);
      const doc = withoutShapes(ctx.doc, [...gone, ...partners]);
      const label = stepWords(ctx.doc, "delete", gone, partners);
      // the hint offers Undo; the live region says the step
      const hover = { target: null, cursor: "default", words: undoOffer(label) };
      return { state: s, doc, step: { label }, selection: NONE, hover, handled: true };
    }
    return { state: s };
  },
};

// SPDX-License-Identifier: MPL-2.0
// The drawing tools: Box (R), Rounded box (U), Ellipse (E), the Screen tool a display's row arms, and Frame. A drag
// from corner to corner draws (Shift: square or circle; Alt: from the middle), and the release places the shape for the
// row being placed (`ToolCtx.target`) in one step; a click places one the size of the last. Frame sets the view's frame
// once, then hands back to Select. A rounded box takes the radius for new corners (else a quarter of its shorter side);
// an ellipse is four smooth points; a screen keeps its display's shape. Under the mirror a key's unplaced partner is
// placed as its image (`withPartner`), and a middle key or screen is drawn centred on the axis.

import type { Axis } from "../axis";
import {
  placedShape,
  withOutline,
  type Box,
  type Outline,
  type Pt,
  type ShapeRef,
  type ShapeTarget,
  type SkinDoc,
} from "../document";
import { mirrorImage } from "../mirror-map";
import { partner } from "../pairs";
import { axisXAt, keysByName, shortName, viewAxisOf } from "../partners";
import { boxRing, ellipseRing, readRing, writeRing, type BoxPx } from "../ring-edit";
import { pastSlop, released, shapeWords, snapFor } from "./common";
import type { Guide, PointerIn, Tool, ToolCtx, ToolId, ToolOut } from "./tool";

/** A drawing tool's state: idle, or a press at `at` (its corner `from`, snapped; a drag once `dragging`); and the
 *  last box's size, which a click places again. */
export type DrawState =
  | { readonly kind: "idle"; readonly last?: readonly [number, number] }
  | {
      readonly kind: "drag";
      readonly from: Pt;
      readonly at: Pt;
      readonly pointer: PointerIn["pointer"];
      readonly dragging: boolean;
      readonly last?: readonly [number, number];
    };

const IDLE: DrawState = { kind: "idle" };

/** A rounded box's corners' radius where no radius for new corners is set, a share of its shorter side. */
export const ROUNDED_SHARE = 0.25;

/** The hint line's words of a drawing tool with nothing to draw. */
export const NOTHING_TO_DRAW = "Nothing to draw: place a row of the structure first";

/** The box from corner `a` to corner `b`, either way round. */
const boxFrom = (a: Pt, b: Pt): BoxPx => [
  Math.min(a[0], b[0]),
  Math.min(a[1], b[1]),
  Math.abs(b[0] - a[0]),
  Math.abs(b[1] - a[1]),
];

/** The box dragged from `from` to `to`: Shift a square (or `aspect`'s shape, always), Alt from the middle. */
export function boxOf(from: Pt, to: Pt, e: PointerIn, aspect?: readonly [number, number]): BoxPx {
  let [bx, by] = to;
  const ratio = aspect !== undefined ? aspect[0] / aspect[1] : e.shift ? 1 : undefined;
  if (ratio !== undefined) {
    let [w, h] = [Math.abs(bx - from[0]), Math.abs(by - from[1])];
    if (w > h * ratio) w = h * ratio;
    else h = w / ratio;
    bx = from[0] + Math.sign(bx - from[0] || 1) * w;
    by = from[1] + Math.sign(by - from[1] || 1) * h;
  }
  const a: Pt = e.alt ? [2 * from[0] - bx, 2 * from[1] - by] : from;
  return boxFrom(a, [bx, by]);
}

/** A box in whole pixels, as a screen and the frame hold it. */
const wholeBox = (b: BoxPx): Box => [Math.round(b[0]), Math.round(b[1]), Math.round(b[2]), Math.round(b[3])];

/** A ring outline of points. */
const ringOf = (points: ReturnType<typeof boxRing>): Outline => ({ kind: "ring", ring: writeRing(points) });

/** The axis a tool draws about: the session's, else the view's as it opens. */
export function drawAxis(ctx: ToolCtx, doc: SkinDoc = ctx.doc): Axis {
  return ctx.axis ?? viewAxisOf(doc, ctx.view).axis;
}

/** A key's partner placed as the mirror image of `o` where mirror mode is on and that partner is unplaced: the
 *  document and the partner. */
export function withPartner(
  doc: SkinDoc,
  target: ShapeTarget,
  o: Outline,
  ctx: ToolCtx,
): { readonly doc: SkinDoc; readonly partner?: ShapeRef } {
  if (!ctx.mirror || target.kind !== "key" || o.kind !== "ring") return { doc };
  const other = partner(target.key);
  if (other === undefined || other === target.key || keysByName(doc, ctx.view).has(other)) return { doc };
  const image: Outline = { kind: "ring", ring: writeRing(mirrorImage(readRing(o.ring), drawAxis(ctx, doc))) };
  const placed = placedShape(doc, ctx.view, { kind: "key", key: other }, image);
  return { doc: placed.doc, partner: placed.ref };
}

/** Whether what a tool draws is drawn centred on the axis under the mirror: a key of the middle column, a screen. */
function centred(target: ShapeTarget | undefined): boolean {
  if (target?.kind === "screen") return true;
  return target?.kind === "key" && partner(target.key) === target.key;
}

/** A box moved so that its middle is on the axis, its size kept. */
function onAxis(b: BoxPx, axis: Axis): BoxPx {
  const [, y, w, h] = b;
  return [axisXAt(axis, y + h / 2) - w / 2, y, w, h];
}

/** What a drawing tool draws from its box. */
interface Drawn {
  /** Its shape as it is drawn. */
  readonly outline: (box: BoxPx, ctx: ToolCtx) => Outline;
  /** What it draws: the target as given, made, or none. */
  readonly target: (ctx: ToolCtx) => ShapeTarget | undefined;
  /** The aspect its box keeps, where it keeps one. */
  readonly aspect?: (ctx: ToolCtx) => readonly [number, number] | undefined;
  /** What it draws and how, the hint line's words. */
  readonly words: string;
}

/** A target drawn with a ring (a screen is the screen tool's). */
const ringed = (ctx: ToolCtx): ShapeTarget | undefined =>
  ctx.target === undefined || ctx.target.kind === "screen" ? undefined : ctx.target;

/** The display a drawn screen is of: the row's (none where the face lacks it), else the face's first; with none, the
 *  box is free. */
function displayOf(ctx: ToolCtx): { readonly id: string; readonly size: readonly [number, number] } | undefined {
  if (ctx.target?.kind === "screen") {
    const id = ctx.target.display;
    return ctx.displays.find((d) => d.id === id);
  }
  return ctx.displays[0];
}

function drawTool(id: ToolId, d: Drawn): Tool<DrawState> {
  const words = d.words;
  return {
    id,
    words,
    start: () => IDLE,

    pointer(s, e, ctx): ToolOut<DrawState> {
      const target = d.target(ctx);
      const frame = id === "frame";
      if (!frame && target === undefined) {
        const hover = { target: null, cursor: "not-allowed", words: NOTHING_TO_DRAW };
        return { state: IDLE, cursor: "not-allowed", ...(e.type === "move" ? { hover } : {}) };
      }
      const snapped = snapFor(e.at, e, ctx, []);
      if (e.type === "down") {
        const last = s.last === undefined ? {} : { last: s.last };
        const state: DrawState = {
          kind: "drag",
          from: snapped.at,
          at: e.at,
          pointer: e.pointer,
          dragging: false,
          ...last,
        };
        return { state, guides: snapped.guides, cursor: "crosshair", hover: null };
      }
      if (s.kind !== "drag") {
        const hover = { target: null, cursor: "crosshair", words };
        return { state: s, guides: snapped.guides, cursor: "crosshair", ...(e.type === "move" ? { hover } : {}) };
      }
      const kept: DrawState = s.last === undefined ? IDLE : { kind: "idle", last: s.last };
      const done = { state: kept, preview: null, ghost: null, guides: [] as readonly Guide[] };
      if (e.type === "cancel") return done;
      // a press let go within its threshold: a click, a box of the last size at it
      const dragging = s.dragging || pastSlop(s, e.at, ctx.zoom);
      if (!dragging && !released(e)) return { state: s };
      if (!dragging && (s.last === undefined || frame)) return done;
      const size = s.last ?? [0, 0];
      const drawn: BoxPx = dragging
        ? boxOf(s.from, snapped.at, e, d.aspect?.(ctx))
        : [s.from[0] - size[0] / 2, s.from[1] - size[1] / 2, size[0], size[1]];
      const box = ctx.mirror && !frame && centred(target) ? onAxis(drawn, drawAxis(ctx)) : drawn;
      const outline = d.outline(box, ctx);
      if (!released(e)) {
        return {
          state: s.dragging ? s : { ...s, dragging: true },
          preview: { outline },
          guides: snapped.guides,
        };
      }
      if (box[2] < 1 || box[3] < 1) return done;
      const next: DrawState = { kind: "idle", last: [box[2], box[3]] };
      if (frame) {
        const ref: ShapeRef = { ...ctx.view, kind: "frame", index: 0 };
        return { ...done, doc: withOutline(ctx.doc, ref, outline), step: { label: "set the frame" }, tool: "select" };
      }
      if (target === undefined) return done;
      const placed = placedShape(ctx.doc, ctx.view, target, outline);
      const both = withPartner(placed.doc, target, outline, ctx);
      const label =
        both.partner === undefined
          ? `draw ${shapeWords(placed.doc, placed.ref)}`
          : `draw ${shortName(both.doc, placed.ref)} and ${shortName(both.doc, both.partner)}`;
      return {
        ...done,
        state: next,
        doc: both.doc,
        step: { label },
        selection: { shapes: [placed.ref], nodes: [] },
        placed: placed.ref,
      };
    },

    key(s, e): ToolOut<DrawState> {
      if (e.type === "down" && e.key === "Escape" && s.kind === "drag")
        return { state: IDLE, preview: null, guides: [], handled: true };
      return { state: s };
    },
  };
}

export const rectTool = drawTool("rect", {
  outline: (b) => ringOf(boxRing(b)),
  target: ringed,
  words: "Box: drag from corner to corner · Shift: a square · Alt: from the middle",
});

export const roundedTool = drawTool("rounded", {
  outline: (b, ctx) =>
    ringOf(boxRing(b, ctx.radius !== undefined && ctx.radius > 0 ? ctx.radius : Math.min(b[2], b[3]) * ROUNDED_SHARE)),
  target: ringed,
  words: "Rounded box: drag from corner to corner · Shift: a square · Alt: from the middle",
});

export const ellipseTool = drawTool("ellipse", {
  outline: (b) => ringOf(ellipseRing(b)),
  target: ringed,
  words: "Ellipse: drag from corner to corner · Shift: a circle · Alt: from the middle",
});

export const screenTool = drawTool("screen", {
  outline: (b) => ({ kind: "box", box: wholeBox(b) }),
  // a display's row is drawn as given; with none, the face's first display
  target: (ctx) => {
    if (ctx.target?.kind === "screen") return ctx.target;
    const d = displayOf(ctx);
    return d === undefined ? undefined : { kind: "screen", display: d.id };
  },
  aspect: (ctx) => displayOf(ctx)?.size,
  words: "Screen: drag from corner to corner, its display's shape kept · Alt: from the middle",
});

export const frameTool = drawTool("frame", {
  outline: (b) => ({ kind: "box", box: wholeBox(b) }),
  target: () => undefined,
  words: "Frame: drag the view's frame from corner to corner, then back to Select",
});

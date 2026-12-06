// SPDX-License-Identifier: MPL-2.0
// What the tools share: the press (a drag only past a pointer's threshold; a release the page never heard ends it),
// reach per pointer, the pick (`../pick.ts`), shapes in words for step labels, the arrows' pan, and snapping from a
// tool's context.

import { len } from "../../geom";
import { nameOf, type Pt, type ShapeRef, type SkinDoc } from "../document";
import { dist } from "../geom";
import { shortName } from "../partners";
import { NUDGE } from "../history";
import { lockedAt, pick, pickBelow, type Layer, type PickCtx } from "../pick";
import { snapHandle, snapMove, snapPoint, type Held, type MoveSnapped, type Own, type Snapped } from "../snap";
import type { PointerIn, Selection, ToolCtx } from "./tool";
import { roundHundredths } from "../../../shared/lib/round";

export const NONE: Selection = { shapes: [], nodes: [] };

/** How far a handle reaches, screen pixels: a mouse's and a pen's, and a finger's (a 44 px target). */
export const REACH_PX = { mouse: 6, pen: 6, touch: 22 } as const;

/** How far a handle reaches for the event `e`, picture pixels. */
export function reachOf(e: PointerIn, ctx: ToolCtx): number {
  return REACH_PX[e.pointer] / Math.max(ctx.zoom, 1e-6);
}

/** How far a press may move and still be a click, screen pixels: a mouse's, a pen's, a finger's. */
export const SLOP_PX = { mouse: 3, pen: 4, touch: 8 } as const;

/** A press: where it came down, by what. */
export interface Press {
  readonly at: Pt;
  readonly pointer: PointerIn["pointer"];
}

/** Whether the pointer has moved past the press's threshold at `zoom`: from there it is a drag. */
export function pastSlop(press: Press, at: Pt, zoom: number): boolean {
  return dist(press.at, at) * zoom > SLOP_PX[press.pointer];
}

/** Whether the event ends a press: its release, or a move with no button held (a release the page never heard). */
export function released(e: PointerIn): boolean {
  return e.type === "up" || (e.type === "move" && e.buttons === 0);
}

/** The pick's context for the tool's event. */
export function pickOf(e: PointerIn, ctx: ToolCtx): PickCtx {
  return { doc: ctx.doc, view: ctx.view, layers: ctx.layers, zoom: ctx.zoom, pointer: e.pointer };
}

/** The shape a press of `e` takes: the pick's at its point (`../pick.ts`); with Alt held, the one below the selection
 *  there. */
export function shapeAt(e: PointerIn, ctx: ToolCtx): ShapeRef | undefined {
  const c = pickOf(e, ctx);
  return e.alt ? pickBelow(c, e.at, ctx.selection.shapes) : pick(c, e.at);
}

/** The locked layer a press lands on where it takes no shape (`../pick.ts`'s `lockedAt`): said, not taken. */
export function lockedUnder(e: PointerIn, ctx: ToolCtx): Layer | undefined {
  return lockedAt(pickOf(e, ctx), e.at);
}

/** A shape in words: "key 5", "cap up and down", "light keypad", "move to closed", "screen main",
 *  "hole", "the frame". */
export function shapeWords(doc: SkinDoc, ref: ShapeRef): string {
  const name = nameOf(doc, ref);
  switch (ref.kind) {
    case "key":
      return name === undefined ? "a key" : `key ${name}`;
    case "cap":
      return name === undefined ? "cap" : `cap ${name.split("_").join(" and ")}`;
    case "light":
      return `light ${name ?? ""}`.trimEnd();
    case "move":
      return `move to ${name ?? ""}`.trimEnd();
    case "screen":
      return `screen ${name ?? ""}`.trimEnd();
    case "hole":
      return "hole";
    case "frame":
      return "the frame";
  }
}

/** The group a nudge of `sel` is recorded in: its run (`../history.ts`'s `NUDGE_RUN_MS`) is of that selection alone. */
export function nudgeGroup(sel: Selection): string {
  const shapes = sel.shapes.map((s) => `${s.kind}:${String(s.look)}:${String(s.view)}:${String(s.index)}`).sort();
  const nodes = sel.nodes
    .map((n) => `${n.shape.kind}:${String(n.shape.index)}:${n.hole === true ? "h" : ""}:${JSON.stringify(n.handle)}`)
    .sort();
  return `${NUDGE}:${shapes.join(",")}|${nodes.join(",")}`;
}

/** A step taken out of the document, said with the way back: "Delete key 5 · Undo: Ctrl+Z". */
export function undoOffer(label: string): string {
  return `${label.charAt(0).toUpperCase()}${label.slice(1)} · Undo: Ctrl+Z`;
}

/** What an edit that curved a rounded corner's side says (Undo brings the radius back). */
export function unroundWords(n: number): string {
  return n === 1
    ? "A rounded corner beside the curve became curve points · Undo: Ctrl+Z"
    : `${String(n)} rounded corners beside the curve became curve points · Undo: Ctrl+Z`;
}

/** Shapes in a step's words: one's ("key 4"), two as mirror mode names a pair ("4 and 6"), or how many. */
export function stepShapesWords(doc: SkinDoc, refs: readonly ShapeRef[]): string {
  const [a, b] = refs;
  if (refs.length === 2 && a !== undefined && b !== undefined) return `${shortName(doc, a)} and ${shortName(doc, b)}`;
  return shapesWords(doc, refs);
}

/** A step's words for `verb` on `shapes` and the partners that went with them ("move key 4", "move 4 and 6"). */
export function stepWords(
  doc: SkinDoc,
  verb: string,
  shapes: readonly ShapeRef[],
  partners: readonly ShapeRef[],
): string {
  const [one] = shapes;
  const [two] = partners;
  if (one !== undefined && two !== undefined && shapes.length === 1 && partners.length === 1)
    return `${verb} ${shortName(doc, one)} and ${shortName(doc, two)}`;
  if (partners.length > 0) return `${verb} ${String(shapes.length + partners.length)} shapes`;
  return `${verb} ${shapesWords(doc, shapes)}`;
}

/** A radius in words as the file holds it ("1.11 px", "6 px"). */
export function radiusWords(r: number): string {
  return `${String(roundHundredths(r))} px`;
}

/** Several shapes in words: one's, or how many. */
export function shapesWords(doc: SkinDoc, refs: readonly ShapeRef[]): string {
  const [first] = refs;
  if (first === undefined) return "nothing";
  return refs.length === 1 ? shapeWords(doc, first) : `${refs.length} shapes`;
}

/** How far an arrow pans, screen pixels (Shift: ten times as far). */
export const PAN_STEP_PX = 40;

/** The arrows' directions, as a move of what is selected, one pixel. */
export const ARROWS: Readonly<Record<string, Pt>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

/** The pan an arrow makes (`ARROWS`), screen pixels; Shift ten times as far. */
export function panOf(way: Pt, shift: boolean): Pt {
  const n = PAN_STEP_PX * (shift ? 10 : 1);
  return [way[0] === 0 ? 0 : -way[0] * n, way[1] === 0 ? 0 : -way[1] * n];
}

/** The pan an arrow makes, screen pixels; none for another key. */
export function arrowPan(key: string, shift: boolean): Pt | undefined {
  const a = ARROWS[key];
  return a === undefined ? undefined : panOf(a, shift);
}

/** Whether the event holds snapping off: Ctrl or ⌘ alone (`mod`). Alt keeps its meanings (the shape below,
 *  subtracting from a marquee, a tenth of a pixel). */
export function snapOff(e: PointerIn): boolean {
  return e.mod;
}

/** The snap's context for the tool's event on `doc`, the shapes `exclude` none of its targets. */
function snapCtx(e: PointerIn, ctx: ToolCtx, exclude: readonly ShapeRef[], doc: SkinDoc) {
  return {
    doc,
    view: ctx.view,
    snapping: ctx.snapping,
    layers: ctx.layers,
    zoom: ctx.zoom,
    off: snapOff(e),
    exclude,
    ...(ctx.axis === undefined ? {} : { axis: ctx.axis }),
  };
}

/** The point `at` snapped for the tool's event, the shapes `exclude` none of its targets, `own`'s points among them. */
export function snapFor(
  at: Pt,
  e: PointerIn,
  ctx: ToolCtx,
  exclude: readonly ShapeRef[],
  doc = ctx.doc,
  own?: Own,
  held?: Held,
): Snapped {
  return snapPoint(snapCtx(e, ctx, exclude, doc), at, own, held);
}

/** The shapes `refs` moved by `by`, snapped for the tool's event by their own sides, middles and anchors (`exclude`
 *  offers no targets, `held` holds, `lock` keeps one axis). */
export function snapMoveFor(
  by: Pt,
  e: PointerIn,
  ctx: ToolCtx,
  refs: readonly ShapeRef[],
  exclude: readonly ShapeRef[],
  doc: SkinDoc,
  held?: Held,
  lock?: 0 | 1,
): MoveSnapped {
  return snapMove(snapCtx(e, ctx, exclude, doc), refs, by, held, lock);
}

/** A handle at `at` snapped for the tool's event: level or plumb with its point `anchor` alone. */
export function snapHandleFor(at: Pt, anchor: Pt, e: PointerIn, ctx: ToolCtx, doc = ctx.doc): Snapped {
  return snapHandle(snapCtx(e, ctx, [], doc), anchor, at);
}

/** A move locked to the stronger of its axes (Shift held): the axis it keeps, the other one's still. */
export function lockedAxis(by: Pt): 0 | 1 {
  return Math.abs(by[0]) >= Math.abs(by[1]) ? 0 : 1;
}

/** A move locked to the nearest of eight directions (Shift on a point), keeping its length along it. */
export function lockedWay(by: Pt): Pt {
  if (len(by) === 0) return by;
  const a = Math.round(Math.atan2(by[1], by[0]) / (Math.PI / 4)) * (Math.PI / 4);
  const along = by[0] * Math.cos(a) + by[1] * Math.sin(a);
  const r = (v: number) => (Math.abs(v) < 1e-9 ? 0 : v);
  return [r(along * Math.cos(a)), r(along * Math.sin(a))];
}

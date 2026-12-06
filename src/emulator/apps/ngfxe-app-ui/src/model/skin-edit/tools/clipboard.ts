// SPDX-License-Identifier: MPL-2.0
// Copy, cut and paste: the selected shapes taken whole, their points as they are, and placed again.
//
// - **Copy** (Ctrl/Cmd+C) keeps the selected shapes (never the frame): each one's row (a key by name, a cap by its
//   keys, a light, a move, a screen, a hole) and its outline exactly, a cap with its hole. In mirror mode each one's
//   partner is kept with it.
// - **Cut** (Ctrl/Cmd+X) keeps them and deletes them, in one step.
// - **Paste** (Ctrl/Cmd+V) places what is kept: as the row being placed, where one shape is kept (its outline where it
//   was); otherwise each as its own row again. On the view it was copied from it lands 10 px right and down, so it is
//   seen; on another view where it was. The pasted shapes are selected; one step.
//
// The session keeps what is copied (`ToolCtx.clipboard`, returned as `ToolOut.clipboard`) for any tool and view.

import {
  capKeysOf,
  fieldAt,
  movedShapes,
  nameOf,
  outlineOf,
  placedShape,
  sameShape,
  shapePath,
  withOutline,
  withoutShapes,
  type Outline,
  type Pt,
  type ShapeRef,
  type ShapeTarget,
  type SkinDoc,
  type ViewRef,
} from "../document";
import { undoOffer } from "./common";
import { partnerTake, type Mirror } from "./mirrored";

/** A shape kept: its row, its outline, and a cap's hole. */
export interface ClipShape {
  readonly target: ShapeTarget;
  readonly outline: Outline;
  readonly hole?: Outline;
}

/** What copy keeps: the shapes, and the view they were copied from. */
export interface Clip {
  readonly from: ViewRef;
  readonly shapes: readonly ClipShape[];
}

/** How far a paste on the view copied from lands from where the shapes were, picture pixels. */
export const PASTE_STEP = 10;

/** A shape's row as the document places it, where it has one (the frame: none). */
export function targetOf(doc: SkinDoc, ref: ShapeRef): ShapeTarget | undefined {
  const field = (name: string) => fieldAt(doc, [...shapePath(ref), name]);
  const name = nameOf(doc, ref);
  switch (ref.kind) {
    case "key":
      return name === undefined ? undefined : { kind: "key", key: name };
    case "cap":
      return { kind: "cap", keys: capKeysOf(doc, ref) };
    case "light": {
      const glow = field("glow");
      if (name === undefined) return undefined;
      return typeof glow === "number" ? { kind: "light", light: name, glow } : { kind: "light", light: name };
    }
    case "move":
      return name === undefined ? undefined : { kind: "move", to: name };
    case "screen": {
      const rotate = field("rotate");
      if (name === undefined) return undefined;
      return rotate === 90 || rotate === 180 || rotate === 270
        ? { kind: "screen", display: name, rotate }
        : { kind: "screen", display: name };
    }
    case "hole":
      return { kind: "hole" };
    case "frame":
      return undefined;
  }
}

/** The shapes `shapes` and, under the mirror `m`, their partners: each once, the frame never. */
export function withPartners(doc: SkinDoc, shapes: readonly ShapeRef[], m: Mirror | null): ShapeRef[] {
  const out: ShapeRef[] = [];
  const add = (r: ShapeRef) => {
    if (r.kind !== "frame" && !out.some((x) => sameShape(x, r))) out.push(r);
  };
  for (const r of shapes) {
    add(r);
    const t = partnerTake(m, doc, r);
    if (t !== undefined && !t.self) add(t.ref);
  }
  return out;
}

/** What copy keeps of the shapes `shapes` on `view`; none where nothing can be kept. */
export function clipOf(doc: SkinDoc, view: ViewRef, shapes: readonly ShapeRef[], m: Mirror | null): Clip | undefined {
  const kept: ClipShape[] = [];
  for (const r of withPartners(doc, shapes, m)) {
    const target = targetOf(doc, r);
    const outline = outlineOf(doc, r);
    if (target === undefined || outline === undefined) continue;
    const hole = r.kind === "cap" ? outlineOf(doc, r, true) : undefined;
    kept.push(hole === undefined ? { target, outline } : { target, outline, hole });
  }
  return kept.length === 0 ? undefined : { from: { look: view.look, view: view.view }, shapes: kept };
}

/** Cut: the shapes `shapes` (and their partners under `m`) kept and taken out. */
export function cut(
  doc: SkinDoc,
  view: ViewRef,
  shapes: readonly ShapeRef[],
  m: Mirror | null,
): { readonly doc: SkinDoc; readonly clip: Clip; readonly gone: readonly ShapeRef[] } | undefined {
  const clip = clipOf(doc, view, shapes, m);
  if (clip === undefined) return undefined;
  const gone = withPartners(doc, shapes, m);
  return { doc: withoutShapes(doc, gone), clip, gone };
}

/** Paste: what `clip` keeps placed on `view`, as `target` where one row is being placed and one shape
 *  is kept; the document and the shapes placed. */
export function paste(
  doc: SkinDoc,
  view: ViewRef,
  clip: Clip,
  target?: ShapeTarget,
): { readonly doc: SkinDoc; readonly placed: readonly ShapeRef[] } {
  const same = clip.from.look === view.look && clip.from.view === view.view;
  const [one] = clip.shapes;
  const asRow = target !== undefined && clip.shapes.length === 1 && one !== undefined;
  const by: Pt = same && !asRow ? [PASTE_STEP, PASTE_STEP] : [0, 0];
  let d = doc;
  const placed: ShapeRef[] = [];
  for (const s of clip.shapes) {
    const t = asRow ? target : s.target;
    // a box's row takes a box, a ring's a ring: a kept outline of the other form is not placed as that row
    if ((t.kind === "screen") !== (s.outline.kind === "box")) continue;
    const p = placedShape(d, view, t, s.outline);
    d = p.doc;
    if (s.hole !== undefined && p.ref.kind === "cap") d = withOutline(d, p.ref, s.hole, true);
    placed.push(p.ref);
  }
  if (by[0] !== 0 || by[1] !== 0) d = movedShapes(d, placed, by);
  return { doc: d, placed };
}

/** Why Copy or Cut (`which`) takes nothing: nothing selected, or the frame alone (`frame`), which is the view's and is
 *  never copied ("The frame is not a shape to cut: select the shapes to cut"). */
export function nothingToCopyWords(which: "copy" | "cut", frame: boolean): string {
  return frame ? `Can't ${which} the frame: select shapes` : `Select the shapes to ${which}`;
}

/** The keys of copy, cut and paste: Ctrl/Cmd with C, X or V, on any keyboard layout (`code`). */
export function clipKey(e: {
  readonly key: string;
  readonly code?: string;
  readonly mod: boolean;
}): "copy" | "cut" | "paste" | undefined {
  if (!e.mod) return undefined;
  const k = e.code === undefined ? e.key.toLowerCase() : e.code.replace(/^Key/, "").toLowerCase();
  return k === "c" ? "copy" : k === "x" ? "cut" : k === "v" ? "paste" : undefined;
}

/** Copy, cut or paste for a tool's key: what the tool gives back, or none where the key is none of them.
 *  The selection's shapes are what is copied or cut, their step's words a shape's or a count's. */
export function clipboardKey(
  e: { readonly key: string; readonly code?: string; readonly mod: boolean },
  ctx: {
    readonly doc: SkinDoc;
    readonly view: ViewRef;
    readonly selection: { readonly shapes: readonly ShapeRef[] };
    readonly clipboard?: Clip;
    readonly target?: ShapeTarget;
  },
  m: Mirror | null,
  words: (doc: SkinDoc, refs: readonly ShapeRef[]) => string,
):
  | {
      readonly doc?: SkinDoc;
      readonly step?: { readonly label: string };
      readonly clipboard?: Clip;
      readonly selection?: { readonly shapes: readonly ShapeRef[]; readonly nodes: readonly never[] };
      readonly said?: string;
      readonly hover?: { readonly target: null; readonly cursor: string; readonly words: string };
      readonly handled: true;
    }
  | undefined {
  const which = clipKey(e);
  if (which === undefined) return undefined;
  if (which === "paste") {
    const clip = ctx.clipboard;
    if (clip === undefined) return { said: "Nothing copied to paste", handled: true };
    const done = paste(ctx.doc, ctx.view, clip, ctx.target);
    if (done.placed.length === 0) return { said: "What was copied does not fit this row", handled: true };
    return {
      doc: done.doc,
      step: { label: `paste ${words(done.doc, done.placed)}` },
      selection: { shapes: done.placed, nodes: [] },
      handled: true,
    };
  }
  const shapes = ctx.selection.shapes.filter((r) => r.kind !== "frame");
  if (shapes.length === 0) return { said: nothingToCopyWords(which, ctx.selection.shapes.length > 0), handled: true };
  if (which === "copy") {
    const clip = clipOf(ctx.doc, ctx.view, shapes, m);
    return clip === undefined ? { said: "Nothing to copy", handled: true } : { clipboard: clip, handled: true };
  }
  const done = cut(ctx.doc, ctx.view, shapes, m);
  if (done === undefined) return { said: "Nothing to cut", handled: true };
  const label = `cut ${words(ctx.doc, done.gone)}`;
  return {
    doc: done.doc,
    step: { label },
    clipboard: done.clip,
    selection: { shapes: [], nodes: [] },
    hover: { target: null, cursor: "default", words: undoOffer(label) },
    handled: true,
  };
}

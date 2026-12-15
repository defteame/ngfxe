// SPDX-License-Identifier: MPL-2.0
// The editing session: the skin editor's own store (the README's exception to one store), made when the editor opens a
// skin and dropped when it closes. It holds the document and its history (each step keeps where it was made, so an undo
// goes back there), the view and selection, each view's canvas and axis, the layers, the check, the saved skin, the
// draft (`./drafts.ts`) and the row being placed (`model/skin-edit/place.ts`). What other screens read stays in the
// main store (`editing`).

import { createContext, useContext } from "react";
import { useStore } from "zustand";
import { createStore, type StoreApi } from "zustand/vanilla";

import type { Skin5Package, Skin5View, SkinChecked, SkinFinding, SkinPackage } from "@ngfxe/core";

import {
  docOf,
  sameShape,
  shapesOf,
  viewAt,
  type NewPicture,
  type ShapeRef,
  type SkinDoc,
  type ViewRef,
} from "../../model/skin-edit/document";
import {
  close,
  discardOpen,
  historyOf,
  present,
  record,
  redo,
  redoable,
  undo,
  undoable,
  type History,
  type Recorded,
} from "../../model/skin-edit/history";
import type { Axis } from "../../model/skin-edit/axis";
import { listWords, setByHand } from "../../model/skin-edit/byHand";
import { axisXAt, viewAxisOf } from "../../model/skin-edit/partners";
import { NONE_LOCKED } from "../../model/skin-edit/pick";
import { viewKey } from "../../model/skin-edit/pictures";
import { DRAWING_TOOLS, nextPlacing, placingTool, type Placing } from "../../model/skin-edit/place";
import type { Clip } from "../../model/skin-edit/tools/clipboard";
import type { Selection, Snapping, ToolId } from "../../model/skin-edit/tools/tool";
import type { Size } from "./pictureSizes";
import { layerOf, releaseNewPictures, viewsOf, type Layer } from "./shapes";
import type { CanvasView } from "./viewport";

export type Ground = "checker" | "light" | "dark";

export const NOTHING: Selection = { shapes: [], nodes: [] };

/** Every layer shown (a session's start). */
const ALL_SHOWN: Readonly<Record<Layer, boolean>> = {
  frame: true,
  screens: true,
  keys: true,
  caps: true,
  lights: true,
  moves: true,
};

/** Where the editor is, as a history step keeps it. */
export interface Place {
  readonly selection: Selection;
  readonly view: ViewRef;
  readonly canvas: CanvasView | null;
}

/** A view's key among the kept canvases and axes (`look/view`, by index). */
const refKey = (v: ViewRef) => `${String(v.look)}/${String(v.view)}`;

/** The last save's outcome; refused in the core's words. */
export type SaveState =
  | { readonly kind: "idle" }
  | { readonly kind: "saving" }
  | { readonly kind: "saved"; readonly version: number; readonly copy: boolean }
  | { readonly kind: "refused"; readonly words: string };

/** The editing session's state and its actions. */
export interface SessionState {
  /** The skin as the library lists it (after a copy is saved, the copy). */
  pkg: SkinPackage;
  readonly pictures: Readonly<Record<string, string>>;
  /** Each picture's loaded size, by file (`./pictureSizes.ts`). */
  pictureSizes: Readonly<Record<string, Size>>;
  history: History<Place>;
  view: ViewRef;
  /** null: fitted, until the canvas has its size. */
  canvas: CanvasView | null;
  /** How the canvas last showed each view (by `look/view`). */
  canvases: Readonly<Record<string, CanvasView | null>>;
  /** null: the tool's own words. */
  hint: string | null;
  /** Whether a press of the canvas is under way (no live check runs until it ends). */
  gesture: boolean;
  layers: Readonly<Record<Layer, boolean>>;
  /** Drawn, but the canvas neither takes nor snaps to their shapes (the structure still selects them). */
  locked: Readonly<Record<Layer, boolean>>;
  ground: Ground;
  selection: Selection;
  tool: ToolId;
  snapping: Snapping;
  /** On at open where the view's mirror plane is found. */
  mirror: boolean;
  /** By `look/view`: fixed as the session opens, moved by hand. */
  axes: Readonly<Record<string, AxisHeld>>;
  axisLocked: boolean;
  /** The radius for new corners, picture pixels; null or 0: sharp. */
  radius: number | null;
  /** Reshape's reach, picture pixels. */
  reach: number;
  /** What copy or cut last kept, for any tool and view (not kept in the draft). */
  clipboard: Clip | null;
  /** null until the first answer. */
  checked: { readonly doc: SkinDoc; readonly result: SkinChecked } | null;
  /** null: it answered. */
  checkFailed: string | null;
  findingsOpen: boolean;
  /** The skin as last saved (at first, as opened) and its version. */
  saved: { readonly doc: SkinDoc; readonly version: number };
  save: SaveState;
  /** Whether *Save a copy…* is asked. */
  copying: boolean;
  /** The draft's id: the skin's, or for a built-in skin the copy's id *Save a copy…* offers. */
  draft: string;
  /** The document the core keeps as the draft; null: none kept. */
  kept: SkinDoc | null;
  /** null: kept, or none asked. */
  keptFailed: string | null;
  /** A Back the core's refusal held: the next one leaves without the draft. */
  leaving: boolean;
  /** The row being placed and the chain on from it; null: nothing placed. */
  placing: Placing | null;
  /** A row placed (*Place*): the drawing tools draw it, the Pen armed (a screen's: the Screen tool). */
  place(p: Placing): void;
  /** The chain goes on to the next row the view lacks; none left, back to Select. */
  placedNext(): void;
  /** Placing ended (Escape). */
  endPlacing(): void;
  /** Another look shown at its front view (else its first), fitted, nothing selected. */
  showLook(look: number): void;
  showView(view: number): void;
  /** The canvas's view changed (zoomed, panned, fitted). */
  setCanvas(v: CanvasView | null): void;
  /** Its selected shapes are deselected. */
  showLayer(layer: Layer, on: boolean): void;
  /** Its selected shapes stay selected. */
  lockLayer(layer: Layer, on: boolean): void;
  setGround(g: Ground): void;
  select(s: Selection): void;
  setTool(t: ToolId): void;
  setSnapping(s: Snapping): void;
  setMirror(on: boolean): void;
  /** A plain reflection; null: the found axis again. */
  setAxis(axis: Axis | null): void;
  lockAxis(on: boolean): void;
  findAgain(): void;
  setRadius(r: number | null): void;
  setPictureSizes(sizes: Readonly<Record<string, Size>>): void;
  setReach(r: number): void;
  setClipboard(c: Clip): void;
  /** Recorded as a step (`how`: its words, its gesture). */
  change(doc: SkinDoc, how: Omit<Recorded, "at">): void;
  /** A later change is a step of its own. */
  endGesture(): void;
  undo(): void;
  redo(): void;
  /** Its open step dropped with its change. */
  discard(): void;
  setHint(words: string | null): void;
  setGesture(on: boolean): void;
  /** *Save a copy…* asked, or put away. */
  askCopy(open: boolean): void;
  /** The core's check of `doc` answered. */
  setChecked(doc: SkinDoc, result: SkinChecked): void;
  setCheckFailed(words: string): void;
  showFindings(open: boolean): void;
  /** Shows what a finding points at: its view and shape (its layer shown); a finding of the skin or a look selects
   *  nothing. */
  reveal(f: SkinFinding): void;
  saving(): void;
  /** `doc` saved in place by the core as `version`: the skin as last saved, its history kept. */
  savedAs(doc: SkinDoc, version: number): void;
  /** Saved as a copy `pkg`: the editor goes on with the copy, `doc` as opened, with a new history. */
  copied(pkg: SkinPackage, doc: SkinDoc): void;
  /** null: words its own dialog shows (a copy's). */
  refused(words: string | null): void;
  /** Every change since the last save discarded as one step. */
  discardChanges(): void;
  /** `doc` kept by the core as the draft (null: the draft discarded). */
  keptAs(doc: SkinDoc | null): void;
  /** `leaving`: at a Back, so the next Back leaves. */
  keepRefused(words: string, leaving?: boolean): void;
}

export type Session = StoreApi<SessionState>;

/** A view's axis as the session holds it: whether it was set by hand, how it was found (the fit's words), and the
 *  axis found at open. */
export interface AxisHeld {
  readonly axis: Axis;
  readonly hand: boolean;
  readonly words: string;
  readonly found: { readonly axis: Axis; readonly words: string };
}

/** The axis as the view `view` opens on `doc` (`../../model/skin-edit/partners.ts`'s `viewAxisOf`). */
function axisFound(doc: SkinDoc, view: ViewRef): AxisHeld {
  const a = viewAxisOf(doc, view);
  return { axis: a.axis, hand: false, words: a.words, found: { axis: a.axis, words: a.words } };
}

/** Whether the view's mirror plane is found: mirror mode is on at open where it is. */
function planeFound(doc: SkinDoc, view: ViewRef): boolean {
  return viewAt(doc, view) !== undefined && viewAxisOf(doc, view).frame !== undefined;
}

/** For a view added after the session opened: the frame's middle, upright. */
const NO_AXIS: AxisHeld = {
  axis: { at: [0, 0], dir: [0, 1], keystone: 0, skew: 0 },
  hand: false,
  words: "",
  found: { axis: { at: [0, 0], dir: [0, 1], keystone: 0, skew: 0 }, words: "" },
};

export function axisOfSession(s: Pick<SessionState, "axes" | "view">): AxisHeld {
  return s.axes[refKey(s.view)] ?? NO_AXIS;
}

/** How far apart two axes are across the view's frame, pixels: what *Find again* weighs. */
export function axisMoved(doc: SkinDoc, view: ViewRef, a: Axis, b: Axis): number {
  const f = viewAt(doc, view)?.frame ?? [0, 0, 0, 0];
  return Math.max(...[f[1], f[1] + f[3]].map((y) => Math.abs(axisXAt(a, y) - axisXAt(b, y))));
}

/** What mirror mode needs for an edit outside the canvas (`model/skin-edit/tools/mirrored.ts`'s `mirrorFor`). */
export function mirrorCtx(s: Pick<SessionState, "mirror" | "axes" | "view" | "history">): {
  readonly mirror: boolean;
  readonly axis?: Axis;
  readonly view: ViewRef;
  readonly doc: SkinDoc;
} {
  const held = axisOfSession(s);
  return { mirror: s.mirror, ...(held.hand ? { axis: held.axis } : {}), view: s.view, doc: docNow(s) };
}

export const REACH = 20;

function axesOf(doc: SkinDoc): Record<string, AxisHeld> {
  const out: Record<string, AxisHeld> = {};
  doc.manifest.looks.forEach((_, look) => {
    viewsOf(doc.manifest, look).forEach((_v, view) => {
      out[refKey({ look, view })] = axisFound(doc, { look, view });
    });
  });
  return out;
}

/** Each view's axis a draft kept set by hand (by look id and view key), on the session's own keys; unknown views
 *  dropped. */
function keptAxes(doc: SkinDoc, kept: Readonly<Record<string, Axis>>): Record<string, Axis> {
  const out: Record<string, Axis> = {};
  doc.manifest.looks.forEach((l, look) => {
    viewsOf(doc.manifest, look).forEach((v, view) => {
      const axis = kept[`${l.id}/${viewKey(v)}`];
      if (axis !== undefined) out[refKey({ look, view })] = axis;
    });
  });
  return out;
}

export function docNow(s: Pick<SessionState, "history">): SkinDoc {
  return present(s.history);
}

/** A change made outside the canvas (a typed number, an outline's text, a mirror command), one step: the keys and
 *  caps it changed are set by hand in it (`../../model/skin-edit/byHand.ts`), and the hint says so. */
export function changeByHand(
  st: Pick<SessionState, "history" | "view" | "change" | "setHint">,
  doc: SkinDoc,
  how: Omit<Recorded, "at">,
): void {
  const hand = setByHand(docNow(st), doc, st.view);
  st.change(hand.doc, how);
  if (hand.pinned.length > 0) {
    const who = listWords(hand.pinned);
    const them = hand.pinned.length === 1 ? "it" : "them";
    st.setHint(`${who.charAt(0).toUpperCase()}${who.slice(1)} set by hand: the fit does not move ${them}`);
  }
}

export function shownView(s: Pick<SessionState, "history" | "view">): Skin5View | null {
  return viewAt(docNow(s), s.view) ?? null;
}

/** The look and view a door names (`editing`'s): the look by id, the view by key (`front@open`). */
export interface Want {
  look?: string | undefined;
  view?: string | undefined;
}

function frontOf(views: readonly Skin5View[]): number {
  return Math.max(
    views.findIndex((v) => v.side === "front"),
    0,
  );
}

/** Where a session opens: the door's look, else the first picture look, else the first; its view, else the first
 *  front, else the first. */
export function openingAt(m: Skin5Package, want: Want = {}): ViewRef {
  const named = m.looks.findIndex((l) => l.id === want.look);
  const pictured = m.looks.findIndex((_, i) => viewsOf(m, i).length > 0);
  const look = named >= 0 ? named : Math.max(pictured, 0);
  const views = viewsOf(m, look);
  const byKey = views.findIndex((v) => viewKey(v) === want.view);
  return { look, view: byKey >= 0 ? byKey : frontOf(views) };
}

/** `sel` without what the view `ref` no longer has (an undo removed it). */
function stillThere(doc: SkinDoc, ref: ViewRef, sel: Selection): Selection {
  const there = shapesOf(doc, ref);
  const keep = (r: ShapeRef) => there.some((t) => sameShape(t, r));
  const shapes = sel.shapes.filter(keep);
  const nodes = sel.nodes.filter((n) => keep(n.shape));
  return shapes.length === sel.shapes.length && nodes.length === sel.nodes.length ? sel : { shapes, nodes };
}

/** A session's draft as it opens: its id, a resumed draft's document with the pictures and copies it brings, its
 *  mirror state (`MirrorKept`) and its hidden and locked lists. */
export interface DraftOpened {
  readonly id: string;
  readonly resumed?: Skin5Package;
  readonly pictures?: ReadonlyMap<string, NewPicture>;
  readonly copies?: ReadonlyMap<string, string>;
  readonly mirror?: {
    readonly on: boolean;
    readonly axes: Readonly<Record<string, Axis>>;
    readonly locked: boolean;
  };
  readonly layers?: {
    readonly shown: Readonly<Record<Layer, boolean>>;
    readonly locked: Readonly<Record<Layer, boolean>>;
  };
}

/** The label of the step a resumed draft makes over the saved skin. */
export const RESUMED = "Resume the draft";

/** The label of *Discard changes*'s step. */
export const DISCARDED = "Discard changes";

/** A session for `pkg`, its manifest and file addresses `pictures`, at `want`; steps timed by `now`. The pictures
 *  `builtin` are a built-in skin's (the core's word, by bytes): their provenance stays. The draft is kept under
 *  `draft`'s id; a resumed draft is a step of its own over the saved skin. */
export function createSession(
  pkg: SkinPackage,
  manifest: Skin5Package,
  pictures: Readonly<Record<string, string>>,
  want: Want = {},
  now: () => number = Date.now,
  builtin: readonly string[] = pkg.built_in ? pkg.files : [],
  draft: DraftOpened = { id: pkg.built_in ? `${pkg.id}-copy` : pkg.id },
): Session {
  const marked = new Set(builtin);
  const doc = docOf(manifest, new Map(), marked);
  const resumed =
    draft.resumed === undefined
      ? null
      : docOf(draft.resumed, draft.pictures ?? new Map(), marked, draft.copies ?? new Map());
  return createStore<SessionState>()((set, get) => {
    /** Where the editor is now. */
    const placeNow = (): Place => {
      const st = get();
      return { selection: st.selection, view: st.view, canvas: st.canvas };
    };
    /** The editor back at `place` (an undo's or redo's): its view and that view's canvas, its selection without what
     *  `doc` lacks. */
    const goTo = (place: Place | undefined, onDoc: SkinDoc): Partial<SessionState> => {
      const st = get();
      if (place === undefined) return { selection: stillThere(onDoc, st.view, st.selection) };
      const there = viewAt(onDoc, place.view) !== undefined ? place.view : st.view;
      const moved = there.look !== st.view.look || there.view !== st.view.view;
      return {
        view: there,
        canvas: there === place.view ? place.canvas : st.canvas,
        canvases: moved ? { ...st.canvases, [refKey(st.view)]: st.canvas } : st.canvases,
        selection: stillThere(onDoc, there, there === place.view ? place.selection : st.selection),
      };
    };
    /** Another view shown: the one left keeps its canvas, the one shown gets its own back (fitted the first time),
     *  nothing selected. */
    const showAt = (at: ViewRef): Partial<SessionState> => {
      const st = get();
      const key = refKey(at);
      return {
        view: at,
        canvases: { ...st.canvases, [refKey(st.view)]: st.canvas },
        canvas: st.canvases[key] ?? null,
        selection: NOTHING,
        hint: null,
        // what was being placed belongs to the view left
        placing: null,
        // a view added since the session opened: its axis found now
        ...(st.axes[key] === undefined ? { axes: { ...st.axes, [key]: axisFound(docNow(st), at) } } : {}),
      };
    };
    /** The view shown's axis set to `held`. */
    const axisTo = (held: AxisHeld) => {
      const st = get();
      set({ axes: { ...st.axes, [refKey(st.view)]: held } });
    };
    const opening = openingAt(resumed?.manifest ?? manifest, want);
    const axes = axesOf(doc);
    for (const [key, axis] of Object.entries(keptAxes(resumed ?? doc, draft.mirror?.axes ?? {}))) {
      const found = axes[key];
      if (found !== undefined) axes[key] = { ...found, axis, hand: true, words: "set by hand" };
    }
    // a resumed draft: a step of its own over the saved skin
    const at = now();
    const opened = historyOf<Place>(doc, at);
    const history =
      resumed === null
        ? opened
        : close(
            record(opened, resumed, { label: RESUMED, at, place: { selection: NOTHING, view: opening, canvas: null } }),
          );
    return {
      pkg,
      pictures,
      pictureSizes: {},
      history,
      view: opening,
      canvas: null,
      canvases: {},
      hint: null,
      gesture: false,
      layers: draft.layers?.shown ?? ALL_SHOWN,
      locked: draft.layers?.locked ?? NONE_LOCKED,
      ground: "checker",
      selection: NOTHING,
      tool: "select",
      snapping: { shapes: true, centre: true },
      mirror: draft.mirror?.on ?? planeFound(doc, opening),
      axes,
      axisLocked: draft.mirror?.locked ?? false,
      radius: null,
      reach: REACH,
      clipboard: null,
      checked: null,
      checkFailed: null,
      findingsOpen: false,
      saved: { doc, version: manifest.version },
      save: { kind: "idle" },
      copying: false,
      draft: draft.id,
      kept: resumed,
      keptFailed: null,
      leaving: false,
      placing: null,
      place(placing) {
        set({ placing, tool: placingTool(placing.target), hint: null });
      },
      placedNext() {
        const st = get();
        if (st.placing === null) return;
        const next = nextPlacing(docNow(st), st.view, st.placing);
        set(next === null ? { placing: null, tool: "select", hint: null } : { placing: next, hint: null });
      },
      endPlacing() {
        if (get().placing !== null) set({ placing: null });
      },
      showLook(look) {
        const m = docNow(get()).manifest;
        if (look === get().view.look || m.looks[look] === undefined) return;
        set(showAt({ look, view: frontOf(viewsOf(m, look)) }));
      },
      showView(view) {
        const at = get().view;
        if (view === at.view || viewsOf(docNow(get()).manifest, at.look)[view] === undefined) return;
        set(showAt({ look: at.look, view }));
      },
      setCanvas(v) {
        set({ canvas: v });
      },
      showLayer(layer, on) {
        const sel = get().selection;
        const gone = (r: ShapeRef) => !on && layerOf(r.kind) === layer;
        const kept: Selection = {
          shapes: sel.shapes.filter((r) => !gone(r)),
          nodes: sel.nodes.filter((n) => !gone(n.shape)),
        };
        const same = kept.shapes.length === sel.shapes.length && kept.nodes.length === sel.nodes.length;
        set({ layers: { ...get().layers, [layer]: on }, selection: same ? sel : kept });
      },
      lockLayer(layer, on) {
        set({ locked: { ...get().locked, [layer]: on } });
      },
      setGround(ground) {
        set({ ground });
      },
      select(selection) {
        set({ selection });
      },
      setTool(tool) {
        // a tool that draws nothing ends what was placed
        if (tool !== get().tool) set({ tool, hint: null, ...(DRAWING_TOOLS.has(tool) ? {} : { placing: null }) });
      },
      setSnapping(snapping) {
        set({ snapping });
      },
      setMirror(mirror) {
        set({ mirror });
      },
      setAxis(axis) {
        const held = axisOfSession(get());
        axisTo(
          axis === null
            ? { ...held, axis: held.found.axis, hand: false, words: held.found.words }
            : { ...held, axis, hand: true, words: "set by hand" },
        );
      },
      lockAxis(axisLocked) {
        set({ axisLocked });
      },
      findAgain() {
        const st = get();
        const found = axisFound(docNow(st), st.view);
        axisTo(found);
      },
      setRadius(radius) {
        set({ radius });
      },
      setPictureSizes(pictureSizes) {
        set({ pictureSizes });
      },
      setReach(reach) {
        set({ reach });
      },
      setClipboard(clipboard) {
        set({ clipboard });
      },
      change(next, how) {
        set({ history: record(get().history, next, { ...how, at: now(), place: placeNow() }) });
      },
      endGesture() {
        const history = close(get().history);
        if (history !== get().history) set({ history });
      },
      discard() {
        const history = discardOpen(get().history);
        if (history === get().history) return;
        set({ history, selection: stillThere(present(history), get().view, get().selection) });
      },
      undo() {
        const history = undo(get().history, placeNow());
        if (history === get().history) return;
        // back to where the step undone began
        set({ history, ...goTo(redoable(history)?.before, present(history)) });
      },
      redo() {
        const history = redo(get().history, placeNow());
        if (history === get().history) return;
        set({ history, ...goTo(undoable(history)?.after, present(history)) });
      },
      setHint(hint) {
        if (hint !== get().hint) set({ hint });
      },
      setGesture(gesture) {
        if (gesture !== get().gesture) set({ gesture });
      },
      askCopy(copying) {
        set({ copying });
      },
      setChecked(checkedDoc, result) {
        set({ checked: { doc: checkedDoc, result }, checkFailed: null });
      },
      setCheckFailed(words) {
        set({ checkFailed: words });
      },
      showFindings(findingsOpen) {
        set({ findingsOpen });
      },
      reveal(f) {
        const m = docNow(get()).manifest;
        if (f.skin == null || f.view == null || viewsOf(m, f.skin)[f.view] === undefined) {
          set({ selection: NOTHING });
          return;
        }
        // the core names a look by its index (`skin`, as its findings have it)
        const at: ViewRef = { look: f.skin, view: f.view };
        const moved = at.look !== get().view.look || at.view !== get().view.view;
        const ref: ShapeRef | null = f.shape == null ? null : { ...at, kind: f.shape.kind, index: f.shape.index };
        const shown = ref !== null && shapesOf(docNow(get()), at).some((r) => sameShape(r, ref)) ? ref : null;
        set({
          ...(moved ? showAt(at) : {}),
          layers: shown === null ? get().layers : { ...get().layers, [layerOf(shown.kind)]: true },
          selection: shown === null ? NOTHING : { shapes: [shown], nodes: [] },
        });
      },
      saving() {
        set({ save: { kind: "saving" } });
      },
      savedAs(savedDoc, version) {
        // the core's save takes the draft with it
        set({
          saved: { doc: savedDoc, version },
          save: { kind: "saved", version, copy: false },
          kept: null,
          keptFailed: null,
          leaving: false,
        });
      },
      copied(copy, copyDoc) {
        const version = copyDoc.manifest.version;
        set({
          pkg: copy,
          history: historyOf<Place>(copyDoc, now()),
          saved: { doc: copyDoc, version },
          save: { kind: "saved", version, copy: true },
          draft: copy.id,
          kept: null,
          keptFailed: null,
          leaving: false,
        });
      },
      refused(words) {
        set({ save: words === null ? { kind: "idle" } : { kind: "refused", words } });
      },
      discardChanges() {
        const st = get();
        const history = close(record(st.history, st.saved.doc, { label: DISCARDED, at: now(), place: placeNow() }));
        if (history === st.history) return;
        set({ history, selection: stillThere(present(history), st.view, st.selection) });
      },
      keptAs(keptDoc) {
        set({ kept: keptDoc, keptFailed: null, leaving: false });
      },
      keepRefused(words, leaving = false) {
        set({ keptFailed: words, leaving });
      },
    };
  });
}

let handed: Session | null = null;

/** Hands `s` to the editor that opens next: a copy reopens the editor under the copy's id, and that editor takes the
 *  session ([`handedTo`]) instead of opening the skin again. */
export function handOver(s: Session): void {
  handed = s;
}

export function handedTo(id: string): Session | null {
  return handed !== null && handed.getState().pkg.id === id ? handed : null;
}

export function handedOver(): void {
  handed = null;
}

const releases = new Map<Session, ReturnType<typeof setTimeout>>();

/** Keeps `s`'s pictures while an editor shows it; the returned function revokes their object URLs a task later
 *  unless an editor shows `s` again (the copy's editor; React mounting twice). */
export function holdPictures(s: Session): () => void {
  clearTimeout(releases.get(s));
  releases.delete(s);
  return () => {
    releases.set(
      s,
      setTimeout(() => {
        releases.delete(s);
        if (handed === s) return;
        const st = s.getState();
        for (const url of Object.values(st.pictures)) if (url.startsWith("blob:")) URL.revokeObjectURL(url);
        releaseNewPictures(st.history.steps.flatMap((step) => [...step.doc.pictures.values()]));
      }, 0),
    );
  };
}

export const SessionContext = createContext<Session | null>(null);

export function useSessionStore(): Session {
  const s = useContext(SessionContext);
  if (s === null) throw new Error("no session above");
  return s;
}

/** A slice of the session; the component renders again when it changes. */
export function useSession<T>(selector: (s: SessionState) => T): T {
  return useStore(useSessionStore(), selector);
}

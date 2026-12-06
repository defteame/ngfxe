// SPDX-License-Identifier: MPL-2.0
// The Structure panel's state (one store per session): the node selected (whose properties show; null where the
// canvas's selection speaks), the rows folded by hand, and a row to bring into sight; and its channels to the editor.
// Tree to editor: `selectNode`, `showNode`, `chooseShapes`, `applyOp` (an operation of
// `model/skin-edit/structureOps.ts`: one step, said), `requestDelete` and `requestKind` (asked first only where placed
// work would be deleted), `typedOp`. Editor to tree: `followSelection` and `revealRows` bring a canvas selection's rows
// into sight; `selectedPartners` marks mirror partners' rows. `askStructure` opens the panel's dialogs.

import { useStore } from "zustand";
import { createStore, type StoreApi } from "zustand/vanilla";

import { sameShape, type ShapeRef, type ViewRef } from "../../model/skin-edit/document";
import { layerOf } from "../../model/skin-edit/pick";
import { mirrorFor, partnerTake } from "../../model/skin-edit/tools/mirrored";
import { listOf, nodeId, shapeNodeId, type NodeRef } from "../../model/skin-edit/structure";
import {
  changeLookKind,
  deleteLook,
  deleteView,
  isRefused,
  kindLoss,
  lookLoss,
  losesWork,
  viewLoss,
  type Loss,
  type OpResult,
} from "../../model/skin-edit/structureOps";
import { askCanvas } from "./rowAsks";
import { docNow, mirrorCtx, useSessionStore, type Session, type SessionState } from "./session";
import { LAYER_WORDS } from "./shapes";
import { refuse, say } from "./voice";

/** What the panel asks before an operation (a dialog, or a row's name edited in place). */
export type StructureAsk =
  | { readonly kind: "picture-look" }
  | { readonly kind: "view"; readonly look: number }
  | { readonly kind: "duplicate-view"; readonly ref: ViewRef }
  | { readonly kind: "rename-shape"; readonly ref: ShapeRef; readonly names: readonly string[] }
  | { readonly kind: "copy"; readonly to: ViewRef }
  | { readonly kind: "kind"; readonly look: number; readonly to: "picture" | "generic" }
  | { readonly kind: "delete"; readonly node: NodeRef }
  | { readonly kind: "rename"; readonly id: string };

/** The panel's state: the node selected, rows folded or opened by hand (by id), a row to bring into sight (`n` tells
 *  repeats apart), and what is asked. */
export interface StructureState {
  readonly node: NodeRef | null;
  readonly open: Readonly<Record<string, boolean>>;
  readonly reveal: { readonly id: string; readonly n: number } | null;
  readonly ask: StructureAsk | null;
}

const stores = new WeakMap<Session, StoreApi<StructureState>>();

export function structureOf(s: Session): StoreApi<StructureState> {
  let v = stores.get(s);
  if (v === undefined) {
    v = createStore<StructureState>(() => ({ node: null, open: {}, reveal: null, ask: null }));
    stores.set(s, v);
  }
  return v;
}

/** The session's Structure panel's state, read in a render. */
export function useStructure<T>(selector: (s: StructureState) => T): T {
  return useStore(structureOf(useSessionStore()), selector);
}

/** A row opened or folded by hand (`id`: its node's). */
export function setOpen(s: Session, id: string, open: boolean): void {
  const st = structureOf(s);
  st.setState({ open: { ...st.getState().open, [id]: open } });
}

/** A node's row reached: the node selected, the shapes deselected; null: the canvas's selection speaks. */
export function selectNode(s: Session, node: NodeRef | null): void {
  structureOf(s).setState({ node });
  if (node !== null && s.getState().selection.shapes.length > 0) s.getState().select({ shapes: [], nodes: [] });
}

/** A look's or view's row pressed: the canvas shows it (a look: its front, else its first view); a list's: its view. */
export function showNode(s: Session, node: NodeRef): void {
  const st = s.getState();
  if (node.kind === "look" || node.kind === "view" || node.kind === "list") {
    if (node.look !== st.view.look) st.showLook(node.look);
    if (node.kind !== "look" && node.view !== s.getState().view.view) s.getState().showView(node.view);
  }
  selectNode(s, node);
}

/** Whether the selection is being set from the tree (`chooseShapes`): `followSelection` lets that one be. */
const choosing = new WeakSet<Session>();

/** A shape's row pressed: its shapes selected (`add`: added, or removed where all are selected), another view shown
 *  first, a hidden list shown again, the shapes brought into sight at their zoom. */
export function chooseShapes(s: Session, refs: readonly ShapeRef[], add = false): void {
  structureOf(s).setState({ node: null });
  const [first] = refs;
  if (first !== undefined) showView(s, first);
  const st = s.getState();
  const was = st.selection.shapes;
  const all = refs.every((r) => was.some((w) => sameShape(w, r)));
  const shapes = !add
    ? refs
    : all
      ? was.filter((w) => !refs.some((r) => sameShape(w, r)))
      : [...was, ...refs.filter((r) => !was.some((w) => sameShape(w, r)))];
  // a hidden list's shapes are neither drawn nor selected: shown again
  const hidden = [...new Set(refs.map((r) => layerOf(r.kind)))].filter((l) => !st.layers[l]);
  for (const l of hidden) st.showLayer(l, true);
  choosing.add(s);
  try {
    st.select({ shapes, nodes: [] });
  } finally {
    choosing.delete(s);
  }
  if (hidden.length > 0) refuse(s, `${hidden.map((l) => LAYER_WORDS[l]).join(" and ")} shown again`);
  const shown = refs.filter((r) => shapes.some((x) => sameShape(x, r)));
  if (shown.length > 0) askCanvas(s, "show", shown);
}

/** The tree follows the canvas's selection, bringing its rows into sight; returns the function that stops it. */
export function followSelection(s: Session): () => void {
  return s.subscribe((now, was) => {
    if (now.selection === was.selection || choosing.has(s)) return;
    const shapes = now.selection.shapes;
    const added = shapes.filter((r) => !was.selection.shapes.some((w) => sameShape(w, r)));
    const [target] = added.length > 0 ? added : shapes;
    if (target !== undefined) revealRows(s, [target]);
  });
}

/** The selected shapes' mirror partners (other, unselected shapes), whose rows are marked; none with mirror mode
 *  off. */
export function selectedPartners(st: SessionState): ShapeRef[] {
  const m = mirrorFor(mirrorCtx(st));
  if (m === null) return [];
  const doc = docNow(st);
  const sel = st.selection.shapes;
  const out: ShapeRef[] = [];
  for (const r of sel) {
    const t = partnerTake(m, doc, r);
    if (t === undefined || t.self) continue;
    if (sel.some((x) => sameShape(x, t.ref)) || out.some((x) => sameShape(x, t.ref))) continue;
    out.push(t.ref);
  }
  return out;
}

/** Shapes selected on the canvas: the first one's list opened, its row brought into sight. */
export function revealRows(s: Session, refs: readonly ShapeRef[]): void {
  const [first] = refs;
  if (first === undefined) return;
  const st = structureOf(s);
  const list: NodeRef = { kind: "list", look: first.look, view: first.view, list: listOf(first.kind) };
  const was = st.getState();
  st.setState({
    node: null,
    open: { ...was.open, [nodeId(list)]: true },
    reveal: { id: shapeNodeId(first), n: (was.reveal?.n ?? 0) + 1 },
  });
}

export function askStructure(s: Session, ask: StructureAsk | null): void {
  structureOf(s).setState({ ask });
}

/** A row brought into sight: the ask cleared. */
export function revealed(s: Session): void {
  structureOf(s).setState({ reveal: null });
}

/** Does an operation: its document one history step, its words said, its view shown, its node selected; a refusal
 *  said. Returns whether it was done. */
export function applyOp(s: Session, r: OpResult): boolean {
  if (isRefused(r)) {
    refuse(s, r.refused);
    return false;
  }
  const st = s.getState();
  st.change(r.doc, { label: r.step });
  st.endGesture();
  if (r.show !== undefined) showView(s, r.show);
  if (r.node !== undefined) selectNode(s, r.node);
  say(s, r.said);
  return true;
}

/** The view `ref` shown, its look first. */
function showView(s: Session, ref: ViewRef): void {
  if (ref.look !== s.getState().view.look) s.getState().showLook(ref.look);
  if (ref.view !== s.getState().view.view) s.getState().showView(ref.view);
}

/** A look's or view's deletion: done at once where no placed work would be deleted (Undo brings it back), else asked
 *  first. */
export function requestDelete(s: Session, node: NodeRef): void {
  const doc = docNow(s.getState());
  if (node.kind === "look") {
    if (losesWork(lookLoss(doc, node.look))) askStructure(s, { kind: "delete", node });
    else applyOp(s, deleteLook(doc, node.look));
  } else if (node.kind === "view") {
    if (losesWork(viewLoss(doc, node))) askStructure(s, { kind: "delete", node });
    else applyOp(s, deleteView(doc, node));
  }
}

/** A look's kind change: to a picture look its front's picture is asked; to generic, done at once unless placed work
 *  would be deleted. */
export function requestKind(s: Session, look: number, to: "picture" | "generic"): void {
  const doc = docNow(s.getState());
  if (to === "picture" || losesWork(kindLoss(doc, look, to))) askStructure(s, { kind: "kind", look, to });
  else applyOp(s, changeLookKind(doc, look, to));
}

/** What a loss takes out, in words: "its 1 view, its 29 outlines and its picture". */
export function lossWords(l: Loss): string {
  const parts = [
    l.views === 0 ? null : `its ${l.views === 1 ? "view" : `${String(l.views)} views`}`,
    l.outlines === 0 ? null : `its ${String(l.outlines)} ${l.outlines === 1 ? "outline" : "outlines"}`,
    l.pictures === 0 ? null : `its ${l.pictures === 1 ? "picture" : `${String(l.pictures)} pictures`}`,
  ].filter((p): p is string => p !== null);
  return parts.length <= 1 ? (parts[0] ?? "nothing") : `${parts.slice(0, -1).join(", ")} and ${parts.at(-1) ?? ""}`;
}

/** An operation done by a typed field: a change of the field's gesture (one step while typed, ended when left),
 *  unsaid; a refusal is thrown for the field to show. */
export function typedOp(s: Session, r: OpResult, group: string): void {
  if (isRefused(r)) throw new Error(r.refused);
  s.getState().change(r.doc, { label: r.step, group });
}

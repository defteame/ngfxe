// SPDX-License-Identifier: MPL-2.0
// The overlays open on the page, in the order they opened. Every kit dialog, sheet, menu and drawer registers from
// when its content is drawn until it is gone (closing motion included), so a page asks the kit what is open, never the
// document. It answers:
//
// - whether an overlay is open (`overlayOpen`), optionally leaving kinds out (a drawer asks about others);
// - whether an element is in one (`inOverlay`: the focus in a menu or a dialog, whose keys are theirs);
// - whether the page is busy with something a layout change would pull away (`pageBusy`: an overlay open, or a field
//   with the keyboard), and when that changes (`onOverlays`);
// - whether an overlay has opened since one closed (`OverlayRef.openedSinceClose`): a closing overlay's focus return
//   (Radix's runs a task after its content is gone, later on a loaded machine) gives way to an overlay opened meanwhile
//   (`closeFocus`); otherwise a menu opened just after a dialog closed is shown and loses the focus.
//
// An overlay is known by the ref its content takes (`useOverlayRef`). It also keeps toasts clear of it: a modal one
// (dialog, sheet, drawer) of its content while drawn, a menu or a popover of its place while open (`./toast-clear.ts`).

import { useMemo, type Ref, type RefCallback } from "react";

import { keepMenuClear, keepToastClear } from "./toast-clear";

/** An overlay's kind: a dialog (a question, a sheet), a menu (a dropdown, a menu bar's, an action sheet), a drawer (a
 *  sheet a finger drags), a popover (controls beside their trigger). */
export type OverlayKind = "dialog" | "menu" | "drawer" | "popover";

/** An overlay open, its content's element, and when it opened (a count: the order the overlays opened in). */
export interface OpenOverlay {
  kind: OverlayKind;
  el: Element;
  at: number;
}

const open: OpenOverlay[] = [];
/** The overlays opened so far. */
let opened = 0;
const listeners = new Set<() => void>();

function told(): void {
  for (const f of listeners) f();
}

function add(o: OpenOverlay): void {
  open.push(o);
  told();
}

/** When an overlay was last gone (`performance.now()`), or never. */
let gone = -Infinity;

function remove(o: OpenOverlay): void {
  const i = open.indexOf(o);
  if (i < 0) return;
  open.splice(i, 1);
  gone = typeof performance === "undefined" ? Date.now() : performance.now();
  told();
}

/** Whether an overlay was gone within the last `ms`: the focus coming back to its opener then is no one's choice. */
export function goneWithin(ms: number): boolean {
  const now = typeof performance === "undefined" ? Date.now() : performance.now();
  return now - gone < ms;
}

/** Whether `el` stands behind or beside an open overlay (in none of them): a tooltip there would stand over it. */
export function behindOverlay(el: Element | null): boolean {
  return el !== null && open.some((o) => !o.el.contains(el));
}

/** The overlays open now, the first opened first. */
export function openOverlays(): readonly OpenOverlay[] {
  return open;
}

/** Whether an overlay is open (`except`: of these kinds none counts). */
export function overlayOpen(except: readonly OverlayKind[] = []): boolean {
  return open.some((o) => !except.includes(o.kind));
}

/** Whether `el` stands in an open overlay (its content, or anything in it) — of these kinds, where `kinds` is given. */
export function inOverlay(el: Element | null, kinds?: readonly OverlayKind[]): boolean {
  return el !== null && open.some((o) => (kinds === undefined || kinds.includes(o.kind)) && o.el.contains(el));
}

/** Tells `f` each time an overlay opens or is gone; answers its removal. */
export function onOverlays(f: () => void): () => void {
  listeners.add(f);
  return () => {
    listeners.delete(f);
  };
}

/** Whether a field has the keyboard: a text field, a text area, a list, an editable region. */
export function fieldHasKeyboard(doc: Document = document): boolean {
  const at = doc.activeElement;
  if (at === null) return false;
  if (at instanceof HTMLElement && at.isContentEditable) return true;
  return at.matches('input:not([type="checkbox"], [type="radio"], [type="range"]), textarea, select');
}

/** Whether the page is busy with something a layout change would pull away: an overlay open, or a field with the
 *  keyboard. */
export function pageBusy(doc: Document = document): boolean {
  return overlayOpen() || fieldHasKeyboard(doc);
}

function give<T>(ref: Ref<T> | undefined, el: T | null): (() => void) | undefined {
  if (ref === undefined || ref === null) return undefined;
  if (typeof ref === "function") {
    const cleanup = ref(el);
    return typeof cleanup === "function" ? cleanup : () => ref(null);
  }
  ref.current = el;
  return () => {
    ref.current = null;
  };
}

/** The kinds that stand beside their title, in an element that puts them there. */
const BESIDE: readonly OverlayKind[] = ["menu", "popover"];

/** An overlay content's ref, and whether an overlay has opened since this one last closed (including this content
 *  opened again; false before it ever closed), or, while this one is still drawn, over it. */
export type OverlayRef<T extends Element> = RefCallback<T> & {
  openedSinceClose: () => boolean;
  openedOver: () => boolean;
};

/** The ref an overlay's content takes: the overlay is open from its element's drawing until its removal; `forwarded`,
 *  the content's own ref, gets the element too. */
export function overlayRef<T extends Element>(kind: OverlayKind, forwarded?: Ref<T>): OverlayRef<T> {
  let mine: OpenOverlay | null = null;
  let theirs: (() => void) | undefined;
  let clear: (() => void) | undefined;
  // when the opening that closed last had opened (its focus back runs after it is gone)
  let closed = Infinity;
  const gone = () => {
    if (mine !== null) {
      remove(mine);
      closed = mine.at;
    }
    mine = null;
    clear?.();
    clear = undefined;
    theirs?.();
    theirs = undefined;
  };
  const ref: RefCallback<T> = (el) => {
    gone();
    if (el === null) return;
    mine = { kind, el, at: ++opened };
    add(mine);
    clear = BESIDE.includes(kind) ? keepMenuClear(el) : keepToastClear(el);
    theirs = give(forwarded, el);
    return gone;
  };
  return Object.assign(ref, {
    openedSinceClose: () => open.some((o) => o.at > closed),
    openedOver: () => open.some((o) => o !== mine && o.at > (mine?.at ?? closed)),
  });
}

/** `overlayRef` kept while `forwarded` is the same (one registration for the content's life). */
export function useOverlayRef<T extends Element>(kind: OverlayKind, forwarded?: Ref<T>): OverlayRef<T> {
  return useMemo(() => overlayRef(kind, forwarded), [kind, forwarded]);
}

/** A closing overlay's focus return (`onCloseAutoFocus`: the caller's `theirs`, else Radix's to its trigger), skipped
 *  where an overlay has opened since, which keeps the keyboard. */
export function closeFocus(e: Event, own: OverlayRef<Element>, theirs?: (e: Event) => void): void {
  if (own.openedSinceClose()) {
    e.preventDefault();
    return;
  }
  theirs?.(e);
}

// SPDX-License-Identifier: MPL-2.0
// The modals a toast keeps clear of: an open dialog or sheet registers its content here from when it is drawn until it
// is gone (`useToastClear`; the element carries `data-toast-clear` meanwhile). The toaster reads the boxes
// (`toastClearBoxes`) and hears when they change (`onToastClear`), so a toast never stands over an open modal
// (`./components/sonner.tsx`): as one comes and goes, as it grows with what it shows (a picture that arrives after it
// opened), and where it came to rest after moving in.

import { useCallback, type RefCallback } from "react";

/** A box of the window, CSS pixels. */
export interface ClearBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

const held = new Set<Element>();
const listeners = new Set<() => void>();
let version = 0;

function told(): void {
  version++;
  for (const f of [...listeners]) f();
}

function boxOf(el: Element): ClearBox {
  const r = el.getBoundingClientRect();
  return { left: r.left, top: r.top, width: r.width, height: r.height };
}

/** Calls `told` whenever the element's box is another than it was, as it changes size or ends a move; returns its end. */
function watchBox(el: Element): () => void {
  let was = boxOf(el);
  const look = () => {
    const now = boxOf(el);
    const same = now.left === was.left && now.top === was.top && now.width === was.width && now.height === was.height;
    was = now;
    if (!same) told();
  };
  const rested = (e: Event) => {
    if (e.target === el) look();
  };
  const sizes = typeof ResizeObserver === "function" ? new ResizeObserver(look) : undefined;
  sizes?.observe(el, { box: "border-box" });
  el.addEventListener("animationend", rested);
  el.addEventListener("transitionend", rested);
  return () => {
    sizes?.disconnect();
    el.removeEventListener("animationend", rested);
    el.removeEventListener("transitionend", rested);
  };
}

/** Keeps toasts clear of an element (an open modal's content) until the release it returns is called. */
export function keepToastClear(el: Element): () => void {
  let unwatch: (() => void) | undefined;
  if (!held.has(el)) {
    held.add(el);
    el.setAttribute("data-toast-clear", "");
    unwatch = watchBox(el);
    told();
  }
  return () => {
    unwatch?.();
    unwatch = undefined;
    if (!held.delete(el)) return;
    el.removeAttribute("data-toast-clear");
    told();
  };
}

/** The boxes toasts keep clear of, as they stand now. */
export function toastClearBoxes(): ClearBox[] {
  return [...held].map(boxOf);
}

/** A count that changes whenever what toasts keep clear of does (`useSyncExternalStore`'s snapshot). */
export function toastClearVersion(): number {
  return version;
}

/** Called whenever what toasts keep clear of changes; returns its removal. */
export function onToastClear(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** A ref for a modal's content: toasts keep clear of it while it is drawn. */
export function useToastClear<T extends Element>(): RefCallback<T> {
  return useCallback((el: T | null) => (el === null ? undefined : keepToastClear(el)), []);
}

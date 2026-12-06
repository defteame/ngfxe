// SPDX-License-Identifier: MPL-2.0
// The modals a toast keeps clear of: an open dialog or sheet registers its content here from when it is drawn until it
// is gone (`useToastClear`; the element carries `data-toast-clear` meanwhile). The toaster reads the boxes
// (`toastClearBoxes`) and hears when they change (`onToastClear`), so a toast never stands over an open modal
// (`./components/sonner.tsx`).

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

/** Keeps toasts clear of an element (an open modal's content) until the release it returns is called. */
export function keepToastClear(el: Element): () => void {
  if (!held.has(el)) {
    held.add(el);
    el.setAttribute("data-toast-clear", "");
    told();
  }
  return () => {
    if (!held.delete(el)) return;
    el.removeAttribute("data-toast-clear");
    told();
  };
}

/** The boxes toasts keep clear of, as they stand now. */
export function toastClearBoxes(): ClearBox[] {
  return [...held].map((e) => {
    const r = e.getBoundingClientRect();
    return { left: r.left, top: r.top, width: r.width, height: r.height };
  });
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

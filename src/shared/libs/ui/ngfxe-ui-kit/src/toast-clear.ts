// SPDX-License-Identifier: MPL-2.0
// The overlays a toast keeps clear of: an open dialog or sheet registers its content here from when it is drawn until it
// is gone (`keepToastClear`; the element carries `data-toast-clear` meanwhile), an open menu or popover the place it
// stands in, until it starts to close (`keepMenuClear`). The toaster reads the boxes (`toastClearBoxes`) and hears when
// they change (`onToastClear`), so a toast never stands over an open overlay (`./components/sonner.tsx`): as one comes
// and goes, as it grows with what it shows (a picture that arrives after it opened), and where it came to rest after
// moving in.

import { useCallback, type RefCallback } from "react";

import { boxOf } from "./frame";

/** A box on the page, CSS pixels. */
export interface ClearBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** What is held: the elements marked, each with another that counts while it is (a menu's title). */
const held = new Map<Element, () => Element | null>();
const listeners = new Set<() => void>();
let version = 0;

function told(): void {
  version++;
  for (const f of [...listeners]) f();
}

function clearBox(el: Element): ClearBox {
  const { left, top, width, height } = boxOf(el);
  return { left, top, width, height };
}

/** Calls `told` whenever the element's box is another than it was, as it changes size, ends a move or is put elsewhere
 *  (its `style`: a menu's place); returns its end. A size is told from the next frame, never in its observer's
 *  delivery: a listener's component draws at once (`useSyncExternalStore`), and with it whatever else waits to be
 *  drawn, such as a page's bar giving way to a narrower window. That may resize the element within the delivery: the
 *  browser's "ResizeObserver loop" error. */
function watchBox(el: Element): () => void {
  let was = clearBox(el);
  const look = () => {
    const now = clearBox(el);
    const same = now.left === was.left && now.top === was.top && now.width === was.width && now.height === was.height;
    was = now;
    if (!same) told();
  };
  const rested = (e: Event) => {
    if (e.target === el) look();
  };
  let frame: number | null = null;
  const sized = () => {
    frame ??= requestAnimationFrame(() => {
      frame = null;
      look();
    });
  };
  const sizes = typeof ResizeObserver === "function" ? new ResizeObserver(sized) : undefined;
  sizes?.observe(el, { box: "border-box" });
  const put = new MutationObserver(look);
  put.observe(el, { attributes: true, attributeFilter: ["style"] });
  el.addEventListener("animationend", rested);
  el.addEventListener("transitionend", rested);
  return () => {
    if (frame !== null) cancelAnimationFrame(frame);
    sizes?.disconnect();
    put.disconnect();
    el.removeEventListener("animationend", rested);
    el.removeEventListener("transitionend", rested);
  };
}

/** Keeps toasts clear of an element (an open modal's content), and of the one `beside` finds, until the release it
 *  returns is called. */
export function keepToastClear(el: Element, beside: () => Element | null = () => null): () => void {
  let unwatch: (() => void) | undefined;
  if (!held.has(el)) {
    held.set(el, beside);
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

/** Whether a menu or a popover is on its way out (Radix's mark, Base UI's). */
const closing = (el: Element) => el.matches('[data-state="closed"], [data-closed], [data-ending-style]');

/** Keeps toasts clear of an open menu or popover until it starts to close or the release this returns is called, so a
 *  notice a row says stands where it would without the menu. Its box is that of the element that puts it beside its
 *  title (its parent): where it will rest from the moment it is put there, whatever its content does as it comes in, so
 *  a toast steps aside once. Its title counts too (a menu is named by it): the pointer is on it, and a toast stepping
 *  aside must not come under it. */
export function keepMenuClear(el: Element): () => void {
  const title = () => {
    const id = el.getAttribute("aria-labelledby");
    return id === null ? null : el.ownerDocument.getElementById(id);
  };
  let release: (() => void) | undefined = closing(el) ? undefined : keepToastClear(el.parentElement ?? el, title);
  const ends = new MutationObserver(() => {
    if (!closing(el)) return;
    release?.();
    release = undefined;
  });
  ends.observe(el, { attributes: true, attributeFilter: ["data-state", "data-closed", "data-ending-style"] });
  return () => {
    ends.disconnect();
    release?.();
    release = undefined;
  };
}

/** The boxes toasts keep clear of, as they stand now. */
export function toastClearBoxes(): ClearBox[] {
  return [...held].flatMap(([el, beside]) => {
    const other = beside();
    return other === null ? [clearBox(el)] : [clearBox(el), clearBox(other)];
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

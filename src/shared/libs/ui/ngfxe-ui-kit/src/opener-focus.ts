// SPDX-License-Identifier: MPL-2.0
// Gives the keyboard back to whoever opened a dialog with no trigger: one a page's state opens, a command palette.
// Radix gives the keyboard back only to a trigger, so such a dialog's close would leave the keyboard on the page's body
// and send a person who opened it from a row's button to the page's top. The element that had the keyboard as the
// dialog opened is focused again as it closes (scrolled into view if needed, as a Tab would), if it is still on the
// page; where it went with what the dialog did (a row's button gone with its image, the page moved on) the keyboard is
// left where the page puts it. A question over another window never leaves it outside that window: where its opener can't
// take it (gone, or off while the answer is carried out), the window itself has it.
//
// A dialog a menu's row opened goes back to the menu's button, since the row is gone with its menu (the menu is named
// by its button: `aria-labelledby`; a menu in a sheet, a phone-shaped window's, is named by its own title, and its
// button is the one that controls the sheet: `aria-controls`); where that button is gone too, to the first control of
// its card (the list item it stood in). A menu whose page gives the keyboard elsewhere as it closes (a bar's menu
// pressed with the pointer: back to what had it) says so with `useMenuGives`, and a window its row opened gives it back
// the same way.
//
// A page with a part that takes the keyboard's keys (a running phone) says with `usePointerBack` that a dialog opened
// with a pointer gives the keyboard there, whatever closes it; one opened with a key still gives it to its opener.

import { useCallback, useEffect, useLayoutEffect, useRef } from "react";

import { pointerLast } from "./open-focus";
import { openOverlays } from "./overlay";

/** The element that last took the keyboard: a menu's row, gone with its menu by the time a dialog opens where the menu
 *  closes at once (no closing motion). */
let last: Element | null = null;
let watching = false;

function watch(doc: Document): void {
  if (watching) return;
  watching = true;
  doc.addEventListener(
    "focusin",
    (e) => {
      if (e.target instanceof Element) last = e.target;
    },
    true,
  );
}

/** A menu's button: the one naming it (`aria-labelledby`), else the one that controls it or the sheet it stands in
 *  (`aria-controls`: a sheet's menu is named by the sheet's title). */
function buttonOf(menu: Element): Element | null {
  const doc = menu.ownerDocument;
  const by = menu.getAttribute("aria-labelledby");
  if (by !== null) return doc.getElementById(by);
  for (const id of [menu.id, menu.closest('[role="dialog"]')?.id ?? ""]) {
    if (id === "") continue;
    const button = doc.querySelector(`[aria-controls="${id.replace(/["\\]/g, "\\$&")}"]`);
    if (button !== null) return button;
  }
  return null;
}

/** Where a page gives the keyboard as its menu closes (the menu's `onCloseAutoFocus`), if it says. */
type Gives = { readonly current: ((e: Event) => void) | undefined };

/** Each menu's, by its element: read after the menu is gone, as a window its row opened closes. */
const gives = new WeakMap<Element, Gives>();

/** Keeps `theirs`, a menu's `onCloseAutoFocus`, for the windows its rows open; the answer takes the menu's element. */
export function useMenuGives(theirs: ((e: Event) => void) | undefined): (menu: Element | null) => void {
  const latest = useRef(theirs);
  useLayoutEffect(() => {
    latest.current = theirs;
  });
  return useCallback((menu: Element | null) => {
    if (menu !== null) gives.set(menu, latest);
  }, []);
}

/** The control that stands for `el` once its menu is gone: a menu's row stands for the menu's button (outward through
 *  submenus), with where that menu gives the keyboard; anything else for itself. */
function standIn(el: Element): { control: HTMLElement; gives: Gives | undefined } | null {
  let at = el;
  let by: Gives | undefined;
  for (let menu = at.closest('[role="menu"]'); menu !== null; menu = at.closest('[role="menu"]')) {
    const button = buttonOf(menu);
    if (button === null || menu.contains(button)) return null;
    by = gives.get(menu);
    at = button;
  }
  return at instanceof HTMLElement ? { control: at, gives: by } : null;
}

/** Takes the keyboard as a dialog that a pointer opened from `from` closes (null: gone, or never known); false: it goes
 *  back to `from`. */
type PointerBack = (from: HTMLElement | null) => boolean;

let pointerBack: PointerBack | null = null;

/** Has `take` asked first as each dialog that a pointer opened closes, while the page that calls this is shown. */
export function usePointerBack(take: PointerBack): void {
  useEffect(() => {
    pointerBack = take;
    return () => {
      if (pointerBack === take) pointerBack = null;
    };
  }, [take]);
}

const CONTROLS =
  'button:not(:disabled), a[href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

/** The window still open once the one over it is gone: a dialog, a sheet or a drawer that isn't itself closing. */
function windowUnder(): HTMLElement | null {
  const el = openOverlays().findLast((o) => o.kind === "dialog" || o.kind === "drawer")?.el;
  return el instanceof HTMLElement && !el.matches('[data-state="closed"], [data-closed]') ? el : null;
}

/** A dialog's `onCloseAutoFocus`, given `open`. Read as it opens, before the dialog's own focus moves into it (Radix's,
 *  in an effect after this layout effect). */
export function useOpenerFocus(open: boolean): (e: Event) => void {
  const opener = useRef<ReturnType<typeof standIn>>(null);
  const card = useRef<Element | null>(null);
  const byPointer = useRef(false);
  useEffect(() => {
    watch(document);
  }, []);
  useLayoutEffect(() => {
    if (!open) return;
    const a = document.activeElement;
    // the keyboard on the body: a row gone with its menu, if that is where it was
    const from = a instanceof HTMLElement && a !== document.body ? a : last?.isConnected === false ? last : null;
    opener.current = from === null ? null : standIn(from);
    card.current = opener.current?.control.closest("li") ?? null;
    byPointer.current = pointerLast();
  }, [open]);
  return (e) => {
    const o = opener.current;
    const c = card.current;
    opener.current = null;
    card.current = null;
    const to = o?.control.isConnected ? o.control : c?.isConnected ? c.querySelector<HTMLElement>(CONTROLS) : null;
    const under = windowUnder();
    if (under !== null) {
      e.preventDefault();
      if (under.contains(to)) to?.focus();
      if (!under.contains(document.activeElement)) under.focus({ preventScroll: true });
      return;
    }
    if (o?.control.isConnected && o.gives?.current !== undefined) {
      // the menu's own say first
      const asked = new Event("closeAutoFocus", { cancelable: true });
      o.gives.current(asked);
      if (asked.defaultPrevented) {
        e.preventDefault();
        return;
      }
    }
    if (byPointer.current && pointerBack?.(o?.control.isConnected ? o.control : null) === true) {
      e.preventDefault();
      return;
    }
    if (!to) return;
    e.preventDefault();
    to.focus();
  };
}

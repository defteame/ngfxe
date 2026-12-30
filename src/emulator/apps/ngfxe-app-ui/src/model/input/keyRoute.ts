// SPDX-License-Identifier: MPL-2.0
// Where a PC key goes. The page's listeners read `KeyboardEvent.code` and `.repeat` and hand every edge to the core,
// which applies the key map and the window's shortcuts (`ngfxe_app_model::tap`); the page decides only whether the
// phone may take a key-down, by where the focus is:
// - phone: nothing in particular (the page's body, the phone's stage): the key goes to the phone and the shortcuts,
//   with `preventDefault()` for every mapped key so Enter, the arrows or F1 do not also act on the browser;
// - shortcuts: a control (a button, a menu title, a checkbox): only the shortcuts are asked, so Tab, Enter and Space
//   keep working the control without a mouse;
// - none: a text field, an open menu or a dialog: the key is theirs.
//
// A key-up always goes to the core (it drops an up it holds no press for), as does every modifier edge. A held key is
// one press: the repeat flag travels with it and the core drops the repeat.

import { inDesktop } from "../../core/env";

type KeyRoute = "phone" | "shortcuts" | "none";

const NOT_TEXT = new Set(["checkbox", "radio", "button", "submit", "reset", "range", "color", "file", "image"]);

/** Whether an element takes typed text (a text field or area, a list box, an editable region). */
export function isTextEntry(el: Element | null): boolean {
  if (!el) return false;
  if (el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement) return true;
  if (el instanceof HTMLInputElement) return !NOT_TEXT.has(el.type);
  return el instanceof HTMLElement && el.isContentEditable;
}

/** Parts of the page that own keys when focused: an open menu, a dialog. */
const OWNS_KEYS = '[role="menu"], [role="dialog"], [role="alertdialog"], [role="listbox"]';

/** The phone's stage: keys pressed while it (or anything in it) has focus go to the phone. */
export const STAGE = "[data-phone-keys]";

/** One of the phone's keys with the focus itself, and the keys that work it as they work a button. */
const KEY = `${STAGE} [data-key]`;
const WORKS = new Set(["Tab", "Enter", "NumpadEnter", "Space"]);

/** A full screen that Escape leaves, though the phone has an Esc of its own: the page's own, in a browser that has none.
 *  A browser's and the desktop app's are left by an Escape held (`../../features/phone/immersive.ts`), so one that the
 *  page is given there is the phone's. */
const LEFT_BY_ESCAPE = '[data-escape="leaves"]';

/** Where a key-down goes with the focus at `active`; `code`: the key, which goes by the place alone without it. */
export function routeFor(
  active: Element | null,
  doc: Document = document,
  code?: string,
  desktop: boolean = inDesktop(),
): KeyRoute {
  if (code !== undefined && WORKS.has(code) && active?.matches(KEY) === true) return "shortcuts";
  if (
    code === "Escape" &&
    !desktop &&
    doc.fullscreenElement == null &&
    !isTextEntry(active) &&
    doc.querySelector(LEFT_BY_ESCAPE) !== null &&
    !active?.closest(OWNS_KEYS)
  )
    return "shortcuts";
  if (isTextEntry(active)) return "none";
  if (!active || active === doc.body || active === doc.documentElement) return "phone";
  if (active.closest(OWNS_KEYS)) return "none";
  if (active.closest(STAGE)) return "phone";
  return "shortcuts";
}

/** The modifier keys (each side), whose every edge the core follows. */
export function isModifier(code: string): boolean {
  return /^(Shift|Control|Alt|Meta)(Left|Right)$/.test(code);
}

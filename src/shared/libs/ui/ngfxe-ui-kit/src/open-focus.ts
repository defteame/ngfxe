// SPDX-License-Identifier: MPL-2.0
// A dialog's or a sheet's focus as it opens, by what opened it. Opened by the keyboard, its first control takes the
// focus with its ring, as the platform's dialogs do. Opened by a pointer (a click, a tap), its first control takes the
// focus only where it is a text field, which shows its ring under a pointer too and is there to be typed in; any other
// first control (a select, a switch, a button) would show the keyboard's ring a press never asked for, so the dialog
// itself takes the focus instead, ringless, and the keyboard's first Tab reaches that control (`docs/architecture/ui.md`,
// Focus: "every other control under the keyboard alone").

import { pageTurned } from "./frame";

/** What last moved the page: a key (not a lone modifier), or a pointer's press or a mouse's or pen's move; also on
 *  the page's root as `data-input`, for a ring the keyboard alone asks for: a menu's or the palette's row the pointer
 *  moved to takes the highlight alone (Radix and cmdk move the focus with the pointer, and the browser then draws its
 *  ring), the keyboard's arrows bring the ring back. */
let last: "keyboard" | "pointer" = "keyboard";
let watching = false;

function watch(doc: Document): void {
  if (watching) return;
  watching = true;
  const set = (by: "keyboard" | "pointer") => {
    last = by;
    if (doc.documentElement.dataset.input !== by) doc.documentElement.dataset.input = by;
  };
  doc.addEventListener(
    "keydown",
    (e) => {
      if (!["Shift", "Control", "Alt", "Meta"].includes(e.key)) set("keyboard");
    },
    true,
  );
  // on the window: a press outside an open sheet or menu is swallowed there (`./outsidePress.ts`), and is a press
  (doc.defaultView ?? doc).addEventListener(
    "pointerdown",
    () => {
      set("pointer");
    },
    true,
  );
  // a mouse's or a pen's move (a finger's is a press first); one that moves at all, never a layout's shift under it
  doc.addEventListener(
    "pointermove",
    (e) => {
      if (e.pointerType !== "touch" && (e.movementX !== 0 || e.movementY !== 0)) set("pointer");
    },
    true,
  );
}

if (typeof document !== "undefined") watch(document);

/** Whether the last thing that moved the page was a pointer's press. */
export function pointerLast(): boolean {
  return last === "pointer";
}

/** The first control the keyboard reaches in `box`, as a dialog's opening focus picks it. */
function firstControl(box: Element): HTMLElement | null {
  const all = box.querySelectorAll<HTMLElement>(
    'input:not([type="hidden"]), select, textarea, button, a[href], [tabindex]:not([tabindex="-1"])',
  );
  for (const el of all) {
    if (el.matches(":disabled") || el.closest("[inert], [hidden]")) continue;
    return el;
  }
  return null;
}

/** A text field: one that shows its ring under a pointer too. */
function textField(el: Element): boolean {
  if (el instanceof HTMLTextAreaElement) return true;
  if (!(el instanceof HTMLInputElement)) return false;
  return !["checkbox", "radio", "range", "button", "submit", "reset", "file", "color", "image"].includes(el.type);
}

/** A dialog's or a sheet's `onOpenAutoFocus`: `theirs` first (a page's own choice); then, opened by a pointer onto a
 *  first control that is no text field, the dialog's own element (`box`) takes the focus in its place. */
export function openFocus(e: Event, box: HTMLElement | null, theirs?: (e: Event) => void): void {
  // on a page turned on its side a field's keyboard would stand the page up again: not before its field is tapped
  if (box !== null && pageTurned()) {
    e.preventDefault();
    box.focus({ preventScroll: true });
    return;
  }
  theirs?.(e);
  if (e.defaultPrevented || box === null || !pointerLast()) return;
  const first = firstControl(box);
  if (first === null || textField(first)) return;
  e.preventDefault();
  box.focus({ preventScroll: true });
}

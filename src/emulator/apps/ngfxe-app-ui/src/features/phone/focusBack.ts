// SPDX-License-Identifier: MPL-2.0
// Where the keyboard goes as a window of the running phone closes: to the phone, whose keys come next; or, where the
// menu's sheet stands over the phone, to what opened the window there.

import { sectionOver } from "./menu/menuFocus";

/** What has the keyboard back after a window it opened, by whatever hand: a row of a list the arrow keys walk, the
 *  browser of the phone's files, and a control in another window, which is still open. */
const HAS_IT_BACK = '[data-row], [data-files], [role="dialog"], [role="alertdialog"]';

/** `from`: what had the keyboard as the window opened. */
export function focusBack(from: Element | null, doc: Document = document): void {
  const over = sectionOver(doc);
  const to =
    over === null
      ? doc.querySelector<HTMLElement>("[data-phone-keys]")
      : from instanceof HTMLElement && over.contains(from)
        ? from
        : over;
  to?.focus({ preventScroll: true });
}

/** The keyboard as a window that a pointer opened from `from` closes over the running phone, any of the page's (the
 *  kit's `usePointerBack`): to the phone, but for what has it back; whether it went. */
export function pointerBack(from: Element | null): boolean {
  if (from !== null && from.closest(HAS_IT_BACK) !== null) return false;
  focusBack(from);
  return true;
}

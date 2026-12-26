// SPDX-License-Identifier: MPL-2.0
// Where the keyboard goes as a window of the running phone closes: to the phone, whose keys come next; or, where the
// menu's sheet stands over the phone, to what opened the window there.

import { sectionOver } from "./menu/menuFocus";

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

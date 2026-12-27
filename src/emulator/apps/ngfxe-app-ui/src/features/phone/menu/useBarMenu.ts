// SPDX-License-Identifier: MPL-2.0
// Where the keyboard goes as a menu of the phone's bars closes, one rule for the desktop's menu bar, a tablet's menus,
// Settings, and the stage's View and size: a menu opened with the pointer gives it back to the phone, whose keys come next; one opened from the
// keyboard, to its button (the kit's own way). A row that asked for a side menu section leaves it there, and a window
// a row opened gives it back the same way as it closes (the kit's `useMenuGives`), but for the phone's own windows (a
// call, a message), which always leave it on the phone. A bar's menus share one: the mouse
// opens one at its title's press, and the next by moving to its title.

import { useMemo, useRef, type KeyboardEvent } from "react";

import { usePhoneUi } from "../PhoneUi";

/** Escape on a bar's own closed button, which gives the keyboard back to the phone: not in its open menu, which takes
 *  the key itself (React brings the bar its events too, though the menu stands elsewhere on the page). */
export function closedEscape(e: KeyboardEvent<HTMLElement>): boolean {
  const on = e.target as HTMLElement;
  return e.key === "Escape" && e.currentTarget.contains(on) && on.getAttribute("aria-expanded") !== "true";
}

/** `button`: what each menu's button takes; `onCloseAutoFocus`: its menu's. */
export interface BarMenu {
  button: { onPointerDown: () => void; onKeyDown: () => void };
  onCloseAutoFocus: (e: Event) => void;
}

export function useBarMenu(): BarMenu {
  const ui = usePhoneUi();
  const byPointer = useRef(false);
  return useMemo(
    () => ({
      button: {
        onPointerDown: () => {
          byPointer.current = true;
        },
        onKeyDown: () => {
          byPointer.current = false;
        },
      },
      onCloseAutoFocus: (e) => {
        // a row asked for a side menu section: the keyboard is there, and stays
        if (document.activeElement?.closest("[data-menu]")) {
          e.preventDefault();
          return;
        }
        if (!byPointer.current) return;
        e.preventDefault();
        ui.focusStage();
      },
    }),
    [ui],
  );
}

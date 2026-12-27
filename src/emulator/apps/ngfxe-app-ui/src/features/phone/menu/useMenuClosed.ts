// SPDX-License-Identifier: MPL-2.0
// Where the keyboard goes as the menu's drawer or sheet closes: to the phone, whose keys come next. Only where a key
// opened it at a button of the page (the rail's, the top bar's, the phone's controls') and a key closed it does it go
// back to that button, so that someone without a pointer keeps their place; not where it closed for what comes to the
// phone (the store's `showPhone`), which is answered there. The docked panel's buttons stay on the page and keep to the
// same rule themselves (`./MenuRail.tsx`).

import { useCallback, useEffect, useRef } from "react";

import { pointerLast } from "@ngfxe/ui-kit/open-focus";
import { useAppStore } from "../../../store/context";

/** The buttons of the page that open the menu. */
const OPENERS = "button[data-section], button[data-menu-toggle]";

/** Called as the menu's drawer or sheet has closed; `focusStage`: the keyboard to the phone. */
export function useMenuClosed(focusStage: () => void): () => void {
  const store = useAppStore();
  const opener = useRef<HTMLElement | null>(null);
  useEffect(
    () =>
      store.subscribe((s, was) => {
        if (!s.menu.sheetOpen || was.menu.sheetOpen) return;
        opener.current = pointerLast() ? null : (document.activeElement?.closest<HTMLElement>(OPENERS) ?? null);
      }),
    [store],
  );
  return useCallback(() => {
    const to = pointerLast() || store.getState().menu.toPhone ? null : opener.current;
    opener.current = null;
    to?.focus({ preventScroll: true });
    // no such button, or it is gone or out of reach by now
    if (to === null || document.activeElement !== to) focusStage();
  }, [store, focusStage]);
}

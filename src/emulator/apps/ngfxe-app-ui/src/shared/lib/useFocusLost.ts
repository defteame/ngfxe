// SPDX-License-Identifier: MPL-2.0
// Which control lost the keyboard by going. A control that goes with what it does (a row that opens another list), or
// is off once it did it, leaves the keyboard on the page's body, and the next Tab begins at the page's top. The browser
// says nothing of it that a page could tell from a person's own leaving, so the box's owner asks as it is drawn, and
// gives the keyboard its next place.

import { useCallback, useLayoutEffect, useRef, type RefObject } from "react";

/** Whether the keyboard can stand on it. */
const usable = (el: Element) => el.isConnected && !el.matches(":disabled");

/** Asked in a layout effect: the control inside `box` that had the keyboard and is gone, or off, since; null where none
 *  is, or something else has the keyboard already. Told once. */
export function useFocusLost(box: RefObject<HTMLElement | null>): () => Element | null {
  const on = useRef<Element | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const into = (e: FocusEvent) => {
      on.current = e.target instanceof Element ? e.target : null;
    };
    const out = () => {
      const from = on.current;
      // once the page is drawn: a control still there was left by the person
      queueMicrotask(() => {
        if (from !== null && on.current === from && document.activeElement !== from && usable(from)) on.current = null;
      });
    };
    el.addEventListener("focusin", into);
    el.addEventListener("focusout", out);
    return () => {
      el.removeEventListener("focusin", into);
      el.removeEventListener("focusout", out);
    };
  }, [box]);
  return useCallback(() => {
    const from = on.current;
    if (from === null || usable(from)) return null;
    on.current = null;
    const at = document.activeElement;
    return at === null || at === document.body || at === from ? from : null;
  }, []);
}

// SPDX-License-Identifier: MPL-2.0
// Whether a development build's diagnostics mark stands in a bar's slot (`./DiagSlot.tsx`): the diagnostics collector
// fills the slot from outside the page's own code, at any time, so it is watched rather than asked.

import { useLayoutEffect, useState, type RefObject } from "react";

/** Whether the diagnostics slot in `bar` holds the mark: false until it does, and again once it is emptied. */
export function useDiagMarked(bar: RefObject<HTMLElement | null>): boolean {
  const [marked, setMarked] = useState(false);
  useLayoutEffect(() => {
    const slot = bar.current?.querySelector("[data-diag-slot]");
    if (!slot) return;
    const read = () => {
      setMarked(slot.childNodes.length > 0);
    };
    read();
    if (typeof MutationObserver !== "function") return;
    const watched = new MutationObserver(read);
    watched.observe(slot, { childList: true });
    return () => {
      watched.disconnect();
    };
  }, [bar]);
  return marked;
}

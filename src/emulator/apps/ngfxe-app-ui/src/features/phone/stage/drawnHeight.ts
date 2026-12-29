// SPDX-License-Identifier: MPL-2.0
// An element's height as drawn, for what makes room for it.

import { useLayoutEffect, useState, type RefObject } from "react";

/** An element's height as drawn while `on` (0 while off), kept current as it changes; `key` names the element drawn
 *  where the ref may hold another. */
export function useDrawnHeight(el: RefObject<HTMLElement | null>, on: boolean, key: unknown = null): number {
  const [h, setH] = useState(0);
  useLayoutEffect(() => {
    const e = el.current;
    if (!on || e === null) return;
    const update = () => {
      setH(e.offsetHeight);
    };
    update();
    // what it holds coming and going, and its size changing
    const held = new MutationObserver(update);
    held.observe(e, { childList: true, subtree: true });
    const watch = typeof ResizeObserver === "function" ? new ResizeObserver(update) : null;
    watch?.observe(e);
    return () => {
      held.disconnect();
      watch?.disconnect();
    };
  }, [el, on, key]);
  return on ? h : 0;
}

// SPDX-License-Identifier: MPL-2.0
// Whether an element is narrower than a width in rem: read before it is painted, and again as its width changes.

import { useLayoutEffect, useState, type RefObject } from "react";

import { boxOf } from "@ngfxe/ui-kit/frame";

/** Whether `box` is narrower than `rem` rem; false until it has a width. */
export function useNarrow(box: RefObject<HTMLElement | null>, rem: number): boolean {
  const [narrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (el === null) return undefined;
    let last = -1;
    const measure = () => {
      const w = boxOf(el).width;
      // its height changes with what it decides: only a new width is read again
      if (w === last) return;
      last = w;
      const px = rem * (parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);
      setNarrow(w > 0 && w < px);
    };
    measure();
    if (typeof ResizeObserver !== "function") return undefined;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      ro.disconnect();
    };
  }, [box, rem]);
  return narrow;
}

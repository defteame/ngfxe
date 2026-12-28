// SPDX-License-Identifier: MPL-2.0
// Whether a control's own words are in sight: a bar's button or link shows its icon and word when wide, its icon alone
// when narrow (the word `sr-only`), and its tooltip names it only then (the kit's `Tip`, `off`). Read from the word's
// box, a pixel wide when `sr-only`, whenever its size changes.

import { useLayoutEffect, useState, type RefObject } from "react";

import { boxOf } from "@ngfxe/ui-kit/frame";

/** Whether `words`'s element is in sight: wider than an `sr-only` box's pixel. False until measured, and where nothing
 *  measures (no `ResizeObserver`: the tooltip stays). */
export function useWordsShown(words: RefObject<HTMLElement | null>): boolean {
  const [shown, setShown] = useState(false);
  useLayoutEffect(() => {
    const el = words.current;
    if (el === null || typeof ResizeObserver !== "function") return;
    const read = () => {
      setShown(boxOf(el).width > 1);
    };
    read();
    const sized = new ResizeObserver(read);
    sized.observe(el);
    return () => {
      sized.disconnect();
    };
  }, [words]);
  return shown;
}

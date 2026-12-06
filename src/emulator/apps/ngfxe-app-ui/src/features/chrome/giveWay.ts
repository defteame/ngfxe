// SPDX-License-Identifier: MPL-2.0
// How much of a bar gives way so nothing runs past its end, whatever the window and the bar holds (an environment's
// badges, a long word): its parts give way one at a time in its owner's order (each hidden from its level on) while the
// content is wider than the bar, and come back one at a time once the bar is as wide as the level before needed, never
// swinging between two levels. Read after each step, before it is drawn, and again whenever the bar or an item resizes
// (the window, a late font); the frame of that change shows the bar as it was, like the rest of the page.

import { useLayoutEffect, useRef, useState, type RefObject } from "react";

/** How far the content may pass the bar's box before a part gives way (CSS px): a rounding's, never a glyph's. */
const SLACK = 0.5;

/** The bar's items: its children, and the children of a child laid out by them (`display: contents`, a heading around
 *  the bar's name). */
function itemsOf(el: Element): Element[] {
  return [...el.children].flatMap((c) => (getComputedStyle(c).display === "contents" ? itemsOf(c) : [c]));
}

/** The level after one look at bar `el` at level `a`: one more where its content runs past its end (`needed` keeps what
 *  the content needed there), one less where its room is what the level before needed. */
function nextLevel(el: HTMLElement, a: number, needed: number[], most: number): number {
  const content = el.scrollWidth;
  const room = el.clientWidth;
  if (content > room + SLACK) {
    if (a >= most) return a;
    needed[a] = content;
    return a + 1;
  }
  return a > 0 && room + SLACK >= (needed[a - 1] ?? Number.POSITIVE_INFINITY) ? a - 1 : a;
}

/** The bar's level: how many of its parts give way, from 0 to `most`. */
export function useGiveWay(bar: RefObject<HTMLElement | null>, most: number): number {
  const [away, setAway] = useState(0);
  const level = useRef(0);
  // the content's width each level needed where it overran the bar
  const needed = useRef<number[]>([]);
  // looked at again after each step, before it is drawn (a part's going changes the content, not the box), and whenever
  // the bar or an item resizes
  useLayoutEffect(() => {
    const el = bar.current;
    if (el === null) return;
    const look = () => {
      const next = nextLevel(el, level.current, needed.current, most);
      if (next === level.current) return;
      level.current = next;
      setAway(next);
    };
    look();
    if (typeof ResizeObserver !== "function") return;
    const sized = new ResizeObserver(look);
    sized.observe(el);
    for (const item of itemsOf(el)) sized.observe(item);
    return () => {
      sized.disconnect();
    };
  }, [bar, most, away]);
  return away;
}

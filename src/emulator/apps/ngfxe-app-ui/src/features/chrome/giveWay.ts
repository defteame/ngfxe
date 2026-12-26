// SPDX-License-Identifier: MPL-2.0
// How much of a bar gives way so nothing runs past its end, whatever the window and the bar holds (an environment's
// badges, a long word): its parts give way one at a time in its owner's order, each hidden from its level on.
//
// The level is the bar's and the window's alone, never what came before: the least at which the content fits. A round
// finds it, from the whole bar on, one part less after each look and at most one look a part, all before it is drawn;
// a round never brings a part back, so it ends. A bar opened at a width and one brought there by its window hold the
// same parts.
//
// A round starts only where something else has changed the bar's width or an item's: at once as the window resizes, so
// a window dragged never draws the bar as it was; in the same drawing where its component says the bar holds other
// items (`holds`: tools that a phone's window has not); at the next animation frame where an item alone changed (a
// late font, a name), never inside the observer's delivery (`../phone/shell/useBarFit.ts` says why). A render that
// changes no width, such as a running phone's each time it reports, looks at nothing.
//
// The room is the bar's own box, which must not depend on the level: content past the bar's end that gave the page
// scrollbars would take 8 px of it, so its owner cuts it there (`./HomeBar.tsx`; the phone's shell never scrolls).
// Both are read with their fractions: a page a third of a pixel too wide scrolls as well.

import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import { flushSync } from "react-dom";

/** How far the content may pass the bar's end, px: less than a screen draws, more than a layout's own rounding (a 64th
 *  of a pixel an item). */
const SLACK = 0.2;

/** The bar's items: its children, and the children of a child laid out by them (`display: contents`, a heading around
 *  the bar's name). */
function itemsOf(el: Element): Element[] {
  return [...el.children].flatMap((c) => (getComputedStyle(c).display === "contents" ? itemsOf(c) : [c]));
}

/** How far the content of the bar `el` passes its end, px: 0 or less where it all fits. Its padding there is room too:
 *  a phone-sized window's bar needs it for its links. What an item reaches out of its box with, as a control's hit area
 *  does, would be cut there too: no box has it, only the bar's scroll width, in whole pixels. */
function past(el: HTMLElement): number {
  const boxes = Math.max(...itemsOf(el).map((i) => i.getBoundingClientRect().right));
  return Math.max(boxes - el.getBoundingClientRect().right, el.scrollWidth - el.clientWidth);
}

/** The bar as it is laid out: its width and each item's. */
function laidOut(el: HTMLElement): string {
  return [el, ...itemsOf(el)].map((e) => e.getBoundingClientRect().width.toFixed(2)).join(" ");
}

/** The last round, or the one that is on. */
interface Round {
  /** The bar as the round left it; null while it is on. */
  settled: string | null;
  /** The bar that asked for it: an item that answers a round by its own width asks for no second one. */
  asked: string | null;
}

/** The bar's level: how many of its parts give way, from 0 to `most`. `holds`: what else of its owner's state puts
 *  items into the bar or takes them out, never the level. */
export function useGiveWay(bar: RefObject<HTMLElement | null>, most: number, holds?: boolean): number {
  // an object, so that a round starts where the level is 0 already
  const [at, setAt] = useState({ away: 0 });
  const round = useRef<Round>({ settled: null, asked: null });
  const held = useRef(holds);
  useLayoutEffect(() => {
    const step = () => {
      const el = bar.current;
      if (el === null) return;
      if (held.current !== holds) {
        held.current = holds;
        const asked = laidOut(el);
        if (asked !== round.current.settled) {
          round.current = { settled: null, asked };
          setAt({ away: 0 });
          return;
        }
      }
      const now = round.current;
      if (now.settled !== null) return;
      if (at.away < most && past(el) > SLACK) setAt({ away: at.away + 1 });
      else now.settled = laidOut(el);
    };
    step();
  }, [bar, most, at, holds]);
  useLayoutEffect(() => {
    const el = bar.current;
    if (el === null) return;
    /** The bar where it is another than the last round's, else null. */
    const changed = () => {
      const { settled, asked } = round.current;
      const as = laidOut(el);
      return settled === null || as === settled || as === asked ? null : as;
    };
    const again = () => {
      const asked = changed();
      if (asked === null) return;
      round.current = { settled: null, asked };
      flushSync(() => {
        setAt({ away: 0 });
      });
    };
    let frame: number | null = null;
    const atNextFrame = () => {
      if (frame !== null || changed() === null) return;
      frame = requestAnimationFrame(() => {
        frame = null;
        again();
      });
    };
    window.addEventListener("resize", again);
    const sized = typeof ResizeObserver === "function" ? new ResizeObserver(atNextFrame) : null;
    for (const e of [el, ...itemsOf(el)]) sized?.observe(e);
    return () => {
      window.removeEventListener("resize", again);
      sized?.disconnect();
      if (frame !== null) cancelAnimationFrame(frame);
    };
  }, [bar]);
  return at.away;
}

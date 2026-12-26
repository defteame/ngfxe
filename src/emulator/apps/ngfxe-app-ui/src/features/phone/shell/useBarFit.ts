// SPDX-License-Identifier: MPL-2.0
// The status bar fitted to its room (`./DesktopStatusBar.tsx`). The table's shape for the window's width (`barShape`)
// is the most it holds; where that does not fit (the hint narrower than its 120 px floor, or an item past the bar's
// end) the next item in the table's order is dropped (`BAR_FIT`) and the bar measured again before the frame is drawn,
// until it fits or nothing is left: at most one pass per droppable item (`barDropsLeft`), never adding one back. Every
// meter counts as drawn (the gateway's words, LIVE, Not saved, a long cell name), at any density, pointer, zoom and
// font.
//
// The table's shape is tried again (a reset) only where what the bar holds or its room may have grown, never because of
// a drop of its own, so it never swings between two shapes:
// - `key`, the caller's: what the bar holds (shape, density, meters, the digit count of a growing figure, never the
//   figure itself);
// - one ResizeObserver, `sized`, on the bar itself, whose width no drop moves (never on a meter, which a drop resizes);
// - the page's fonts arriving (`loadingdone`);
// - one MutationObserver, `placed`, on the place of a development build's mark (`../../chrome/DiagSlot.tsx`).
//
// A reset from `placed` is drawn at once (`flushSync`). One from `sized` or the fonts waits for the next animation
// frame, never inside the observer's delivery: a synchronous draw there would also draw the updates a window resize
// leaves pending (the shell's menu, the stage's room), resizing the stage inside the bar's delivery: the browser's
// "ResizeObserver loop" error. The frame the bar resized in shows it as it was, like the rest of the page.

import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import { flushSync } from "react-dom";

import { barDropsLeft, barShapeLess, type BarShape } from "../../../shared/layout/shell";

/** How far past the hint's box its words, or past the bar's end its items, may go before an item is dropped (CSS px): a
 *  rounding's, never a glyph's. */
const SLACK = 0.5;

/** How far bar `bar` does not fit now, CSS px: the hint's floor past the hint's box, and the furthest item past the
 *  bar's end; 0 where it fits or nothing is laid out (a test's page). */
export function overOf(bar: HTMLElement | null): number {
  if (!bar) return 0;
  let over = 0;
  const hint = bar.querySelector<HTMLElement>(":scope > [data-hint]");
  const floor = hint?.querySelector<HTMLElement>("[data-hint-floor]");
  // the hint read out only (a narrow bar's) stands outside the flow: nothing of it is drawn
  if (hint && floor && getComputedStyle(hint).position !== "absolute")
    over += Math.max(0, floor.getBoundingClientRect().right - hint.getBoundingClientRect().right);
  const style = getComputedStyle(bar);
  const end =
    bar.getBoundingClientRect().right -
    (parseFloat(style.paddingRight) || 0) -
    (parseFloat(style.borderRightWidth) || 0);
  let furthest = -Infinity;
  for (const item of bar.children) {
    const s = getComputedStyle(item);
    if (s.position === "absolute" || s.position === "fixed" || s.display === "none") continue;
    furthest = Math.max(furthest, item.getBoundingClientRect().right);
  }
  if (furthest > -Infinity) over += Math.max(0, furthest - end);
  return over;
}

/** The watched elements' sizes now (`useBarFit`'s reset): the bar's. */
function sizesOf(els: readonly (Element | null)[]): string {
  return els
    .map((e) => {
      if (!e) return "";
      const r = e.getBoundingClientRect();
      return `${String(r.width)}x${String(r.height)}`;
    })
    .join("|");
}

interface Fit {
  /** What the fit was taken for (`key`). */
  key: string;
  drops: number;
  /** The resets so far, each a render of its own, measured again. */
  resets: number;
}

interface Watched {
  els: (Element | null)[];
  stop: () => void;
}

/** The status bar's shape fitted to its room: `table` the most it holds, `bar` the bar measured, `key` what it holds (a
 *  change is a reset). */
export function useBarFit(bar: RefObject<HTMLElement | null>, table: BarShape, key: string): BarShape {
  const most = barDropsLeft(table);
  const [fit, setFit] = useState<Fit>({ key, drops: 0, resets: 0 });
  if (fit.key !== key) setFit({ key, drops: 0, resets: fit.resets });
  const drops = fit.key === key ? Math.min(fit.drops, most) : 0;
  // after a commit that may change what the bar needs, before the frame is drawn: one more item dropped while the bar
  // does not fit, `most` passes at most, each a commit of its own
  const resets = fit.resets;
  useLayoutEffect(() => {
    const step = () => {
      if (drops < most && overOf(bar.current) > SLACK) setFit((f) => ({ ...f, drops: Math.min(f.drops + 1, most) }));
    };
    step();
  }, [bar, drops, most, key, resets]);
  // a reset from outside a render (`sized`, the fonts, `placed`): the table's shape tried again and fitted before the
  // frame is drawn; watched again where those elements change
  const watched = useRef<Watched | null>(null);
  useLayoutEffect(() => {
    const el = bar.current;
    const slot = el?.querySelector(":scope > [data-diag-slot]") ?? null;
    const els = [el, slot];
    if (watched.current?.els.every((e, i) => e === els[i]) === true) return;
    watched.current?.stop();
    watched.current = null;
    if (!el) return;
    const reset = () => {
      flushSync(() => {
        setFit((f) => ({ ...f, drops: 0, resets: f.resets + 1 }));
      });
    };
    // `sized`'s reset at the next frame, once however many deliveries ask before then
    let frame: number | null = null;
    const atNextFrame = () => {
      if (frame !== null) return;
      frame = requestAnimationFrame(() => {
        frame = null;
        reset();
      });
    };
    let seen = sizesOf([el]);
    const sized =
      typeof ResizeObserver === "function"
        ? new ResizeObserver(() => {
            const now = sizesOf([el]);
            if (now === seen) return;
            seen = now;
            atNextFrame();
          })
        : null;
    sized?.observe(el);
    const fonts = typeof document === "undefined" ? undefined : (document.fonts as FontFaceSet | undefined);
    fonts?.addEventListener("loadingdone", atNextFrame);
    const placed = slot ? new MutationObserver(reset) : null;
    if (slot) placed?.observe(slot, { childList: true });
    watched.current = {
      els,
      stop: () => {
        if (frame !== null) cancelAnimationFrame(frame);
        frame = null;
        sized?.disconnect();
        fonts?.removeEventListener("loadingdone", atNextFrame);
        placed?.disconnect();
      },
    };
  });
  useLayoutEffect(
    () => () => {
      watched.current?.stop();
      watched.current = null;
    },
    [],
  );
  return barShapeLess(table, drops);
}

// SPDX-License-Identifier: MPL-2.0
// A sheet dragged down by its head on a page that lies turned in the window (`../frame.ts`): the sheet's own library
// follows a finger in the window's directions, in which this drag goes sideways. Here it goes in the page's: the sheet
// follows it (`--page-drag`, in its transform), and a drag of a quarter of its height, or a flick, closes it. The rest
// of the sheet scrolls as it does on any page.

import { useEffect, useRef, type RefObject } from "react";

import { pointOf } from "../frame";

/** What a finger drags the sheet by. */
const HEAD = '[data-slot="drawer-handle"], [data-slot="panel-header"]';
/** How far a finger goes before it drags, not taps, CSS pixels. */
const SLOP = 6;
/** The share of the sheet's height, at most this many pixels, past which it closes; and a flick's speed, pixels a ms. */
const SHARE = 0.25;
const MOST = 110;
const FLICK = 0.45;

/** Follows a finger on the head of `sheet` while `on`; `close` closes it. */
export function useTurnedDrag(
  sheet: RefObject<HTMLElement | null>,
  open: boolean,
  on: boolean,
  close: () => void,
): void {
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  });
  useEffect(() => {
    if (!on || !open) return;
    let held: { id: number; y: number; dragged: boolean; at: number; was: number; speed: number } | null = null;
    const down = (e: PointerEvent) => {
      const head = e.target instanceof Element ? e.target.closest(HEAD) : null;
      if (held !== null || e.pointerType === "mouse" || head === null || sheet.current?.contains(head) !== true) return;
      const { y } = pointOf(e);
      held = { id: e.pointerId, y, dragged: false, at: e.timeStamp, was: y, speed: 0 };
    };
    const move = (e: PointerEvent) => {
      const el = sheet.current;
      if (held?.id !== e.pointerId || el === null) return;
      const { y } = pointOf(e);
      const by = y - held.y;
      if (!held.dragged && Math.abs(by) < SLOP) return;
      held.dragged = true;
      const ms = e.timeStamp - held.at;
      if (ms > 0) held.speed = (y - held.was) / ms;
      held.at = e.timeStamp;
      held.was = y;
      el.style.transitionDuration = "0ms";
      el.style.setProperty("--page-drag", `${String(Math.max(0, by))}px`);
    };
    const up = (e: PointerEvent) => {
      const el = sheet.current;
      if (held?.id !== e.pointerId) return;
      const { dragged, y, was, speed } = held;
      held = null;
      if (el === null || !dragged) return;
      // the tap of a button the drag began on is none
      const swallow = (c: MouseEvent) => {
        c.preventDefault();
        c.stopPropagation();
      };
      window.addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => {
        window.removeEventListener("click", swallow, { capture: true });
      }, 0);
      el.style.transitionDuration = "";
      if (e.type === "pointerup" && (was - y > Math.min(MOST, el.offsetHeight * SHARE) || speed > FLICK))
        latest.current();
      else el.style.removeProperty("--page-drag");
    };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", up, true);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("pointermove", move, true);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", up, true);
    };
  }, [sheet, open, on]);
}

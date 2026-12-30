// SPDX-License-Identifier: MPL-2.0
// A sheet dragged back to where it came from, where its own library does not do it as the page needs it. On a page that
// lies turned in the window (`../frame.ts`) the library follows a finger in the window's directions, in which the drag
// goes across; and it lets a panel at a side go only past its half, for which there is no room between the finger and
// the glass's edge. Here the drag goes in the page's directions: the sheet follows it (`--page-drag`, in its transform),
// and a drag of a quarter of it, or a flick, closes it. One at the foot is dragged by its head, as the rest scrolls that
// way; one at a side anywhere, as nothing in it scrolls across (`touch-action`, `./bottom-sheet.tsx`).

import { useEffect, useRef, type RefObject } from "react";

import { pointOf } from "../frame";

/** What a finger drags a sheet at the foot by, and what of one at a side has a drag of its own. */
const HEAD = '[data-slot="drawer-handle"], [data-slot="panel-header"]';
const OWN = 'input, textarea, select, [role="slider"], [contenteditable]';
/** How far a finger goes before it drags, not taps, CSS pixels. */
const SLOP = 6;
/** The share of the sheet's length that way, at most this many pixels, past which it closes; and a flick's speed, pixels a ms. */
const SHARE = 0.25;
const MOST = 110;
const FLICK = 0.45;

/** Follows a finger on `sheet`, which stands at that `side`, while `on`; `close` closes it. */
export function useSheetDrag(
  sheet: RefObject<HTMLElement | null>,
  open: boolean,
  on: boolean,
  side: "bottom" | "left" | "right",
  close: () => void,
): void {
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  });
  useEffect(() => {
    if (!on || !open) return;
    /** How far a pointer is on the way out, and across it. */
    const along = (e: PointerEvent): readonly [out: number, across: number] => {
      const { x, y } = pointOf(e);
      return side === "bottom" ? [y, x] : [side === "right" ? x : -x, y];
    };
    let held: { id: number; y: number; x: number; dragged: boolean; at: number; was: number; speed: number } | null =
      null;
    const down = (e: PointerEvent) => {
      const at = e.target instanceof Element ? e.target : null;
      const by = side === "bottom" ? at?.closest(HEAD) : at?.closest(OWN) === null ? at : null;
      if (held !== null || e.pointerType === "mouse" || by == null || sheet.current?.contains(by) !== true) return;
      const [y, x] = along(e);
      held = { id: e.pointerId, y, x, dragged: false, at: e.timeStamp, was: y, speed: 0 };
    };
    const move = (e: PointerEvent) => {
      const el = sheet.current;
      if (held?.id !== e.pointerId || el === null) return;
      const [y, x] = along(e);
      const by = y - held.y;
      const across = side === "bottom" ? 0 : Math.abs(x - held.x);
      if (!held.dragged && Math.max(Math.abs(by), across) < SLOP) return;
      // a finger that goes down the rows of one at a side scrolls them
      if (!held.dragged && across >= Math.abs(by)) {
        held = null;
        return;
      }
      held.dragged = true;
      const ms = e.timeStamp - held.at;
      if (ms > 0) held.speed = (y - held.was) / ms;
      held.at = e.timeStamp;
      held.was = y;
      el.style.transitionDuration = "0ms";
      el.style.setProperty("--page-drag", `${String(Math.max(0, by) * (side === "left" ? -1 : 1))}px`);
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
      if (
        e.type === "pointerup" &&
        (was - y > Math.min(MOST, (side === "bottom" ? el.offsetHeight : el.offsetWidth) * SHARE) || speed > FLICK)
      )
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
  }, [sheet, open, on, side]);
}

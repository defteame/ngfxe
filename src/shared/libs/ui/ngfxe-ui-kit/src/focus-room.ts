// SPDX-License-Identifier: MPL-2.0
// A scrolling area that keeps the keyboard's focus ring in view (a page's `main`). The kit draws the ring outside a
// control (`./styles.css`), so a control at the area's edge has its ring cut, and browsers do not scroll for that. So
// after the browser's own focus scroll (at the next frame, before drawing), a control focused by the keyboard
// (`:focus-visible`; never by a click) is scrolled into view by the least (`nearest`), with its ring's room as the
// scroll margin (`[data-focus-room] :focus-visible`). The area's own scroll behaviour applies. An area that takes
// another size (a dialog as the window is turned on its side) keeps the control in view too (`useFocusKept`): a field
// being typed in never ends up out of sight.

import { useEffect, type FocusEvent } from "react";

/** The attribute of a scrolling area that keeps the focus ring in view: the kit's styles give its focused controls
 *  their scroll margin by it, and the visual checks' ring rule trusts it. */
export const FOCUS_ROOM = "data-focus-room";

/** A text that takes the focus whole as its window opens, to be read from its top (`<div {...readWhole}>`): it draws no
 *  ring, so nothing is scrolled for one. Its focus is not to be stopped on its way up the page: a window gives the
 *  keyboard back to what it heard had it last, and one that heard nothing loses it to a menu still closing. */
export const readWhole = { tabIndex: -1, "data-read-whole": "" } as const;

/** Scrolls `el`, focused by the keyboard, into its scrolling areas' view with its scroll margin, by the least; nothing
 *  for a click's focus, one already gone, or a text's focused whole. */
export function keepRingInView(el: Element): void {
  if (el.ownerDocument.activeElement !== el || !el.matches(":focus-visible")) return;
  if (el.hasAttribute("data-read-whole")) return;
  el.scrollIntoView({ block: "nearest", inline: "nearest" });
}

/** Brings the control that has the keyboard back into the view of `el`, a scrolling area, when `el` takes another
 *  size: its outer one, which a scrollbar coming or going leaves alone (`./snug-scroll.ts` may take one away while
 *  sizes are being told, and a size told late is the browser's "ResizeObserver loop" error). */
export function useFocusKept(el: HTMLElement | null): void {
  useEffect(() => {
    if (el === null || typeof ResizeObserver !== "function") return;
    const box = new ResizeObserver(() => {
      const at = el.ownerDocument.activeElement;
      if (at !== null && at !== el && el.contains(at)) keepRingInView(at);
    });
    box.observe(el, { box: "border-box" });
    return () => {
      box.disconnect();
    };
  }, [el]);
}

/** A scrolling area's props (`<main {...focusRoom}>`): its attribute, and an `onFocus` handler (React's bubbles, so it
 *  hears every control inside) that brings the focused control's ring into view at the next frame. */
export const focusRoom = {
  [FOCUS_ROOM]: "",
  onFocus: (e: FocusEvent<HTMLElement>) => {
    const el = e.target;
    requestAnimationFrame(() => {
      keepRingInView(el);
    });
  },
} as const;

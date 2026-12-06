// SPDX-License-Identifier: MPL-2.0
// A scrolling area that keeps the keyboard's focus ring in view (a page's `main`). The kit draws the ring outside a
// control (`./styles.css`), so a control at the area's edge has its ring cut, and browsers do not scroll for that. So
// after the browser's own focus scroll (at the next frame, before drawing), a control focused by the keyboard
// (`:focus-visible`; never by a click) is scrolled into view by the least (`nearest`), with its ring's room as the
// scroll margin (`[data-focus-room] :focus-visible`). The area's own scroll behaviour applies.

import type { FocusEvent } from "react";

/** The attribute of a scrolling area that keeps the focus ring in view: the kit's styles give its focused controls
 *  their scroll margin by it, and the visual checks' ring rule trusts it. */
export const FOCUS_ROOM = "data-focus-room";

/** Scrolls `el`, focused by the keyboard, into its scrolling areas' view with its scroll margin, by the least; nothing
 *  for a click's focus, or one already gone. */
export function keepRingInView(el: Element): void {
  if (el.ownerDocument.activeElement !== el || !el.matches(":focus-visible")) return;
  el.scrollIntoView({ block: "nearest", inline: "nearest" });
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

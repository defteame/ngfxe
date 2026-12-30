// SPDX-License-Identifier: MPL-2.0
// What two fingers hold of the whole phone on its stage (`./sizeMotion.ts`'s `PinchHold`): the place of it that is
// between them stays there while they move, its own edges no further than the stage's, and the layout that follows has
// it there again as far as the stage scrolls. The place is kept in shares of the phone's display, or of the box where no
// display is seen: what stands beside the phone in its box does not grow with it. The phone's edges are its holder's,
// less what hangs over the stage at Fit (the holder's margins), and the stage's are those of the ground it stands on.
// Back to Fit it goes to where Fit had its display when two fingers last took it there: as what stands beside the phone
// does not get smaller with it, its box does not say where that is.

import { laidBoxOf } from "@ngfxe/ui-kit/frame";
import { keptIn, type PinchHold, type Point } from "./sizeMotion";

/** An element's `margin` or `padding` on each side, CSS pixels. */
function round(el: Element | null, what: "margin" | "padding"): Record<"top" | "right" | "bottom" | "left", number> {
  const cs = el === null ? null : getComputedStyle(el);
  const of = (side: string) => Number.parseFloat(cs?.getPropertyValue(`${what}-${side}`) ?? "") || 0;
  return { top: of("top"), right: of("right"), bottom: of("bottom"), left: of("left") };
}

const middleOf = (r: DOMRect): Point => ({ x: r.left + r.width / 2, y: r.top + r.height / 2 });

/** The hold on the phone in `box` (its holder is the box's parent) on the stage `scroller`; `display`: its display's
 *  element in the box, if one is seen. */
export function phoneHold(box: HTMLElement, scroller: HTMLElement, display: () => Element | null): PinchHold {
  let taken: { mid: Point; phone: DOMRect; stage: DOMRect; middle: Point; u: number; v: number } | null = null;
  let to: Point = { x: 0, y: 0 };
  /** Where Fit, so many times its own pixels, has the display's middle, from the stage's, its scroll bars included: Fit
   *  may have none of those a larger size has. */
  let fitted: { fit: number; x: number; y: number } | null = null;
  /** What the place is kept in shares of. */
  const own = () => laidBoxOf(display()) ?? laidBoxOf(box);
  return {
    takes(mid, fit) {
      taken = null;
      to = mid;
      const holder = box.parentElement;
      if (holder === null) return null;
      const [host, on, edge] = [laidBoxOf(holder), own(), laidBoxOf(scroller)];
      const m = round(holder, "margin");
      const g = round(holder.parentElement, "padding");
      const { clientWidth: w, clientHeight: h } = scroller;
      const middle = middleOf(on);
      if (fit !== undefined) {
        const at = middleOf(edge);
        fitted = { fit, x: middle.x - at.x, y: middle.y - at.y };
      }
      taken = {
        mid,
        phone: new DOMRect(
          host.left - m.left,
          host.top - m.top,
          host.width + m.left + m.right,
          host.height + m.top + m.bottom,
        ),
        stage: new DOMRect(edge.left + g.left, edge.top + g.top, w - g.left - g.right, h - g.top - g.bottom),
        middle,
        u: (mid.x - on.left) / on.width,
        v: (mid.y - on.top) / on.height,
      };
      return { x: mid.x - host.left, y: mid.y - host.top };
    },
    moved(mid, k, fit) {
      if (taken === null) return { x: 0, y: 0 };
      const { mid: from, phone, stage, middle } = taken;
      const by = { x: mid.x - from.x, y: mid.y - from.y };
      if (k !== null && fit !== undefined && fitted?.fit === fit) {
        const at = middleOf(laidBoxOf(scroller));
        by.x = at.x + fitted.x - from.x - (middle.x - from.x) * k;
        by.y = at.y + fitted.y - from.y - (middle.y - from.y) * k;
      } else if (k !== null) {
        const across = { at: stage.left, long: stage.width };
        const down = { at: stage.top, long: stage.height };
        const [x, y] = [stage.left + stage.width / 2, stage.top + stage.height / 2];
        by.x = keptIn({ at: phone.left, long: phone.width }, across, x, from.x, k, by.x);
        by.y = keptIn({ at: phone.top, long: phone.height }, down, y, from.y, k, by.y);
      }
      to = { x: from.x + by.x, y: from.y + by.y };
      return by;
    },
    lays() {
      if (taken === null) return;
      const on = own();
      scroller.scrollLeft += on.left + taken.u * on.width - to.x;
      scroller.scrollTop += on.top + taken.v * on.height - to.y;
    },
  };
}

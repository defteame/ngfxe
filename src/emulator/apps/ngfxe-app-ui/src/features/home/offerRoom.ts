// SPDX-License-Identifier: MPL-2.0
// The room Home's scroller leaves at its foot for the install offer (`../pwa`: a card fixed above the status bar while
// it shows; `../../store/install.ts`'s `offerBox`): how much of the scroller's box the offer covers, measured when it
// comes and again as either resizes or the window does (a browser's toolbars move the offer and not the page). Home's
// content ends that far above the foot, and a scroll into view stops that far above it (`scroll-padding-bottom`), so
// the last row's Start stands clear of the offer.

import { useLayoutEffect, useState, type RefObject } from "react";
import { useStore } from "zustand";

import { boxOf } from "@ngfxe/ui-kit/frame";

import { installStore } from "../../store/install";

/** The px of `scroller`'s box the install offer covers at its foot, rounded up; 0 while none shows. */
export function useOfferRoom(scroller: RefObject<HTMLElement | null>): number {
  const offer = useStore(installStore, (s) => s.offerBox);
  const [room, setRoom] = useState(0);
  useLayoutEffect(() => {
    const box = scroller.current;
    if (box === null || offer === null) return;
    const measure = () => {
      setRoom(Math.max(0, Math.ceil(boxOf(box).bottom - boxOf(offer).top)));
    };
    measure();
    // by border boxes: the scroller's is the same with or without a scrollbar
    const sized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    sized?.observe(box, { box: "border-box" });
    sized?.observe(offer, { box: "border-box" });
    window.addEventListener("resize", measure);
    return () => {
      sized?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [scroller, offer]);
  // none while no offer shows
  return offer === null ? 0 : room;
}

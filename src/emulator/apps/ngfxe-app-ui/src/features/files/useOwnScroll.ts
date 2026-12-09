// SPDX-License-Identifier: MPL-2.0
// Where a place of the browser stands in what scrolls it (the menu's section, the window's body): each opens at its top, a
// conversation at its last words, and the place one goes back to stands as it was left.

import { useLayoutEffect, useRef, type RefObject } from "react";

import { up, type Place } from "../../model/files/listing";

const SCROLLER = '[data-menu-scroll], [data-slot="dialog-body"]';

/** `box`: the browser's own element; `place`: the one shown. */
export function useOwnScroll(box: RefObject<HTMLElement | null>, place: Place): void {
  const at = JSON.stringify(place);
  const was = useRef<{ place: Place; tops: Map<string, number> }>({ place, tops: new Map() });
  useLayoutEffect(() => {
    const scroller = box.current?.closest<HTMLElement>(SCROLLER);
    if (!scroller) return;
    const { tops, place: from } = was.current;
    const now = JSON.parse(at) as Place;
    const back = JSON.stringify(up(from)) === at;
    if (now.at === "talk") scroller.scrollTop = scroller.scrollHeight;
    else if (at !== JSON.stringify(from)) scroller.scrollTop = back ? (tops.get(at) ?? 0) : 0;
    was.current.place = now;
    const keep = () => {
      tops.set(at, scroller.scrollTop);
    };
    scroller.addEventListener("scroll", keep, { passive: true });
    return () => {
      scroller.removeEventListener("scroll", keep);
    };
  }, [box, at]);
}

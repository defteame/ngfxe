// SPDX-License-Identifier: MPL-2.0
// Where a box scrolled across stands: whether there is more to its left (it has been scrolled) and more to its right
// (it can be scrolled further), and its scrollbars' room, so a page can fade the edges that cut its content. Read as it
// scrolls and as it or its content resizes.

import { useLayoutEffect, useState } from "react";

/** A box's edges: more before its start, more past its end; its scrollbars' width and height, CSS px. */
export interface ScrollEdges {
  start: boolean;
  end: boolean;
  bar: { right: number; bottom: number };
}

const NONE: ScrollEdges = { start: false, end: false, bar: { right: 0, bottom: 0 } };

/** The edges of `el`, as its scroll stands. */
export function edgesOf(el: {
  scrollLeft: number;
  scrollWidth: number;
  clientWidth: number;
  clientHeight: number;
  offsetWidth: number;
  offsetHeight: number;
}): ScrollEdges {
  const left = Math.max(0, el.scrollLeft);
  return {
    start: left > 0.5,
    end: el.scrollWidth - el.clientWidth - left > 0.5,
    bar: {
      right: Math.max(0, el.offsetWidth - el.clientWidth),
      bottom: Math.max(0, el.offsetHeight - el.clientHeight),
    },
  };
}

/** The edges of box `el` (none until it is on the page), kept as it scrolls and resizes. */
export function useScrollEdges(el: HTMLElement | null): ScrollEdges {
  const [edges, setEdges] = useState<ScrollEdges>(NONE);
  useLayoutEffect(() => {
    if (!el) return;
    const look = () => {
      const next = edgesOf(el);
      setEdges((was) =>
        was.start === next.start &&
        was.end === next.end &&
        was.bar.right === next.bar.right &&
        was.bar.bottom === next.bar.bottom
          ? was
          : next,
      );
    };
    look();
    el.addEventListener("scroll", look, { passive: true });
    const sized = typeof ResizeObserver === "function" ? new ResizeObserver(look) : null;
    sized?.observe(el);
    if (el.firstElementChild) sized?.observe(el.firstElementChild);
    return () => {
      el.removeEventListener("scroll", look);
      sized?.disconnect();
    };
  }, [el]);
  return edges;
}

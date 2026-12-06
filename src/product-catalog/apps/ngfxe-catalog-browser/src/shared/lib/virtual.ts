// SPDX-License-Identifier: MPL-2.0
// A long list that renders only the rows in view. Row heights are known, so positions are running sums and a binary
// search finds the rows in view: scrolling costs one screenful, however long the list. A height that follows the
// density is read from its token (`useTokenPx`), again whenever the tokens change.

import { type RefObject, useCallback, useMemo, useSyncExternalStore } from "react";

import { onTokens, tokenPx } from "@ngfxe/ui-kit/tokens";

export interface VirtualItem {
  index: number;
  /** The row's top and height in pixels. */
  start: number;
  size: number;
}

export interface Virtual {
  /** The height of the whole list. */
  total: number;
  /** The rows to render: those in view, and a few beyond each edge. */
  items: VirtualItem[];
  /** Scrolls a row into view, by the least amount. */
  reveal: (index: number) => void;
}

/** How many rows are rendered when the scroller has no height to measure (a test's document has no layout). */
const UNMEASURED = 60;

/** An element's scroll top, height and width, kept up to date from its scroll and resize events. */
function useView(element: RefObject<HTMLElement | null>): { top: number; height: number; width: number } {
  // `element` is a ref: its `current` is read on subscribe and is not a dependency
  /* eslint-disable react-hooks/preserve-manual-memoization */
  const subscribe = useCallback(
    (changed: () => void) => {
      const el = element.current;
      if (el === null) return () => undefined;
      el.addEventListener("scroll", changed, { passive: true });
      const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(changed);
      observer?.observe(el);
      return () => {
        el.removeEventListener("scroll", changed);
        observer?.disconnect();
      };
    },
    [element],
  );
  /* eslint-enable react-hooks/preserve-manual-memoization */
  // one string, so a reading that changed nothing is an equal snapshot
  const view = useSyncExternalStore(subscribe, () => {
    const el = element.current;
    return el === null ? "0 0 0" : `${Math.round(el.scrollTop)} ${el.clientHeight} ${el.clientWidth}`;
  });
  return useMemo(() => {
    const [top = 0, height = 0, width = 0] = view.split(" ").map(Number);
    return { top, height, width };
  }, [view]);
}

/** A length token in pixels, read again when the theme, the density or the window's media change. */
export function useTokenPx(name: `--${string}`): number {
  return useSyncExternalStore(onTokens, () => tokenPx(name));
}

/** An element's inner width, kept up to date (0 until it is measured). */
export function useElementWidth(element: RefObject<HTMLElement | null>): number {
  return useView(element).width;
}

export function useVirtual(opts: {
  scroller: RefObject<HTMLElement | null>;
  count: number;
  /** A row's height; called for every row whenever the list changes, so keep it a lookup. */
  size: (index: number) => number;
  /** The height of a sticky header over the rows. */
  header?: number;
  overscan?: number;
}): Virtual {
  const { scroller, count, size, header = 0, overscan = 8 } = opts;
  const view = useView(scroller);

  const starts = useMemo(() => {
    const at = new Float64Array(count + 1);
    for (let i = 0; i < count; i++) at[i + 1] = (at[i] ?? 0) + size(i);
    return at;
  }, [count, size]);
  const total = starts[count] ?? 0;

  const items = useMemo(() => {
    const out: VirtualItem[] = [];
    if (count === 0) return out;
    let first = 0;
    let last = Math.min(count, UNMEASURED) - 1;
    if (view.height > 0) {
      const top = view.top;
      // the last row that starts at or before the top
      let lo = 0;
      let hi = count - 1;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if ((starts[mid] ?? 0) <= top) lo = mid;
        else hi = mid - 1;
      }
      first = Math.max(0, lo - overscan);
      last = lo;
      const bottom = top + view.height - header;
      while (last < count - 1 && (starts[last + 1] ?? 0) < bottom) last++;
      last = Math.min(count - 1, last + overscan);
    }
    for (let i = first; i <= last; i++) {
      out.push({ index: i, start: starts[i] ?? 0, size: (starts[i + 1] ?? 0) - (starts[i] ?? 0) });
    }
    return out;
  }, [count, starts, view.top, view.height, header, overscan]);

  const reveal = useCallback(
    (index: number) => {
      const el = scroller.current;
      if (el === null || index < 0 || index >= count) return;
      const start = starts[index] ?? 0;
      const end = starts[index + 1] ?? 0;
      const room = el.clientHeight - header;
      if (start < el.scrollTop) el.scrollTo({ top: start });
      else if (end > el.scrollTop + room) el.scrollTo({ top: end - room });
    },
    [scroller, count, starts, header],
  );

  return { total, items, reveal };
}

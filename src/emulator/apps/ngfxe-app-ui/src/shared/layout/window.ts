// SPDX-License-Identifier: MPL-2.0
// The window as the page is laid out in it: its layout viewport's size (the root's client box, never the visual
// viewport's: a pinch-zoom, the on-screen keyboard and the browser's own bars leave it as it is, while iOS Safari's
// `innerWidth` and `innerHeight` shrink with a zoom), and its device pixels per CSS pixel.

import { useEffect, useState } from "react";

/** A window as the page lays it out, CSS pixels, and its device pixels per CSS pixel. */
export interface WindowSize {
  width: number;
  height: number;
  dpr: number;
}

/** The window as the page is laid out in it: its layout viewport (the root's client box; the window's `inner*` only
 *  where the page has no layout, as in a test's document), and its device pixels per CSS pixel. */
export function layoutWindow(): WindowSize {
  const root = document.documentElement;
  return {
    width: root.clientWidth > 0 ? root.clientWidth : window.innerWidth,
    height: root.clientHeight > 0 ? root.clientHeight : window.innerHeight,
    dpr: window.devicePixelRatio,
  };
}

/** The layout viewport's size, kept current while `follow` (a pinch-zoom leaves it as it is); otherwise as first
 *  read. */
export function useWindowArea(follow = true): { width: number; height: number } {
  const [size, setSize] = useState(() => {
    const w = layoutWindow();
    return { width: w.width, height: w.height };
  });
  useEffect(() => {
    if (!follow) return;
    const update = () => {
      const w = layoutWindow();
      setSize((old) => (old.width === w.width && old.height === w.height ? old : { width: w.width, height: w.height }));
    };
    update();
    window.addEventListener("resize", update);
    return () => {
      window.removeEventListener("resize", update);
    };
  }, [follow]);
  return size;
}

// SPDX-License-Identifier: MPL-2.0
// The window as the page is laid out in it: its frame's size (`@ngfxe/ui-kit/frame`; never the visual viewport's: a
// pinch-zoom, the on-screen keyboard and the browser's own bars leave it as it is), and its device pixels per CSS pixel.

import { useEffect, useState } from "react";

import { frameNow, onFrame } from "@ngfxe/ui-kit/frame";

/** A window as the page lays it out, CSS pixels, and its device pixels per CSS pixel. */
export interface WindowSize {
  width: number;
  height: number;
  dpr: number;
}

/** The window as the page is laid out in it, and its device pixels per CSS pixel. */
export function layoutWindow(): WindowSize {
  const { width, height } = frameNow();
  return { width, height, dpr: window.devicePixelRatio };
}

/** Calls `f` when the window or the page's frame in it changes; returns its removal. */
export function onWindow(f: () => void): () => void {
  window.addEventListener("resize", f);
  const off = onFrame(f);
  return () => {
    window.removeEventListener("resize", f);
    off();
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
    return onWindow(update);
  }, [follow]);
  return size;
}

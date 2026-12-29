// SPDX-License-Identifier: MPL-2.0
// A computer's full screen of a phone close up: the display as wide as the screen, its keys under it, and a way out
// over the display while it is looked for: as full screen begins, and with the first move of a mouse that rested. The
// top edge brings the app's bars back.

import { useEffect, useRef, useState } from "react";

import { pointOf } from "@ngfxe/ui-kit/frame";

/** How long the words stay as full screen begins, and the way out after the mouse's first move, ms. */
const FIRST_MS = 6000;
const OUT_MS = 3000;
/** How long the mouse rests before its next move counts as a first one, ms. */
const REST_MS = 3000;
/** The top edge, CSS pixels. */
const EDGE = 6;

export function useFullScreen(on: boolean, showBars: () => void): { first: boolean; out: boolean } {
  const [first, setFirst] = useState(on);
  const [out, setOut] = useState(false);
  const [was, setWas] = useState(on);
  if (was !== on) {
    setWas(on);
    setFirst(on);
    setOut(false);
  }
  const bars = useRef(showBars);
  useEffect(() => {
    bars.current = showBars;
  });
  useEffect(() => {
    if (!on) return;
    const said = setTimeout(() => {
      setFirst(false);
    }, FIRST_MS);
    let timer: ReturnType<typeof setTimeout> | undefined;
    let last = performance.now();
    const moved = (e: PointerEvent) => {
      if (e.pointerType !== "mouse") return;
      const now = performance.now();
      const rested = now - last > REST_MS;
      last = now;
      const over = e.target instanceof Element && e.target.closest("[data-way-out]") !== null;
      if (rested || over) {
        clearTimeout(timer);
        setOut(true);
        timer = setTimeout(() => {
          setOut(false);
        }, OUT_MS);
      }
      if (pointOf(e).y <= EDGE) bars.current();
    };
    window.addEventListener("pointermove", moved);
    return () => {
      clearTimeout(said);
      clearTimeout(timer);
      window.removeEventListener("pointermove", moved);
    };
  }, [on]);
  return { first: first && on, out: (out || first) && on };
}

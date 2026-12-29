// SPDX-License-Identifier: MPL-2.0
// A computer's full screen, of a phone whole (`../stage/StageArea.tsx`) or of its display alone (`./CloseUp.tsx`): the
// way out stands there as it begins and with the first move of a mouse that rested. The top edge brings the app's bars
// back.

import { useEffect, useRef, useState } from "react";

import { pointOf } from "@ngfxe/ui-kit/frame";

/** How long the way out stays as full screen begins, and after the mouse's first move, ms. */
const FIRST_MS = 6000;
const OUT_MS = 3000;
/** How long the mouse rests before its next move counts as a first one, ms. */
const REST_MS = 3000;
/** The top edge, CSS pixels. */
const EDGE = 6;

/** Whether the way out is shown now. */
export function useFullScreen(on: boolean, showBars: () => void): boolean {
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
      const at = e.target instanceof Element ? e.target : null;
      const over = at !== null && at.closest("[data-way-out]") !== null;
      // on the bars while they are back, the way out would stand over them
      const barred = at !== null && at.closest("[data-bars]") !== null;
      if ((rested && !barred) || over) {
        clearTimeout(timer);
        setOut(true);
        timer = setTimeout(() => {
          setOut(false);
        }, OUT_MS);
      }
      if (pointOf(e).y > EDGE) return;
      bars.current();
      clearTimeout(timer);
      setFirst(false);
      setOut(false);
    };
    window.addEventListener("pointermove", moved);
    return () => {
      clearTimeout(said);
      clearTimeout(timer);
      window.removeEventListener("pointermove", moved);
    };
  }, [on]);
  return (out || first) && on;
}

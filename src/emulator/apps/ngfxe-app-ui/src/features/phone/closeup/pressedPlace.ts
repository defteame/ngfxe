// SPDX-License-Identifier: MPL-2.0
// The place of a control that moves away as it is pressed: for as long as a second press takes it is still that
// control's, and nothing of the phone that lies there now is pressed by it.

import { useEffect, useRef, useState } from "react";

import type { Box } from "../../../model/skin/scene";

/** How long the place where such a control was pressed is still its own after the finger or the mouse has left it, ms:
 *  longer than between two taps of one hand. */
const STILL_OWN = 500;

/** The place that such a control had as it was pressed, while a second press there is meant for it: whatever of the
 *  phone's lies there now has none of it until the finger or the mouse has left it for STILL_OWN. */
export function usePressedPlace() {
  const [place, setPlace] = useState<Box | null>(null);
  const over = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );
  const left = () => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      setPlace(null);
    }, STILL_OWN);
  };
  return {
    place,
    /** The control was pressed at `at`. A finger has left it by then, a mouse has not. */
    pressed: (at: Box) => {
      setPlace(at);
      if (!over.current) left();
    },
    onPointerEnter: () => {
      over.current = true;
      clearTimeout(timer.current);
    },
    onPointerLeave: () => {
      over.current = false;
      left();
    },
  };
}

// SPDX-License-Identifier: MPL-2.0
// The moment after the phone was opened or closed. The page shows it in its new position at once, so what lies under the
// pointer then is another thing: a key of the keyboard where the lid's edge was, or the same lid the other way. The
// second press of a double click would press it unseen. So the phone and the bar's Lid take no press and no hover for
// that moment (`../../../styles/globals.css`, `data-calm`); the keyboard, and everything else on the page, answer.

import { useEffect, useState } from "react";

/** How long it is, ms. */
export const CALM_MS = 600;

/** Whether the phone, in this position, came to it a moment ago. */
export function useCalm(pose: number): boolean {
  const [last, setLast] = useState(pose);
  const [calm, setCalm] = useState(false);
  if (last !== pose) {
    setLast(pose);
    setCalm(true);
  }
  useEffect(() => {
    if (!calm) return;
    const timer = setTimeout(() => {
      setCalm(false);
    }, CALM_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [calm, last]);
  return calm;
}

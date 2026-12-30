// SPDX-License-Identifier: MPL-2.0
// The speed of a phone that runs plainly slower than a real one, for a view with no bar to say it: said once it has
// been so for a while, and until it has kept up for a while.

import { useEffect, useState } from "react";

import { speedState } from "../../../model/status/meterWords";
import { useApp } from "../../../store/context";

/** Slow under the first, keeping up from the second, percent; and for how long, ms. */
const SLOW = 85;
const REAL = 95;
const FOR_MS = 3000;

/** Percent of real time, in steps of five; null: it keeps up, or is about to. */
export function useSlow(): number | null {
  const pct = useApp((s) => {
    const p = s.phone;
    const speed_pct = s.pulse.pace.pct;
    if (p?.state !== "running" || speed_pct === 0) return null;
    const { paused, fast } = p.status;
    return speedState({ speed_pct, paused, fast }) === "slow" ? speed_pct : 100;
  });
  const [slow, setSlow] = useState(false);
  // a phone that stopped is asked anew
  if (pct === null && slow) setSlow(false);
  const turns = pct !== null && (slow ? pct >= REAL : pct < SLOW);
  useEffect(() => {
    if (!turns) return;
    const timer = setTimeout(() => {
      setSlow((was) => !was);
    }, FOR_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [turns]);
  if (!slow || pct === null) return null;
  const shown = Math.max(5, Math.round(pct / 5) * 5);
  return shown < 100 ? shown : null;
}

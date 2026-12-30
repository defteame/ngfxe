// SPDX-License-Identifier: MPL-2.0
// What the phone's bar holds now (`../../../shared/layout/line.ts`): by the edge it lies on, and by what is not always
// there: the running phone's lid, what is live or wrong, and a development build's diagnostics mark. The bar works it
// out once (`./PhoneStatusLine.tsx`) and what stands in it reads it there (`LineContext`).

import { createContext, useMemo } from "react";

import { nextMove } from "../../../model/skin/views";
import { relayFails } from "../../../model/status/relayWords";
import { failed, liveNow } from "../../../model/status/status";
import { notKept } from "../../../model/status/storageWords";
import { lineShape, RAIL_END, START, type LineShape } from "../../../shared/layout/line";
import { useRail } from "../../../shared/layout/rail";
import { safeInsets } from "../../../shared/layout/room";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp } from "../../../store/context";
import { useAskSigns } from "../panels/useAsks";
import { lidTold } from "./lid";

/** What the bar holds, for what stands in it; null outside the phone's bar. */
export const LineContext = createContext<LineShape | null>(null);

/** How far past a larger safe area at its start a rail's first item begins, CSS pixels (`./PhoneStatusLine.tsx`'s
 *  `FORM`). */
const PAST_SAFE = 6;

/** `diag`: the diagnostics mark stands in the bar. */
export function usePhoneLine(diag: boolean): LineShape {
  const { barEdge } = useShellLayout();
  const rail = useRail();
  const lid = useApp((s) => s.phone !== null && nextMove(s.phone) !== null);
  const told = useApp(lidTold);
  const down = useApp((s) => s.phone !== null && failed(s.phone.state));
  const asks = useAskSigns();
  const live = useApp((s) => s.phone !== null && liveNow(s.phone.status));
  const relay = useApp((s) => s.phone !== null && relayFails(s.phone.status.internet, s.gateway?.health ?? null));
  const placed = live || relay || asks.camera !== null || asks.mic !== null;
  const unsaved = useApp((s) => s.phone !== null && notKept(s.phone.status) !== "");
  return useMemo(() => {
    const safe = safeInsets();
    // a rail starts at the glass's left end: the page's foot, or its head where it lies the other way
    const [start, end] = rail === "left" ? [safe.top, safe.bottom] : [safe.bottom, safe.top];
    const taken =
      rail === null
        ? safe.left + START.row + safe.right
        : Math.max(START.rail, start + PAST_SAFE) + Math.max(RAIL_END, end);
    return lineShape(rail === null ? "row" : "rail", barEdge - taken, {
      lid,
      told,
      failed: down,
      placed,
      unsaved,
      diag,
    });
  }, [barEdge, rail, lid, told, down, placed, unsaved, diag]);
}

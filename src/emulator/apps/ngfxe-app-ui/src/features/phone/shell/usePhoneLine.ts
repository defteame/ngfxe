// SPDX-License-Identifier: MPL-2.0
// What the phone's bar holds now and how long its items are (`../../../shared/layout/line.ts`): by the edge it lies on, and
// by what is not always there: the running phone's lid, and what is live or wrong.

import { useMemo } from "react";

import { nextMove } from "../../../model/skin/views";
import { relayItem } from "../../../model/status/relayWords";
import { failed, soundOut } from "../../../model/status/status";
import { notKept } from "../../../model/status/storageWords";
import { lineShape, RAIL_END, type LineShape } from "../../../shared/layout/line";
import { useRail } from "../../../shared/layout/rail";
import { safeInsets } from "../../../shared/layout/room";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp } from "../../../store/context";
import { useAskSigns } from "../panels/useAsks";
import { lidTold } from "./lid";

export function usePhoneLine(): LineShape {
  const { barEdge } = useShellLayout();
  const rail = useRail();
  const lid = useApp((s) => s.phone !== null && nextMove(s.phone) !== null);
  const told = useApp(lidTold);
  const down = useApp((s) => s.phone !== null && failed(s.phone.state));
  const asks = useAskSigns();
  // the sound's sign says what is wrong: the browser holds the sound back, or the phone wants a microphone
  const held =
    useApp((s) => s.phone !== null && soundOut(s.phone.status, s.phone.options.sound, s.soundHeld) === "held") ||
    asks.mic !== null;
  const unsaved = useApp((s) => s.phone !== null && notKept(s.phone.status) !== "");
  const live = useApp((s) => {
    const st = s.phone?.status;
    if (st === undefined) return 0;
    const relay = st.internet != null && s.gateway !== null && relayItem(s.gateway.health) !== null;
    return [st.live_camera !== null, st.live_mic !== null, relay].filter(Boolean).length;
  });
  const lamps = live + (asks.camera === null ? 0 : 1);
  return useMemo(() => {
    const safe = safeInsets();
    // a rail starts at the glass's left end: the page's foot, or its head where it lies the other way
    const [foot, end] = rail === "left" ? [safe.top, safe.bottom] : [safe.bottom, safe.top];
    const taken = rail === null ? safe.left + safe.right : Math.max(RAIL_END, foot) + Math.max(RAIL_END, end);
    return lineShape(rail === null ? "row" : "rail", barEdge - taken, {
      lid,
      told,
      failed: down,
      held,
      lamps,
      unsaved,
    });
  }, [barEdge, rail, lid, told, down, held, lamps, unsaved]);
}

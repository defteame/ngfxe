// SPDX-License-Identifier: MPL-2.0
// The site's gateway in the status bar, only while a problem lasts and the phone uses the relay (busy, used up, not
// answering, offline, access code changed, page out of date: `relayWords.ts`); nothing while it works, never in the
// desktop app. Opens Status, whose Internet row says it too. Its icon gives the kind (`./relaySigns.ts`), its words
// are never struck through. Where the bar has no room for them, the icon alone, its words its name and tooltip. On a
// phone's bar it is one of the signs of `./PlaceSigns.tsx`.

import { memo } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import type { SteadyStatus } from "../../../model/status/pulse";
import { relayItem } from "../../../model/status/relayWords";
import { useApp } from "../../../store/context";
import { MeterItem } from "./MeterItem";
import { RELAY_SIGNS, RELAY_TONES } from "./relaySigns";

/** The relay's state while a problem lasts, else null. `words`: its words beside the icon. */
export const RelayMeter = memo(function RelayMeter({
  status,
  words = true,
}: {
  status: SteadyStatus;
  words?: boolean;
}) {
  const health = useApp((s) => s.gateway?.health ?? null);
  const item = status.internet != null && health !== null ? relayItem(health) : null;
  if (item === null || health === null) return null;
  const Sign = RELAY_SIGNS[item.tone];
  return (
    <MeterItem said={item.said} opens="status" data-relay={health.state}>
      <Sign aria-hidden="true" className={RELAY_TONES[item.tone]} />
      {words ? (
        <span className={cn("max-w-[14rem] truncate tabular-nums", RELAY_TONES[item.tone])}>{item.text}</span>
      ) : null}
    </MeterItem>
  );
});

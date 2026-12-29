// SPDX-License-Identifier: MPL-2.0
// The site's gateway in the status bar, only while a problem lasts and the phone uses the relay (busy, used up, not
// answering, offline, access code changed, page out of date: `relayWords.ts`); nothing while it works, never in the
// desktop app. Opens Status, whose Internet row says it too. Its icon gives the kind: a wait (amber hourglass), no
// internet (a released cloud in the muted tone, never struck-through words), a stop (red alert). Where the bar has no
// room for words, the icon alone, its words its name and tooltip.

import { CircleAlertIcon, CloudOffIcon, HourglassIcon } from "lucide-react";
import { memo } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import type { SteadyStatus } from "../../../model/status/pulse";
import { relayItem } from "../../../model/status/relayWords";
import { useApp } from "../../../store/context";
import { MeterItem, TONE } from "./MeterItem";

const TONES = { warn: TONE.warn, dim: TONE.dim, error: "font-medium text-destructive" } as const;
const SIGNS = { warn: HourglassIcon, dim: CloudOffIcon, error: CircleAlertIcon } as const;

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
  const Sign = SIGNS[item.tone];
  return (
    <MeterItem said={item.said} opens="status" data-relay={health.state}>
      <Sign aria-hidden="true" className={TONES[item.tone]} />
      {words ? <span className={cn("max-w-[14rem] truncate tabular-nums", TONES[item.tone])}>{item.text}</span> : null}
    </MeterItem>
  );
});

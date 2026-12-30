// SPDX-License-Identifier: MPL-2.0
// The speed in the status bar: % of real time over the last seconds, paused, or unlimited. The last second's own figure
// is Status's.

import { GaugeIcon, PauseIcon, ZapIcon } from "lucide-react";
import { memo } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { speedSaid, speedState, speedWords } from "../../../model/status/meterWords";
import { useApp } from "../../../store/context";
import { MeterItem, TONE } from "./MeterItem";

/** The speed: a gauge and the % of real time, the gauge alone before there is a figure; the pause icon and *Paused*; a
 *  bolt and *Unlimited* with its figure. Where there is no room for both (`gauge`), the figure alone, or the icon where
 *  there is none. It is as long as what it says, and no room is kept for more: it stands at the free end of its group
 *  (`../registry/meters.tsx`), where nothing moves with it. A paused or slow phone's in the warning tint. Opens Actions
 *  (Pause, Speed). */
export const SpeedMeter = memo(function SpeedMeter({
  paused,
  fast,
  words,
  gauge = true,
}: {
  paused: boolean;
  fast: boolean;
  words: boolean;
  gauge?: boolean;
}) {
  const speed_pct = useApp((s) => s.pulse.pace.pct);
  const speed = { speed_pct, paused, fast };
  const state = speedState(speed);
  const warn = state === "paused" || state === "slow";
  const sign = warn ? { className: "text-warning", "data-warn": "speed" } : {};
  const figure = !paused && speed_pct !== 0;
  const said = speedSaid(speed, words);
  const Sign = state === "paused" ? PauseIcon : state === "fast" ? ZapIcon : GaugeIcon;
  const icon = <Sign aria-hidden="true" {...sign} />;
  return (
    <MeterItem said={`Speed: ${speedWords(speed)}${figure ? " of real time" : ""}`} opens="actions" data-speed={state}>
      {gauge || said === "" ? icon : null}
      {said === "" ? null : (
        <span className={cn("font-medium whitespace-nowrap tabular-nums", warn ? TONE.warn : TONE.text)} data-figure="">
          {said}
        </span>
      )}
    </MeterItem>
  );
});

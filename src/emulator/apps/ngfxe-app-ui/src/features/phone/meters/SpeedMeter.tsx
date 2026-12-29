// SPDX-License-Identifier: MPL-2.0
// The speed in the status bar: % of real time, paused, or unlimited.

import { GaugeIcon, PauseIcon, ZapIcon } from "lucide-react";
import { memo } from "react";

import { speedSaid, speedState, speedWidest, speedWords } from "../../../model/status/meterWords";
import { useApp } from "../../../store/context";
import { MeterItem, TONE } from "./MeterItem";
import { MeterSlot } from "./MeterSlot";

/** The speed: a gauge and the % of real time, the gauge alone before there is a figure; the pause icon and *Paused*; a
 *  bolt and *Unlimited* with its figure. Where there is no room for both (`gauge`), the figure alone, or the icon where
 *  there is none. A paused or slow phone's in the warning tint. Opens Actions (Pause, Speed). */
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
  const speed_pct = useApp((s) => s.pulse.speed_pct);
  const speed = { speed_pct, paused, fast };
  const state = speedState(speed);
  const warn = state === "paused" || state === "slow";
  const sign = warn ? { className: "text-warning", "data-warn": "speed" } : {};
  const figure = !paused && speed_pct !== 0;
  const Sign = state === "paused" ? PauseIcon : state === "fast" ? ZapIcon : GaugeIcon;
  return (
    <MeterItem said={`Speed: ${speedWords(speed)}${figure ? " of real time" : ""}`} opens="actions" data-speed={state}>
      {gauge || !figure ? <Sign aria-hidden="true" {...sign} /> : null}
      {gauge || figure ? (
        <MeterSlot widest={speedWidest(speed, words)} className={warn ? TONE.warn : TONE.text}>
          {speedSaid(speed, words)}
        </MeterSlot>
      ) : null}
    </MeterItem>
  );
});

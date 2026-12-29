// SPDX-License-Identifier: MPL-2.0
// The speed in the status bar: % of real time, paused, or unlimited.

import { GaugeIcon, PauseIcon, ZapIcon } from "lucide-react";
import { memo } from "react";

import { speedShort, speedState, speedWidest, speedWords } from "../../../model/status/meterWords";
import { useApp } from "../../../store/context";
import { MeterItem, TONE } from "./MeterItem";
import { MeterSlot } from "./MeterSlot";

/** The speed: a gauge and the % of real time; the pause icon and *Paused*; a bolt and *Unlimited* with its figure. A
 *  paused or slow phone's in the warning tint. Opens Actions (Pause, Speed). */
export const SpeedMeter = memo(function SpeedMeter({
  paused,
  fast,
  words,
}: {
  paused: boolean;
  fast: boolean;
  words: boolean;
}) {
  const speed_pct = useApp((s) => s.pulse.speed_pct);
  const speed = { speed_pct, paused, fast };
  const state = speedState(speed);
  const warn = state === "paused" || state === "slow";
  const sign = warn ? { className: "text-warning", "data-warn": "speed" } : {};
  return (
    <MeterItem
      said={`Speed: ${speedWords(speed)}${paused ? "" : speed_pct === 0 ? "" : " of real time"}`}
      opens="actions"
      data-speed={state}
    >
      {state === "paused" ? (
        <PauseIcon aria-hidden="true" {...sign} />
      ) : state === "fast" ? (
        <ZapIcon aria-hidden="true" />
      ) : (
        <GaugeIcon aria-hidden="true" {...sign} />
      )}
      <MeterSlot widest={speedWidest(speed, words)} className={warn ? TONE.warn : TONE.text}>
        {words ? speedWords(speed) : speedShort(speed)}
      </MeterSlot>
    </MeterItem>
  );
});

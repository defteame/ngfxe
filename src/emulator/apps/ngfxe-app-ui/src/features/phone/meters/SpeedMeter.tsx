// SPDX-License-Identifier: MPL-2.0
// The speed in the status bar: % of real time, paused, or unlimited.

import { GaugeIcon, PauseIcon, ZapIcon } from "lucide-react";
import { memo } from "react";

import type { PhoneStatus } from "../../../core/types";
import { speedShort, speedState, speedWidest, speedWords } from "../../../model/status/meterWords";
import { MeterItem, TONE } from "./MeterItem";
import { MeterSlot } from "./MeterSlot";

/** The speed: a gauge and the % of real time; the pause icon and *Paused*; a bolt and *Unlimited* with its figure. A
 *  paused or slow phone's in the warning tint. Opens Actions (Pause, Speed). */
export const SpeedMeter = memo(
  function SpeedMeter({ status, words }: { status: PhoneStatus; words: boolean }) {
    const pct = status.speed_pct;
    const state = speedState(status);
    const warn = state === "paused" || state === "slow";
    const sign = warn ? { className: "text-warning", "data-warn": "speed" } : {};
    return (
      <MeterItem
        said={`Speed: ${speedWords(status)}${status.paused ? "" : pct === 0 ? "" : " of real time"}`}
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
        <MeterSlot widest={speedWidest(status, words)} className={warn ? TONE.warn : TONE.text}>
          {words ? speedWords(status) : speedShort(status)}
        </MeterSlot>
      </MeterItem>
    );
  },
  // it renders again only when what it shows changes, not with every status report
  (a, b) =>
    a.words === b.words &&
    a.status.speed_pct === b.status.speed_pct &&
    a.status.paused === b.status.paused &&
    a.status.fast === b.status.fast,
);

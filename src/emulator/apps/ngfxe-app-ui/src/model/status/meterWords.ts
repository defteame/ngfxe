// SPDX-License-Identifier: MPL-2.0
// The running phone's status in the status bar's words: the DSP, the speed (whole and short), the network, and what of
// this device is live.

import type { PhoneStatus, DspMode } from "../../core/types";

export function dspWords(dsp: DspMode): string {
  return dsp === "lle" ? "LLE" : "HLE";
}

export type Speed = Pick<PhoneStatus, "speed_pct" | "paused" | "fast">;

/** The speed's two choices in every place's words (the menu's Actions, the menu bar, the palette): real time, or as
 *  fast as this computer runs it. */
export const SPEED = { title: "Speed", realtime: "Realtime", unlimited: "Unlimited" } as const;

/** What Unlimited costs, said beside the choice: the machine's clock runs ahead, and it sends no sound (the driver's
 *  `fast`). */
export const SPEED_NOTE = "Its clock runs ahead and it plays no sound.";

/** What the speed is: paused, unlimited, slow (under 97 % of real time: this computer does not keep up), or real. */
export function speedState(status: Speed): "paused" | "fast" | "slow" | "real" {
  if (status.paused) return "paused";
  if (status.fast) return "fast";
  return status.speed_pct !== 0 && status.speed_pct < 97 ? "slow" : "real";
}

/** The most a phone at real time comes to over some seconds by making up for moments it lost, percent: over that it runs
 *  ahead, as in a fast start. */
const MADE_UP = 115;

/** The figure the page shows for the speed over the last seconds (`./pulse.ts`): at real time 100 where a little more is
 *  only made up for, and three digits at most. */
export function pctSaid({ speed_pct, fast }: Pick<Speed, "speed_pct" | "fast">): number {
  if (fast || speed_pct <= 100) return speed_pct;
  return speed_pct <= MADE_UP ? 100 : Math.min(speed_pct, 999);
}

/** The speed in the bar's words: `100 %`, `Realtime`, `Paused`, `Unlimited`, `Unlimited · 250 %`. */
export function speedWords(status: Speed): string {
  const pct = pctSaid(status);
  if (status.paused) return "Paused";
  if (status.fast) return pct === 0 ? SPEED.unlimited : `${SPEED.unlimited} · ${pct} %`;
  return pct === 0 ? SPEED.realtime : `${pct} %`;
}

/** What a bar writes beside the speed's sign, `whole` or as short as it stays true: the figure where there is one
 *  (`100 %`; unlimited `250 %`, beside its bolt), else that the phone is paused. Before the first figure nothing: the
 *  sign stands alone. */
export function speedSaid(status: Speed, whole: boolean): string {
  if (status.paused) return "Paused";
  if (whole && status.fast) return speedWords(status);
  return status.speed_pct === 0 ? "" : `${pctSaid(status)} %`;
}

/** The network in the bar's words: the cell's name, `Registered`, `Searching…`, `No network`, `—` (the phone off, or
 *  it has drawn nothing yet: it doesn't search either), `Telephone off` (the rest of the phone runs on). */
export function networkWords(
  status: Pick<PhoneStatus, "net" | "net_name" | "powered" | "drawn" | "telephone">,
): string {
  if (status.telephone === false) return status.powered && status.drawn ? "Telephone off" : "—";
  if (status.net === "off") return "No network";
  if (status.net === "searching") return status.powered && status.drawn ? "Searching…" : "—";
  return status.net_name === "" ? "Registered" : status.net_name;
}

/** What of this device the phone has now, in words; null: nothing. */
export function liveWhat(camera: boolean, mic: boolean): "camera" | "microphone" | "camera and microphone" | null {
  if (camera) return mic ? "camera and microphone" : "camera";
  return mic ? "microphone" : null;
}

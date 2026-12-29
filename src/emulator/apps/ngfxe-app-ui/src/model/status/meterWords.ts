// SPDX-License-Identifier: MPL-2.0
// The running phone's status in the status bar's words: the DSP, the speed (whole, short, and as wide as it gets, so a
// slot does not move) and the network.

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

/** The speed in the bar's words: `100 %`, `Realtime`, `Paused`, `Unlimited`, `Unlimited · 250 %`. */
export function speedWords(status: Speed): string {
  const pct = status.speed_pct;
  if (status.paused) return "Paused";
  if (status.fast) return pct === 0 ? SPEED.unlimited : `${SPEED.unlimited} · ${pct} %`;
  return pct === 0 ? SPEED.realtime : `${pct} %`;
}

/** What a bar writes beside the speed's sign, `whole` or as short as it stays true: the figure where there is one
 *  (`100 %`; unlimited `250 %`, beside its bolt), else that the phone is paused. Before the first figure nothing: the
 *  sign alone says that it is the speed's place. */
export function speedSaid(status: Speed, whole: boolean): string {
  if (status.paused) return "Paused";
  if (whole && status.fast) return speedWords(status);
  return status.speed_pct === 0 ? "" : `${status.speed_pct} %`;
}

/** The widest the speed gets in each state, whole and short: what its slot keeps room for, so the bar only lays out
 *  again when the state changes. */
export function speedWidest(status: Speed, whole: boolean): string {
  if (status.paused) return "Paused";
  if (!status.fast) return "100 %";
  if (!whole) return "1000 %";
  return status.speed_pct === 0 ? SPEED.unlimited : `${SPEED.unlimited} · 1000 %`;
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

/** The machine's steps, short: `950 steps`, `78.0 M steps`, `5.9 B steps`. */
export function stepsShort(steps: number): string {
  const n = Math.max(0, Math.trunc(steps));
  if (n < 1000) return n === 1 ? "1 step" : `${n} steps`;
  const parts = new Intl.NumberFormat("en-US", {
    notation: "compact",
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  }).formatToParts(n);
  const figure = parts
    .filter((p) => p.type !== "compact" && p.type !== "literal")
    .map((p) => p.value)
    .join("");
  const unit = parts.find((p) => p.type === "compact")?.value ?? "";
  return `${figure} ${unit} steps`;
}

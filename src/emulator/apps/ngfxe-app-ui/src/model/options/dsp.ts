// SPDX-License-Identifier: MPL-2.0
// The DSP a phone runs with, in the page's words (the page's side of `ngfxe_app_driver::dsp`): the launcher's offers
// (the phone's own DSP code, LLE, by default; the stand-in, HLE), the phone's title with its speed, and what LLE mode
// does not do yet. The choice is this browser's (`ngfxe.dsp` in its storage), not a phone's option; a kept phone starts
// with the DSP it was made with.
//
// LLE mode is the LLE module's (`ngfxe_web_core_lle`), the page's first download; choosing the stand-in loads the
// machine module instead.

import { DSP_RUNNING } from "@ngfxe/core";

import { DEFAULT_DSP } from "../../core/dsp";
import type { DspMode, PhoneState, PhoneStatus } from "../../core/types";
import { dashes } from "../../shared/lib/text";
import { pctSaid } from "../status/meterWords";
import { failed } from "../status/status";

/** The launcher's offers in order, LLE (the default) then HLE: each its name, then what it lacks after the colon. */
export const OFFERS: readonly { dsp: DspMode; words: string }[] = [
  { dsp: "lle", words: "LLE (exact DSP code, slower)" },
  {
    dsp: "hle",
    words: "HLE (stand-in, fast): calls skip the phone's speech codec, recordings are silent",
  },
];

/** The page's DSP where nothing says otherwise (`../../core/dsp.ts`'s). */
export { DEFAULT_DSP };

const SHORT: Record<DspMode, string> = { hle: "HLE", lle: "LLE" };

/** What each is, where nothing stands beside it to compare it with: a phone that has the one alone, and Status. */
export const DSP_NAME: Record<DspMode, string> = { lle: "LLE (exact DSP code)", hle: "HLE (stand-in)" };

/** The DSP row's words where the phone's image does not run fully with the DSP chosen (the factory's
 *  `DieSupport.runs_fully_with`, via `runsFullyOf`): it runs but does not reach the network, and which DSP to use
 *  instead. Null where it runs fully, or where the table says nothing. */
export function notFullyWords(dsp: DspMode, runsFully: readonly string[] | null | undefined): string | null {
  if (!runsFully || runsFully.includes(dsp)) return null;
  const others = OFFERS.filter((o) => runsFully.includes(o.dsp)).map((o) => SHORT[o.dsp]);
  const fully = others.length === 0 ? "" : ` Use ${others.join(" or ")}.`;
  return `No network with ${SHORT[dsp]}.${fully}`;
}

/** About's and the status bar's name for the phone's own DSP code while it runs (`DSP_RUNNING`); null for HLE. */
export function running(d: DspMode): string | null {
  return DSP_RUNNING[d];
}

/** A line of the LLE note: what its network does. */
export const LLE_NETWORK = "With LLE, calls, text messages and browsing work.";

/** The launcher's note with LLE chosen, a line each; `alone`: the phone has no other. */
export const lleNote = (alone: boolean): readonly string[] => [
  alone ? "About 1.8 MB to download." : "About 1.8 MB to download (HLE less).",
  "A busy DSP slows the phone and breaks up its sound; Captured sounds keeps clean copies.",
  LLE_NETWORK,
  "The recorder and voice tags work.",
];

/** The core's phone title in the page's words: an em dash for `--`, without the leading program name (the top bar shows
 *  the wordmark; the window adds the name). */
export function phoneTitle(title: string): string {
  return dashes(title.replace(/^ngfxe -- /, ""));
}

/** `phone`'s title with how fast it runs: paused, or its speed in % of real time (none before it is measured, and none
 *  once the phone has failed). */
export function titleOf(
  title: string,
  { state, status }: { state: PhoneState; status: Pick<PhoneStatus, "paused" | "fast"> },
  speed_pct: number,
): string {
  const speed = failed(state)
    ? ""
    : status.paused
      ? " · paused"
      : speed_pct === 0
        ? ""
        : ` · ${pctSaid({ speed_pct, fast: status.fast })} %`;
  return `${phoneTitle(title)}${speed}`;
}

/** A sound kept whole in LLE mode (the web core's `takes`): `sound-lle-YYYYMMDD-HHMMSS.wav`. */
export function isTake(name: string): boolean {
  return /^sound-lle-[\w-]+\.wav$/.test(name);
}

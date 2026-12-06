// SPDX-License-Identifier: MPL-2.0
// The running phone's state in one word and tone, as the top bar's badge, the status bar's first words and the phone
// sheet's head say it.

import type { PhoneSession } from "../../../store/store";

/** The phone's state: Running, Paused, Starting, or Stopped by a failure. */
type PhoneStateWords = "Running" | "Paused" | "Starting" | "Stopped";

/** The tone each state is said in (the kit's `PanelHeader`'s live, warn, quiet; a failure's error). */
export const STATE_TONE: Record<PhoneStateWords, "live" | "warn" | "quiet" | "error"> = {
  Running: "live",
  Paused: "warn",
  Starting: "quiet",
  Stopped: "error",
};

export function phoneState(phone: Pick<PhoneSession, "state" | "status">): PhoneStateWords {
  const st = phone.state;
  if (typeof st === "object") return "Stopped";
  if (st === "opening") return "Starting";
  return phone.status.paused ? "Paused" : "Running";
}

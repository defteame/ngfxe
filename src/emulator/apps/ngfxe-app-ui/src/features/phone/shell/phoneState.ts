// SPDX-License-Identifier: MPL-2.0
// The running phone's state in a word or two and a tone, as the top bar's badge, the status bar's first words and the
// phone sheet's head say it.

import { batteryNote } from "../../../model/status/emptyBattery";
import { useApp } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";

/** The phone's state: Running, Paused, Starting, Switching off (*Switch on or off* pressed, the phone still on), Off
 *  (switched off after it was on, the machine or the phone's own
 *  processors running on, dark with its battery too empty to start, its charger in or
 *  not, or off for a change of its memory card), or Stopped by a failure. */
type PhoneStateWords = "Running" | "Paused" | "Starting" | "Switching off…" | "Off" | "Stopped";

/** The tone each state is said in (the kit's `PanelHeader`'s live, warn, quiet; a failure's error). */
export const STATE_TONE: Record<PhoneStateWords, "live" | "warn" | "quiet" | "error"> = {
  Running: "live",
  Paused: "warn",
  Starting: "quiet",
  "Switching off…": "warn",
  Off: "quiet",
  Stopped: "error",
};

/** The state of `phone` at `guest_ms` of the machine's time. */
export function phoneState(
  phone: Pick<PhoneSession, "state" | "status" | "poweringOff" | "wasOn" | "off" | "startAsk">,
  guest_ms: number,
): PhoneStateWords {
  const st = phone.state;
  if (typeof st === "object") return "Stopped";
  // off for its card: the close of the session before may be said meanwhile
  if (phone.off === true && (st === "opening" || st === "closed")) return "Off";
  if (st === "opening") return "Starting";
  if (phone.poweringOff != null && phone.status.powered) return "Switching off…";
  if (phone.wasOn === true && !phone.status.powered) return "Off";
  if (batteryNote(phone.status, guest_ms, phone.startAsk) !== null) return "Off";
  return phone.status.paused ? "Paused" : "Running";
}

/** The running phone's state, drawn again only as the word changes (null: no phone). */
export function usePhoneState(phone: PhoneSession): PhoneStateWords;
export function usePhoneState(phone: PhoneSession | null): PhoneStateWords | null;
export function usePhoneState(phone: PhoneSession | null): PhoneStateWords | null {
  return useApp((s) => (phone === null ? null : phoneState(phone, s.pulse.guest_ms)));
}

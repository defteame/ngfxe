// SPDX-License-Identifier: MPL-2.0
// The running phone's power key in words: what it switches (the whole phone, by itself or through a list of the
// phone's own, or a communicator's telephone alone, the rest of it running on either way), what it is switching now, and
// why it can do nothing in the position shown.

import type { Face, PowerKey } from "../../core/types";
import { nextMove, shownPose } from "./views";

/** The key's command, by what it switches. */
export const POWER_WORDS: Readonly<Record<PowerKey, string>> = {
  phone: "Switch on or off",
  telephone: "Telephone on or off",
  list: "Switch on or off",
};

/** Said as the telephone is being switched, until it is. */
export function telephoneTurns(on: boolean): string {
  return `Switching the telephone ${on ? "on" : "off"}…`;
}

/** Said as the key is held on a phone it opens a list of (`Face.power_key`): on, the phone waits for a person's choice
 *  there; off, it comes back. */
export function listTurns(on: boolean): string {
  return on ? "The phone shows a list: switch it off there" : "Switching the phone on…";
}

/** What the power key is switching now, as its command says it meanwhile; null where nothing. */
export function powerTurns(phone: {
  poweringOff?: number | null;
  telephoneTo?: { on: boolean } | null;
}): string | null {
  if (phone.poweringOff != null) return "Switching off…";
  return phone.telephoneTo == null ? null : telephoneTurns(phone.telephoneTo.on);
}

/** Why the power key does nothing in the position shown: the phone's software leaves it unanswered there
 *  (`FacePose.unanswered`), so the phone is moved first (*Close the phone first*). Null where it answers. */
export function powerWaits(phone: {
  face: Pick<Face, "poses" | "functions">;
  pose?: number | undefined;
}): string | null {
  const { poses, functions } = phone.face;
  const unanswered = poses[shownPose(phone)]?.unanswered ?? [];
  if (!unanswered.some((k) => functions[k]?.includes("power"))) return null;
  const move = nextMove(phone);
  return move === null ? "Not in this position" : `${move.title} first`;
}

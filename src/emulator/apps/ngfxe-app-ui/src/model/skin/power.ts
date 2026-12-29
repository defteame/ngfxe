// SPDX-License-Identifier: MPL-2.0
// The running phone's power key in words: what it switches (the whole phone, or a communicator's telephone alone, the
// rest of it running on either way), what it is switching now, and why it can do nothing in the position shown.

import type { Face } from "../../core/types";
import { powerKeyOf } from "./keys";
import { moveFirst, shownPose } from "./views";

/** What the power key of a phone does, the commands for it: held as long as the phone's software asks for (its board says
 *  how long), and a tap of it. */
export function powerActs(phone: {
  face: Pick<Face, "functions" | "power_key">;
}): readonly { readonly id: "power" | "power-tap"; readonly words: string }[] {
  const key = powerKeyOf(phone.face);
  if (key === null) return [];
  return [
    { id: "power", words: key === "telephone" ? "Telephone on or off" : "Switch on or off" },
    { id: "power-tap", words: "Tap the power key (Profiles)" },
  ];
}

/** Said as the telephone is being switched, until it is. */
function telephoneTurns(on: boolean): string {
  return `Switching the telephone ${on ? "on" : "off"}…`;
}

/** What is said of a telephone that is being switched; null where none is. */
export function telephoneBeing(phone: { telephoneTo?: { on: boolean } | null | undefined }): string | null {
  return phone.telephoneTo == null ? null : telephoneTurns(phone.telephoneTo.on);
}

/** What the power key is switching now, as its command says it meanwhile; null where nothing. */
export function powerTurns(phone: {
  poweringOff?: number | null;
  telephoneTo?: { on: boolean } | null | undefined;
}): string | null {
  return phone.poweringOff != null ? "Switching off…" : telephoneBeing(phone);
}

/** Why the power key does nothing in the position shown: the phone's software leaves it unanswered there
 *  (`FacePose.unanswered`), so the phone is moved first (*Close lid first*). Null where it answers. */
export function powerWaits(phone: {
  face: Pick<Face, "poses" | "functions">;
  pose?: number | undefined;
}): string | null {
  const { poses, functions } = phone.face;
  const unanswered = poses[shownPose(phone)]?.unanswered ?? [];
  return unanswered.some((k) => functions[k]?.includes("power")) ? moveFirst(phone) : null;
}

/** Whether the phone runs with its telephone off, its cover display dark for it, and its power key would switch it on. */
export function telephoneDark(phone: {
  state: unknown;
  status: { powered: boolean; telephone?: boolean | null | undefined };
  telephoneTo?: { on: boolean } | null | undefined;
  face: Face;
  pose?: number | undefined;
}): boolean {
  return (
    phone.state === "running" &&
    phone.status.powered &&
    phone.status.telephone === false &&
    phone.telephoneTo == null &&
    powerKeyOf(phone.face) === "telephone" &&
    powerWaits(phone) === null
  );
}

/** How far a phone's start is, percent, where it says so itself, by its own time: its displays stay dark for most of it.
 *  Null where none runs, on a phone that shows its start on its display, and once the display in sight has its first
 *  picture. */
export function startOf(phone: {
  state: unknown;
  status: { powered: boolean; drawn: boolean; starting?: number | null | undefined };
}): number | null {
  const { starting, drawn } = phone.status;
  if (phone.state !== "running" || drawn || starting == null) return null;
  return Math.min(100, Math.max(0, Math.floor(starting / 10)));
}

/** What is said meanwhile. */
export const STARTS = "The phone is starting";

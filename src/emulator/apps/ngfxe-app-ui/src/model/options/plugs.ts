// SPDX-License-Identifier: MPL-2.0
// The plugs a phone keeps (`PhoneOptions::kept_plug`): charger, basic headset, the SIM card in its holder, and the
// accessory on the Pop-Port's line; the Pop-Port's one choice (none, the basic headset or an identified accessory) over
// the two options that keep it. Each is a Live row: a change on the running phone (by row, menu or the phone's
// keys) is kept in its options, and the core puts it back at the next start from memory or image (a snapshot holds its
// own).

import type { Face, PhoneOptions, PhoneStatus } from "../../core/types";
import { keyDown } from "../status/status";

/** The plugs of a phone's options. */
type Plugs = Pick<PhoneOptions, "charger" | "headset" | "sim_holder" | "pop_port">;

/** The face's Pop-Port index among its connectors, or -1. */
function popPortAt(face: Face): number {
  return face.connectors.findIndex((c) => c.kind === "pop-port");
}

/** The accessory on the Pop-Port's line now, by id (the status's `attached`), or "" for none. */
export function onLine(face: Face, s: PhoneStatus): string {
  const i = popPortAt(face);
  const a = i < 0 ? null : (s.attached[i] ?? null);
  return a !== null && face.connectors[i]?.options.some((o) => o.identified && o.id === a) === true ? a : "";
}

/** The plugs as the running phone has them. */
export function plugsOf(face: Face, s: PhoneStatus): Plugs {
  return { charger: s.charger, headset: s.headset, sim_holder: s.sim !== "out", pop_port: onLine(face, s) };
}

/** The plugs the options keep. */
export function keptOf(o: PhoneOptions): Plugs {
  return { charger: o.charger, headset: o.headset, sim_holder: o.sim_holder, pop_port: o.pop_port };
}

function samePlugs(a: Plugs, b: Plugs): boolean {
  return (
    a.charger === b.charger && a.headset === b.headset && a.sim_holder === b.sim_holder && a.pop_port === b.pop_port
  );
}

/** What the options keep after the running phone's plugs went from `was` to `now`: the new plugs where they changed and
 *  differ from what is kept, else null. A status that did not move them keeps nothing, so the first reports (before the
 *  start restores the kept plugs) change nothing. */
export function keptAfter(face: Face, was: PhoneStatus, now: PhoneStatus, kept: PhoneOptions): Plugs | null {
  const before = plugsOf(face, was);
  const after = plugsOf(face, now);
  return samePlugs(before, after) || samePlugs(after, keptOf(kept)) ? null : after;
}

/** Whether the accessory a plug key carries at a `kind` connector is in: by the status while the phone runs, else by
 *  the options. The Pop-Port's are its one choice (`popPortNow`, `popPortChoiceOf`). */
export function pinIn(kind: string, s: PhoneStatus | null, o: PhoneOptions): boolean {
  switch (kind) {
    case "dc-jack":
      return s ? s.charger : o.charger;
    case "headset-jack":
      return s ? s.headset : o.headset;
    case "sim-holder":
      return s ? s.sim === "in" : o.sim_holder;
    default:
      return false;
  }
}

/** The basic headset among the Pop-Port's choices (no identity: plugged in by its key while the phone runs). */
export const BASIC_HEADSET = "headset";

/** The identified headset's id: its own button is no hook key, so the headset's button works with the basic one only. */
const IDENTIFIED_HEADSET = "identified-headset";

/** The Pop-Port's one choice as the options keep it: none (""), the basic headset, or an identified accessory's id. */
export function popPortChoiceOf(o: Pick<PhoneOptions, "headset" | "pop_port">): string {
  return o.pop_port !== "" ? o.pop_port : o.headset ? BASIC_HEADSET : "";
}

/** The options a Pop-Port choice keeps: one thing in the socket at a time. */
export function popPortOptions(choice: string): Pick<PhoneOptions, "headset" | "pop_port"> {
  if (choice === "") return { headset: false, pop_port: "" };
  if (choice === BASIC_HEADSET) return { headset: true, pop_port: "" };
  return { headset: false, pop_port: choice };
}

/** The Pop-Port's choice as the running phone has it: the identified accessory on the line, else the basic headset where
 *  it is in. */
export function popPortNow(face: Face, s: PhoneStatus): string {
  const line = onLine(face, s);
  return line !== "" ? line : s.headset ? BASIC_HEADSET : "";
}

/** The accessories plugged in or pulled out (each a toggle, the core's `plug`) that take the running phone's Pop-Port to
 *  `want`: what is there and not wanted pulled first; an identified accessory put on the line takes the place of
 *  another there. */
export function popPortSteps(face: Face, s: PhoneStatus, want: string): string[] {
  const line = onLine(face, s);
  const steps: string[] = [];
  if (s.headset && want !== BASIC_HEADSET) steps.push(BASIC_HEADSET);
  if (line !== "" && line !== want && (want === "" || want === BASIC_HEADSET)) steps.push(line);
  if (want === BASIC_HEADSET && !s.headset) steps.push(BASIC_HEADSET);
  if (want !== "" && want !== BASIC_HEADSET && want !== line) steps.push(want);
  return steps;
}

/** Whether the identified headset is on the Pop-Port's line: the headset's button, the hook key, works with the basic
 *  headset only (on the 6220's 06.34 a call is answered by it with the basic one in, not with the identified one). */
export function identifiedHeadsetOn(face: Face, s: PhoneStatus): boolean {
  return onLine(face, s) === IDENTIFIED_HEADSET;
}

/** Whether a phone key (no plug's) is down: the press the phone notices a pulled-out identified accessory at. */
export function keyPressed(face: Face, s: Pick<PhoneStatus, "keys_down">): boolean {
  return face.kinds.some((kind, i) => kind !== "plug" && keyDown(s, i));
}

/** The option a `kind` connector's row keeps (the Pop-Port's: `popPortOptions`). */
export function pinField(kind: string): "charger" | "headset" | "sim_holder" | null {
  switch (kind) {
    case "dc-jack":
      return "charger";
    case "headset-jack":
      return "headset";
    case "sim-holder":
      return "sim_holder";
    default:
      return null;
  }
}

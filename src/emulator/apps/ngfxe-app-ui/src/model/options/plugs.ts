// SPDX-License-Identifier: MPL-2.0
// The plugs a phone keeps (`PhoneOptions::kept_plug`): charger, basic headset, USB cable, the SIM card in its holder,
// and the accessory on the Pop-Port's line; the Pop-Port's one choice (none, the basic headset, the USB cable or an
// identified accessory) over the three options that keep it. Each is a Live row: a change on the running phone (by row,
// menu or the phone's keys) is kept in its options, and the core puts it back at the next start from memory or image (a
// snapshot holds its own).

import type { Face, PhoneOptions } from "../../core/types";
import type { Pulse, SteadyStatus } from "../status/pulse";

/** The plugs of a phone's options. */
type Plugs = Pick<PhoneOptions, "charger" | "headset" | "usb_cable" | "sim_holder" | "pop_port">;

/** The options the Pop-Port's one choice is kept in. */
export type PopPortOptions = Pick<PhoneOptions, "headset" | "usb_cable" | "pop_port">;

/** The face's Pop-Port index among its connectors, or -1. */
function popPortAt(face: Face): number {
  return face.connectors.findIndex((c) => c.kind === "pop-port");
}

/** The accessory on the Pop-Port's line now, by id (the status's `attached`), or "" for none. */
export function onLine(face: Face, s: SteadyStatus): string {
  const i = popPortAt(face);
  const a = i < 0 ? null : (s.attached[i] ?? null);
  return a !== null && face.connectors[i]?.options.some((o) => o.identified && o.id === a) === true ? a : "";
}

/** The plugs as the running phone has them. */
export function plugsOf(face: Face, s: SteadyStatus): Plugs {
  return {
    charger: s.charger,
    headset: s.headset,
    usb_cable: s.usb_cable,
    sim_holder: s.sim !== "out",
    pop_port: onLine(face, s),
  };
}

/** The plugs the options keep. */
export function keptOf(o: PhoneOptions): Plugs {
  return {
    charger: o.charger,
    headset: o.headset,
    usb_cable: o.usb_cable,
    sim_holder: o.sim_holder,
    pop_port: o.pop_port,
  };
}

function samePlugs(a: Plugs, b: Plugs): boolean {
  return (
    a.charger === b.charger &&
    a.headset === b.headset &&
    a.usb_cable === b.usb_cable &&
    a.sim_holder === b.sim_holder &&
    a.pop_port === b.pop_port
  );
}

/** What the options keep after the running phone's plugs went from `was` to `now`: the new plugs where they changed and
 *  differ from what is kept, else null. A status that did not move them keeps nothing, so the first reports (before the
 *  start restores the kept plugs) change nothing. */
export function keptAfter(face: Face, was: SteadyStatus, now: SteadyStatus, kept: PhoneOptions): Plugs | null {
  const before = plugsOf(face, was);
  const after = plugsOf(face, now);
  return samePlugs(before, after) || samePlugs(after, keptOf(kept)) ? null : after;
}

/** Whether the accessory a plug key carries at a `kind` connector is in: by the status while the phone runs, else by
 *  the options. The Pop-Port's are its one choice (`popPortNow`, `popPortChoiceOf`). */
export function pinIn(kind: string, s: SteadyStatus | null, o: PhoneOptions): boolean {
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

/** The USB cable among them, a PC at its other end (plugged in by its key too). */
export const USB_CABLE = "usb-cable";

/** The Pop-Port's accessories without an identity: what plugs each in is a key, what keeps it an option of its own. */
const BY_KEY = [
  { id: BASIC_HEADSET, field: "headset" },
  { id: USB_CABLE, field: "usb_cable" },
] as const;

/** Whether `id` is one of the Pop-Port's accessories a plug key carries. */
const isByKey = (id: string): boolean => BY_KEY.some((a) => a.id === id);

/** The accessory a plug key carries that is in the Pop-Port, or "" for none. */
function byKeyIn(o: Pick<PhoneOptions, "headset" | "usb_cable">): string {
  return BY_KEY.find((a) => o[a.field])?.id ?? "";
}

/** The identified accessories with a button of their own, which the hook key presses as it does the basic headset's. */
const WITH_BUTTON: readonly string[] = ["identified-headset", "loopset", "music-stand"];

/** The Pop-Port's one choice as the options keep it: none (""), the basic headset, the USB cable, or an identified
 *  accessory's id. */
export function popPortChoiceOf(o: PopPortOptions): string {
  return o.pop_port !== "" ? o.pop_port : byKeyIn(o);
}

/** The options a Pop-Port choice keeps: one thing in the socket at a time. */
export function popPortOptions(choice: string): PopPortOptions {
  return {
    headset: choice === BASIC_HEADSET,
    usb_cable: choice === USB_CABLE,
    pop_port: isByKey(choice) ? "" : choice,
  };
}

/** The Pop-Port's choice as the running phone has it: the identified accessory on the line, else the basic headset or
 *  the USB cable where it is in. */
export function popPortNow(face: Face, s: SteadyStatus): string {
  const line = onLine(face, s);
  return line !== "" ? line : byKeyIn(s);
}

/** What takes the running phone's Pop-Port to `want` (each a toggle, the core's `plug`): `out`, what is there and not
 *  wanted, pulled out; `into`, what is put in once the port has been free for [[POP_PORT_FREE_MS]], or at once where
 *  nothing came out (null: nothing, or it is in already). */
export function popPortSteps(face: Face, s: SteadyStatus, want: string): { out: string[]; into: string | null } {
  const line = onLine(face, s);
  const out: string[] = [];
  for (const a of BY_KEY) if (s[a.field] && want !== a.id) out.push(a.id);
  if (line !== "" && line !== want) out.push(line);
  const there = BY_KEY.some((a) => a.id === want && s[a.field]) || want === line;
  return { out, into: want === "" || there ? null : want };
}

/** How long the Pop-Port stays free between what is pulled out and what is put in its place, ms of the phone's time. In
 *  no time the phones notice neither and keep the first one's icon; after 0.3 s every phone names the second. */
export const POP_PORT_FREE_MS = 500;

/** What waits to be put in the Pop-Port, and since when the port is free (the phone's time; null: not seen free yet). */
export interface PopPortNext {
  accessory: string;
  since: number | null;
}

/** What waits, after the running phone's `s`: `next` still (`since` as `s` shows the port free), or null once it is to be
 *  put in. */
export function popPortWaits(
  face: Face,
  s: SteadyStatus & Pick<Pulse, "guest_ms">,
  next: PopPortNext,
): PopPortNext | null {
  if (popPortNow(face, s) !== "") return next;
  if (next.since === null) return { ...next, since: s.guest_ms };
  return s.guest_ms - next.since >= POP_PORT_FREE_MS ? null : next;
}

/** Whether the headset's button, the hook key, has something to press: the basic headset, or an identified accessory
 *  with a button of its own. */
export function buttonIn(face: Face, s: SteadyStatus): boolean {
  return s.headset || WITH_BUTTON.includes(onLine(face, s));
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

// SPDX-License-Identifier: MPL-2.0
// A phone that stays dark because its battery is too empty: it shows nothing at all, so the page says why
// (`../../features/phone/stage/EmptyBattery.tsx`). Read from what the machine reports, the same for every phone, its
// battery under what a phone starts at:
//
// - `empty`: it was asked to start (its session began with a start, or its power key was held while it was dark) or its
//   charger was pulled out before it showed anything, it is off, and no charger is in;
// - `charging`: a charger is in, and it has drawn no picture yet. A phone takes most of a minute to its first one, its
//   own battery as it charges.

import type { Face, PhoneCommand, PhoneStatus, RestartFrom } from "../../core/types";
import { keyDown } from "./status";

/** The charge a phone starts at, ‰: at 3 % every phone the app runs starts, at 2 % some switch themselves off again
 *  at once. */
export const STARTS_AT = 30;

/** How long the power key is held to ask a phone that is off to start, ms of the machine's time (a tap asks nothing). */
export const ASK_MS = 500;

/** How long after it was asked a phone may still be dark on its way up, ms of the machine's time. */
export const DARK_MS = 1_500;

/** On for this long after it was asked, a phone has started, ms of the machine's time: off after that, it switched
 *  itself off or was switched off, which it shows itself. */
export const STARTED_MS = 10_000;

/** How long after it was asked a phone that is off is on its way up, ms of the machine's time. */
export const WAKES_MS = 5_000;

/** Where the asking stands, in the machine's time (`PhoneStatus.guest_ms`). */
export interface StartAsk {
  /** When the power key went down on the phone while it was off; null: it isn't held. */
  held: number | null;
  /** When the phone was asked to start last, or its charger pulled out while it was dark; null: neither, or it has
   *  started since, or shows that it charges. */
  asked: number | null;
  /** Its charger came in while it was off with its battery empty, or was in while it was dark, and no key was pressed
   *  since: it charges and isn't on, which its status alone doesn't say (`powered` either way). */
  charges: boolean;
}

/** The asking as a session opens (`from`: what it goes on from): one that starts the phone asks it; one that goes on
 *  from a snapshot leaves a phone that was off in it off. */
export function startAsked(from?: RestartFrom): StartAsk {
  return { held: null, asked: from === undefined || from === "kept" ? 0 : null, charges: false };
}

/** Whether a phone that was on and is off was asked to start a moment ago, at `guest_ms` of the machine's time: by its
 *  power key, held long enough or let go since, or by a button of the page at `pressed` (null: none was). Its
 *  session's own start, at 0, is over. */
export function wakes(ask: StartAsk | undefined, pressed: number | null, guest_ms: number): boolean {
  const since = (at: number | null | undefined) => (at == null || at === 0 || at > guest_ms ? null : guest_ms - at);
  const held = since(ask?.held);
  if (held !== null) return held >= ASK_MS;
  return [since(ask?.asked), since(pressed)].some((ms) => ms !== null && ms < WAKES_MS);
}

type Battery = Pick<PhoneStatus, "battery_cell" | "battery_permille">;
type Seen = Pick<PhoneStatus, "powered" | "drawn" | "charger" | "guest_ms" | "keys_down"> & Battery;

/** Whether the phone's battery holds less than a phone starts at; never one that doesn't drain. */
const tooEmpty = (s: Battery) => s.battery_cell && s.battery_permille < STARTS_AT;

function powerDown(face: Pick<Face, "functions">, s: Seen): boolean {
  return face.functions.some((of, i) => of.includes("power") && keyDown(s, i));
}

/** The asking after the report `now`, the one before it `was`; the same object where nothing changed. */
export function askAfter(face: Pick<Face, "functions">, was: Seen, now: Seen, ask: StartAsk): StartAsk {
  const down = powerDown(face, now);
  let { held, asked, charges } = ask;
  if (down && !powerDown(face, was)) {
    // pressed on a phone that shows something: to switch it off, or for its own menu
    if (was.powered && was.drawn) asked = null;
    else held = now.guest_ms;
  } else if (!down && held !== null) {
    if (asked !== null || now.guest_ms - held >= ASK_MS) asked = now.guest_ms;
    held = null;
  }
  // the charger pulled out of a phone that showed nothing yet: it was to charge, and stays dark
  if (was.charger && !now.charger && !was.drawn) asked ??= now.guest_ms;
  if (asked !== null && now.powered && now.drawn && (now.charger || now.guest_ms - asked >= STARTED_MS)) asked = null;
  if (!now.charger || now.keys_down.length > 0) charges = false;
  // not in the first moment of a session: its own start may hold the power key
  else if (!was.charger && !was.powered && was.guest_ms >= DARK_MS && tooEmpty(now)) charges = true;
  else if (batteryNote(now, now.guest_ms, undefined) === "charging") charges = true;
  return held === ask.held && asked === ask.asked && charges === ask.charges ? ask : { held, asked, charges };
}

/** What is said of a dark phone's battery (the file's comment); null: nothing. */
export type BatteryNote = "empty" | "charging" | null;

/** What is said of the phone `s` at `guest_ms` of the machine's time, asked to start as `ask` has it. */
export function batteryNote(
  s: Pick<PhoneStatus, "powered" | "drawn" | "charger"> & Battery,
  guest_ms: number,
  ask: StartAsk | undefined,
): BatteryNote {
  if (!tooEmpty(s)) return null;
  // not in the first moment of a session, whose phone may be on its way up
  if (s.charger) return s.drawn || guest_ms < DARK_MS ? null : "charging";
  const asked = ask?.asked ?? null;
  if (asked === null || ask?.held !== null || s.powered) return null;
  return guest_ms - asked >= DARK_MS ? "empty" : null;
}

/** Whether a phone that only charges can be switched on by now: it shows its battery, which holds what a phone starts
 *  at. */
export const chargedEnough = (s: Pick<PhoneStatus, "drawn"> & Battery, ask: StartAsk | undefined): boolean =>
  ask?.charges === true && s.drawn && !tooEmpty(s);

/** What plugs the charger into the phone; null for a phone without a charger's socket. */
export function plugCharger(face: Pick<Face, "connectors">): PhoneCommand | null {
  for (const c of face.connectors) {
    const charger = c.kind === "dc-jack" ? c.options[0] : undefined;
    if (charger !== undefined) return { cmd: "plug", connector: c.id, accessory: charger.id };
  }
  return null;
}

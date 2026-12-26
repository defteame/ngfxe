// SPDX-License-Identifier: MPL-2.0
// A phone asked to start that stays dark because its battery is too empty for it: a phone then shows nothing at all, so
// the page says it (`../../features/phone/stage/EmptyBattery.tsx`). Read from what the machine reports, the same for
// every phone: it was asked (its session began with a start, or its power key was held while it was off), it is off, no
// charger is in, and its battery stands under what a phone starts at.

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

/** Where the asking stands, in the machine's time (`PhoneStatus.guest_ms`). */
export interface StartAsk {
  /** When the power key went down on the phone while it was off; null: it isn't held. */
  held: number | null;
  /** When the phone was asked to start last; null: not asked, or it has started since, or a charger came in. */
  asked: number | null;
}

/** The asking as a session opens (`from`: what it goes on from): one that starts the phone asks it; one that goes on
 *  from a snapshot leaves a phone that was off in it off. */
export function startAsked(from?: RestartFrom): StartAsk {
  return { held: null, asked: from === undefined || from === "kept" ? 0 : null };
}

type Seen = Pick<PhoneStatus, "powered" | "charger" | "guest_ms" | "keys_down">;

function powerDown(face: Pick<Face, "functions">, s: Seen): boolean {
  return face.functions.some((of, i) => of.includes("power") && keyDown(s, i));
}

/** The asking after the report `now`, the one before it `was`; the same object where nothing changed. */
export function askAfter(face: Pick<Face, "functions">, was: Seen, now: Seen, ask: StartAsk): StartAsk {
  const down = powerDown(face, now);
  let { held, asked } = ask;
  if (down && !powerDown(face, was)) {
    // pressed on a phone that is on: to switch it off, or for its own menu
    if (was.powered) asked = null;
    else held = now.guest_ms;
  } else if (!down && held !== null) {
    if (asked !== null || now.guest_ms - held >= ASK_MS) asked = now.guest_ms;
    held = null;
  }
  if (now.charger || (asked !== null && now.powered && now.guest_ms - asked >= STARTED_MS)) asked = null;
  return held === ask.held && asked === ask.asked ? ask : { held, asked };
}

/** The phone was asked to start and stays dark, its battery too empty for it. */
export function batteryEmpty(
  s: Pick<PhoneStatus, "powered" | "charger" | "guest_ms" | "battery_cell" | "battery_permille">,
  ask: StartAsk | undefined,
): boolean {
  const asked = ask?.asked ?? null;
  if (asked === null || ask?.held !== null) return false;
  if (s.powered || s.charger || !s.battery_cell || s.battery_permille >= STARTS_AT) return false;
  return s.guest_ms - asked >= DARK_MS;
}

/** What plugs the charger into the phone; null for a phone without a charger's socket. */
export function plugCharger(face: Pick<Face, "connectors">): PhoneCommand | null {
  for (const c of face.connectors) {
    const charger = c.kind === "dc-jack" ? c.options[0] : undefined;
    if (charger !== undefined) return { cmd: "plug", connector: c.id, accessory: charger.id };
  }
  return null;
}

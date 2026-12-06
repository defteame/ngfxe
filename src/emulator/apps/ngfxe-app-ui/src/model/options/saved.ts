// SPDX-License-Identifier: MPL-2.0
// A Configure sheet's Save, until the core's listing carries its options (`../../store/phones.ts`'s `saveConfig` starts
// one; the store's listing and notices end it). A listing the core made before it kept the options can arrive after the
// Save and would take them back, so until a listing carries them the library shows the saved options over the core's
// (`overSaved`) and Start uses them. A Save ends as:
//
// - kept: a listing carries the options (`sameOptions`);
// - failed: an `options_not_kept` notice names that phone (other errors end none); the library shows the core's again;
// - elsewhere: a listing carries neither the saved nor any earlier options (another tab or the phone wrote them), or
//   the phone closed here because another tab took it over; the listing wins;
// - replaced: a later Save of the same phone;
// - last: after a start or stop here, a listing carries neither; the listing wins;
// - gone: the phone is not listed.
//
// A listing with the earlier options ends nothing. No Save waits for ever: Save asks for a listing at once, and a
// phone's start writes its options. A listing whose options the core could not read (it lists the defaults) ends a Save
// as elsewhere.

import { POP_PORT_LINE } from "@ngfxe/core";

import type { Library, PhoneOptions } from "../../core/types";
import { defaultOptions } from "./options";

/** Options as the core lists them once kept: every field (defaults for a missing one), the views a set (their order is
 *  no one's choice), no Pop-Port line. */
export function normalOptions(o: Partial<PhoneOptions>): PhoneOptions {
  const n = { ...defaultOptions(), ...o };
  return { ...n, views: [...n.views].sort(), pop_port: n.pop_port === POP_PORT_LINE ? "" : n.pop_port };
}

/** The same options as the core keeps them (`normalOptions`). */
export function sameOptions(a: Partial<PhoneOptions>, b: Partial<PhoneOptions>): boolean {
  const key = (o: Partial<PhoneOptions>) => {
    const n = normalOptions(o);
    return JSON.stringify(
      Object.keys(n)
        .sort()
        .map((k) => [k, n[k as keyof PhoneOptions]]),
    );
  };
  return key(a) === key(b);
}

/** A Save the core's listing has not carried yet. */
export interface Saved {
  options: PhoneOptions;
  /** What the core may still list for the phone from before it kept them: the options shown before the first Save, and
   *  each replaced Save's. */
  before: PhoneOptions[];
  /** What the core last listed for the phone, shown again if the Save fails (null: none of its own). */
  listed: PhoneOptions | null;
  /** The phone started or stopped since (an ending not the Save's own is then "last"). */
  last: boolean;
}

/** The Saves waiting, by phone. */
export type SavedOf = Readonly<Record<string, Saved>>;

/** How a Save ended (see the module head). */
export type SavedEnd = "kept" | "failed" | "elsewhere" | "last" | "gone";

/** A phone's own options in a listing (null: none of its own). */
function ownOf(lib: Library, key: string): PhoneOptions | null {
  return lib.options.find(([k]) => k === key)?.[1] ?? null;
}

/** A Save of `key`'s `options`, with `shown` on the page and `own` last listed (null: none of its own). A later Save
 *  replaces the one before, whose options join what the core may still list. */
export function save(
  of: SavedOf,
  key: string,
  options: PhoneOptions,
  shown: PhoneOptions,
  own: PhoneOptions | null,
): SavedOf {
  const was = of[key];
  return {
    ...of,
    [key]: was
      ? { options: { ...options }, before: [...was.before, was.options], listed: was.listed, last: false }
      : { options: { ...options }, before: [{ ...shown }], listed: own && { ...own }, last: false },
  };
}

/** The phone `key` started or stopped here: its waiting Save ends, as "last", at a listing with neither its options nor
 *  any earlier ones. */
export function startedOrStopped(of: SavedOf, key: string): SavedOf {
  const was = of[key];
  return was ? { ...of, [key]: { ...was, last: true } } : of;
}

/** A listing over the waiting Saves: those it ends and how, and the library to show (the listing, with each waiting
 *  Save's options over its phone's). */
export function listed(of: SavedOf, lib: Library): { of: SavedOf; ended: [string, SavedEnd][]; lib: Library } {
  const waiting: Record<string, Saved> = {};
  const ended: [string, SavedEnd][] = [];
  for (const [key, s] of Object.entries(of)) {
    if (!lib.phones.some((p) => p.key === key)) {
      ended.push([key, "gone"]);
      continue;
    }
    const own = ownOf(lib, key);
    const now = own ?? lib.defaults;
    if (sameOptions(now, s.options)) ended.push([key, "kept"]);
    else if (!s.before.some((b) => sameOptions(now, b))) ended.push([key, s.last ? "last" : "elsewhere"]);
    // made before the core kept the Save: it ends nothing
    else waiting[key] = { ...s, listed: own && { ...own } };
  }
  return { of: waiting, ended, lib: overSaved(lib, waiting) };
}

/** The core could not keep `key`'s options (`options_not_kept`): its waiting Save ends as failed and the library shows
 *  the core's last listing for it again. */
export function failed(
  of: SavedOf,
  key: string,
  lib: Library | null,
): { of: SavedOf; ended: boolean; lib: Library | null } {
  return dropped(of, key, lib);
}

/** The phone `key` closed here because another tab took it over (that tab writes its own options): its waiting Save
 *  ends as elsewhere and the next listing stands. */
export function takenOver(
  of: SavedOf,
  key: string,
  lib: Library | null,
): { of: SavedOf; ended: boolean; lib: Library | null } {
  return dropped(of, key, lib);
}

/** `key`'s waiting Save ended: the library shows the core's last listing for the phone again. */
function dropped(of: SavedOf, key: string, lib: Library | null): { of: SavedOf; ended: boolean; lib: Library | null } {
  const s = of[key];
  if (!s) return { of, ended: false, lib };
  const rest = Object.fromEntries(Object.entries(of).filter(([k]) => k !== key));
  const back: [string, PhoneOptions][] = s.listed ? [[key, { ...s.listed }]] : [];
  return {
    of: rest,
    ended: true,
    lib: lib && { ...lib, options: [...lib.options.filter(([k]) => k !== key), ...back] },
  };
}

/** The library with each waiting Save's options over its phone's. */
export function overSaved(lib: Library, of: SavedOf): Library {
  const keys = Object.keys(of);
  if (keys.length === 0) return lib;
  return {
    ...lib,
    options: [
      ...lib.options.filter(([k]) => !keys.includes(k)),
      ...keys.map((k) => [k, { ...(of[k]?.options ?? defaultOptions()) }] as [string, PhoneOptions]),
    ],
  };
}

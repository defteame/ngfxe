// SPDX-License-Identifier: MPL-2.0
// Where to allow a camera or microphone the browser blocked, by browser (`features/phone/stage/MediaNote.tsx` says it):
// the site's settings; or, in another browser app on iOS (each is WebKit in the app's own view), both the app in iOS
// Settings and the site in the app. With either off such an app refuses at once without asking; that refusal
// (`markUnasked`) is said as such, so Ask again never looks dead.

import { host } from "../../core/env";

/** The browser on iOS or iPadOS: Safari, or another app (named where its user agent says). */
export type IosBrowser = { kind: "safari" } | { kind: "app"; name: string | null };

/** iOS browser apps by their user agent tokens (also the install offer's list, `../pwa/offer.ts`). */
const APPS: readonly (readonly [RegExp, string])[] = [
  [/\bCriOS\//, "Chrome"],
  [/\bEdgiOS\//, "Edge"],
  [/\bFxiOS\//, "Firefox"],
  [/\b(OPiOS|OPT)\//, "Opera"],
  [/\bYaBrowser\//, "Yandex"],
  [/\bDuckDuckGo\//, "DuckDuckGo"],
  [/\bGSA\//, "Google"],
  [/\bInstagram\b/, "Instagram"],
  [/\b(FBAN|FBAV)\//, "Facebook"],
  [/\bLine\//, "LINE"],
];

/** The browser on iOS or iPadOS by its user agent (`maxTouchPoints`: iPadOS's Safari claims to be a Mac), or null. */
export function iosBrowser(ua: string, maxTouchPoints: number): IosBrowser | null {
  const ios = /\b(iPhone|iPad|iPod)\b/.test(ua) || (/\bMacintosh\b/.test(ua) && maxTouchPoints > 1);
  if (!ios) return null;
  for (const [token, name] of APPS) if (token.test(ua)) return { kind: "app", name };
  return /\bSafari\//.test(ua) && /\bVersion\//.test(ua) ? { kind: "safari" } : { kind: "app", name: null };
}

/** Where to allow a blocked kind (`label`: `Camera`, `Microphone`), as words after a colon (Chrome's place named: ⓘ by
 *  the address › Permissions). */
export function allowWhere(label: string, browser: IosBrowser | null): string {
  if (browser?.kind !== "app") return "allow it in site settings";
  const n = browser.name;
  if (n === null) return `allow ${label} for this app in iOS Settings, and for this site in the app's settings`;
  const site = n === "Chrome" ? "in Chrome (ⓘ by the address › Permissions)" : `in ${n}'s settings`;
  return `allow ${label} for ${n} in iOS Settings › ${n}, and for this site ${site}`;
}

/** Where the system of the app's own host lets it use a kind (`label`): Android's settings for the Android app, else
 *  Windows'. */
export function systemWhere(label: string, android: boolean = host() === "android"): string {
  return android
    ? `Android's Settings › Apps › ngfxe › Permissions › ${label}`
    : `Windows Settings › Privacy & security › ${label}`;
}

/** The blocked bar's words: where to allow it, then Ask again; a refusal without asking (`unasked`: how many in a row)
 *  is said as such. */
export function blockedBody(label: string, browser: IosBrowser | null, unasked: number): string {
  const where = allowWhere(label, browser);
  if (unasked === 0) return `${where.charAt(0).toUpperCase()}${where.slice(1)}, then Ask again.`;
  const who =
    browser?.kind === "app" ? (browser.name ?? "This app") : browser?.kind === "safari" ? "Safari" : "The browser";
  const times = unasked > 1 ? ` (${String(unasked)} times)` : "";
  return `${who} refused without asking${times}: ${where}, then Ask again.`;
}

/** How soon after the ask a refusal counts as the browser's own, with no prompt shown, ms. An estimate: a prompt
 *  answered faster than this, with the page's focus and visibility unchanged, reads as refused without asking
 *  (harmless: where to allow it is the same). */
export const UNASKED_MS = 500;

/** The browser's refusal `e` of a camera or microphone asked `ms` before (`away`: the page was hidden or lost focus to
 *  a prompt), marked as given without asking (`wasUnasked`) when it is a `NotAllowedError` within `UNASKED_MS` and the
 *  page never went away. */
export function markUnasked(e: unknown, ms: number, away: boolean): unknown {
  if (
    !away &&
    ms < UNASKED_MS &&
    typeof e === "object" &&
    e !== null &&
    (e as { name?: unknown }).name === "NotAllowedError"
  ) {
    (e as { unasked?: boolean }).unasked = true;
  }
  return e;
}

/** Whether a refusal was given without asking (`markUnasked`). */
export function wasUnasked(e: unknown): boolean {
  return typeof e === "object" && e !== null && (e as { unasked?: unknown }).unasked === true;
}

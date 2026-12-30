// SPDX-License-Identifier: MPL-2.0
// The site's gateway, in the page's words (the web core's `gateway` event; the desktop's phones reach the internet
// through this computer). Nothing while it works. While a problem lasts and a phone uses the relay: an item in the
// status bar, a toast on entering a state (at most one in 30 s), the Status tab's Internet row, and a banner for a
// changed access code or a page older than the gateway. When it recovers it all goes; a toast says the internet is back
// only where a bad state was shown.

import type { RelayHealth } from "../../core/types";
import { CODE_CHANGED } from "../../core/gate";

/** An item's tone: a wait (amber), no internet (muted, its sign a released cloud, never its words struck through), a
 *  stop (red). */
type RelayTone = "warn" | "dim" | "error";

/** The status bar's item: its words, tone and whole state (its tooltip). */
interface RelayItem {
  text: string;
  tone: RelayTone;
  said: string;
}

/** The page is older than the gateway (its `404` on the wire's version). */
export const RELOAD_WORDS = "This page is out of date for ngfxe's gateway: reload it";

/** The internet is back after a state a toast showed. */
export const BACK = "The phone's internet is back";

/** The least time between two relay toasts, ms. */
export const TOAST_GAP_MS = 30_000;

function secs(n: number): string {
  return `${n} s`;
}

/** The toast on entering `h`, or null: none while working, nor where a banner says it (a changed code, an old page). */
export function relayToast(h: RelayHealth): string | null {
  switch (h.state) {
    case "busy":
      return `Gateway busy, trying again in ${secs(h.seconds)}`;
    case "used_up":
      return "Gateway's daily limit reached until 00:00 UTC";
    case "unavailable":
      return "Gateway not answering: no internet";
    case "offline":
      return "Offline: no internet";
    case "working":
    case "code_changed":
    case "reload":
      return null;
  }
}

/** The banner for `h` until the page is reloaded (a changed access code, a page older than the gateway), or null. */
export function relayBanner(h: RelayHealth): string | null {
  switch (h.state) {
    case "code_changed":
      return `${CODE_CHANGED}.`;
    case "reload":
      return RELOAD_WORDS;
    default:
      return null;
  }
}

/** The status bar's item for `h`, or null while it works. */
export function relayItem(h: RelayHealth): RelayItem | null {
  switch (h.state) {
    case "working":
      return null;
    case "busy":
      return {
        text: `Gateway busy, retrying in ${secs(h.seconds)}`,
        tone: "warn",
        said: relayToast(h) ?? "",
      };
    case "used_up":
      return { text: "Gateway limit reached until 00:00 UTC", tone: "warn", said: relayToast(h) ?? "" };
    case "unavailable":
      return { text: "No gateway", tone: "dim", said: relayToast(h) ?? "" };
    case "offline":
      return { text: "Offline", tone: "dim", said: relayToast(h) ?? "" };
    case "code_changed":
      return { text: "Access code changed", tone: "error", said: relayBanner(h) ?? "" };
    case "reload":
      return { text: "Reload needed", tone: "error", said: RELOAD_WORDS };
  }
}

/** The gateway fails a phone that uses it (`internet`, its status's): what the bar says then. */
export function relayFails(internet: unknown, h: RelayHealth | null): boolean {
  return internet != null && h !== null && relayItem(h) !== null;
}

/** The Status tab's words for `h` beside the internet's line, or null while it works. */
export function relayStatus(h: RelayHealth): string | null {
  const item = relayItem(h);
  return item === null ? null : item.text;
}

/** The toasts' memory: when the last went, and whether a bad state was shown since the internet last worked. */
export interface ToastMemory {
  at: number;
  shown: boolean;
}

/** What a relay state change from `before` to `now` toasts at `t` (ms): a state entered, at most one per TOAST_GAP_MS;
 *  the internet back once it works after one was shown. `using`: a phone uses the relay now (else nothing is toasted).
 */
export function relayToastFor(
  before: RelayHealth,
  now: RelayHealth,
  using: boolean,
  t: number,
  m: ToastMemory,
): { toast: { text: string; back: boolean } | null; memory: ToastMemory } {
  if (now.state === before.state) return { toast: null, memory: m };
  if (now.state === "working") {
    return m.shown && using
      ? { toast: { text: BACK, back: true }, memory: { at: t, shown: false } }
      : { toast: null, memory: { ...m, shown: false } };
  }
  const text = relayToast(now);
  if (text === null || !using || t - m.at < TOAST_GAP_MS) return { toast: null, memory: m };
  return { toast: { text, back: false }, memory: { at: t, shown: true } };
}

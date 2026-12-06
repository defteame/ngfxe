// SPDX-License-Identifier: MPL-2.0
// The access code's gate as the app meets it: the page's `env.json` names the cookie the access link's page (`/pass/`)
// set. The app never holds the code: it reads the cookie only to renew its lifetime at each load (WebKit keeps a
// script's cookie seven days, other browsers the gate's 90), to show *Opened with an access code* in Diagnostics and to
// forget it there. When a load from its own origin fails, one probe of `env.json` (`no-store`, redirects not followed)
// tells a changed code (the edge's `403`, or a redirect to the front door) from the network, so the page says which,
// with no reload loop.

import type { Gate } from "@ngfxe/core";

import { cookieValue, forgetText, gateRefused, keepText } from "../pass/code";

/** What the app says when the site no longer takes this browser's code (the final full stop left to the caller). */
export const CODE_CHANGED = "This access code no longer works: ask for the new link. Your phone instances are kept";

/** Diagnostics' line for a page opened with an access code (never the code). */
export const OPENED_WITH_CODE = "Opened with an access code";

/** Whether `cookies` (a `document.cookie`) hold the gate's code. */
export function holdsCode(gate: Gate | null | undefined, cookies: string): boolean {
  return gate != null && cookieValue(cookies, gate.cookie) !== null;
}

/** Renews the code's lifetime where the page holds it (at each load): whether it did. */
export function renewCode(gate: Gate | null | undefined, doc: { cookie: string }): boolean {
  if (gate == null) return false;
  const code = cookieValue(doc.cookie, gate.cookie);
  if (code === null || code === "") return false;
  doc.cookie = keepText(gate, code);
  return true;
}

/** Forgets the code in this browser (Diagnostics): the next load is refused until the link is opened again. */
export function forgetCode(gate: Gate, doc: { cookie: string }): void {
  doc.cookie = forgetText(gate);
}

/** What the probe found: the site answers (the failure was something else), it refuses this browser's code, or no
 *  answer came. */
export type Probe = "open" | "refused" | "offline";

/** The probe of `env.json` beside the page. */
export async function probeGate(
  fetcher: typeof fetch = globalThis.fetch.bind(globalThis),
  base: string = globalThis.location.href,
): Promise<Probe> {
  try {
    const r = await fetcher(new URL("env.json", base), { cache: "no-store", redirect: "manual" });
    return gateRefused(r) ? "refused" : "open";
  } catch {
    return "offline";
  }
}

/** The page's words for a failed load of its own, after the probe: the gate's, or null (the failure's own words
 *  stand; the network's when no answer came). */
export function wordsOfProbe(p: Probe): string | null {
  return p === "refused" ? `${CODE_CHANGED}.` : null;
}

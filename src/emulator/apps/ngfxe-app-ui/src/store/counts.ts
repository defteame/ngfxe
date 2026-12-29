// SPDX-License-Identifier: MPL-2.0
// The app's opt-in counts, sent (`../model/counts/counts.ts`: the tally and its shape) only while the person has
// switched them on (off by default, kept per browser), and only where the page's environment names ngfxe's gateway
// (never on the desktop). Counted: each second a phone runs, by its band of real time; a failure (the core's panic, its
// worker's death, a page or core that did not load, a phone that failed); a phone started, with its model and DSP mode.
// Sent every five minutes, and when the page is hidden (a keepalive send, at most once a minute), as `text/plain` (no
// preflight) with the site's access code's cookie like the gateway's other requests. Dropped, never kept or sent again,
// when the page is offline or the gateway refuses.

import type { StoreApi } from "zustand/vanilla";

import type { Core, PhoneState } from "../core/types";
import { REPORT_EVERY_MS, Tally, type FailureKind, type Report } from "../model/counts/counts";
import type { AppState } from "./state";

/** The person's choice, kept per browser: `on`, else off. */
export const COUNTS_KEY = "ngfxe.counts";

/** The least time between two sends when the page is hidden, ms. */
export const HIDDEN_GAP_MS = 60_000;

/** What sends the counts and what the page is told: its clock, its timers, the network, its being hidden. */
export interface CountsDeps {
  /** Posts a report's text; resolves once the gateway answered or the request failed (the answer is not read). */
  post(body: string, keepalive: boolean): Promise<void>;
  /** The page is online (`navigator.onLine`). */
  online(): boolean;
  now(): number;
  /** Runs `f` every `ms`; returns its end. */
  every(ms: number, f: () => void): () => void;
  /** Runs `f` when the page is hidden; returns its end. */
  onHidden(f: () => void): () => void;
}

/** A failure a phone's state shows, if any: a panic, a phone that did not start or broke (not one whose run ended). */
function failureOf(state: PhoneState): FailureKind | null {
  if (typeof state !== "object") return null;
  if ("panicked" in state) return "panic";
  if ("refused" in state || "camera_refused" in state || "broken" in state) return "phone_failed";
  return null;
}

/** Counts what the app does while the person has switched the counts on, and sends them; returns its end. */
export function watchCounts(store: StoreApi<AppState>, core: Core, d: CountsDeps): () => void {
  let tally = new Tally(d.now());
  let lastSent = -Infinity;
  const on = () => store.getState().counts;
  const send = (keepalive: boolean) => {
    const r: Report | null = tally.take(d.now());
    // offline: dropped, as a failed send is
    if (r === null || !on() || !d.online()) return;
    lastSent = d.now();
    void d.post(JSON.stringify(r), keepalive).catch(() => undefined);
  };
  const offs = [
    core.on("dead", () => {
      if (on()) tally.failed("core_died");
    }),
    core.on("state", (s) => {
      const f = failureOf(s);
      if (f !== null && on()) tally.failed(f);
    }),
    store.subscribe((s, before) => {
      if (!s.counts) {
        // switched off: what was counted goes, unsent
        if (before.counts) tally = new Tally(d.now());
        return;
      }
      if (s.phase === "failed" && before.phase !== "failed") tally.failed("load_error");
      const p = s.phone;
      if (p !== null && p.key !== before.phone?.key) {
        const model = s.library?.phones.find((c) => c.key === p.key)?.model ?? "";
        tally.started(model, s.dsp === "lle" ? "lle" : "hle");
      }
    }),
    // each second a phone runs, unpaused: its band of real time
    d.every(1000, () => {
      const { phone: p, pulse } = store.getState();
      if (on() && p !== null && p.state === "running" && !p.status.paused) tally.second(pulse.speed_pct);
    }),
    d.every(REPORT_EVERY_MS, () => {
      send(false);
    }),
    d.onHidden(() => {
      if (d.now() - lastSent >= HIDDEN_GAP_MS) send(true);
    }),
  ];
  return () => {
    for (const off of offs) off();
  };
}

/** The browser's sender of the counts to `url` (the gateway's counts route). */
export function browserCounts(url: string): CountsDeps {
  return {
    post: async (body, keepalive) => {
      await fetch(url, {
        method: "POST",
        mode: "cors",
        credentials: "include",
        keepalive,
        headers: { "Content-Type": "text/plain" },
        body,
      });
    },
    online: () => navigator.onLine,
    now: () => Date.now(),
    every: (ms, f) => {
      const t = setInterval(f, ms);
      return () => {
        clearInterval(t);
      };
    },
    onHidden: (f) => {
      const h = () => {
        if (document.visibilityState === "hidden") f();
      };
      document.addEventListener("visibilitychange", h);
      return () => {
        document.removeEventListener("visibilitychange", h);
      };
    },
  };
}

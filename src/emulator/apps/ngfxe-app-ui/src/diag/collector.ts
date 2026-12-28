// SPDX-License-Identifier: MPL-2.0
// A development build's diagnostics collector: its own script, laid beside the page where its switch is on (the
// development shape's default, or a build with `--diag`: `../../build/diag.ts`; the release shape carries none of it,
// which `@ngfxe/ui-tokens`'s shapes check holds). It runs where the page's environment names diagnostics (`env.json`'s
// `diag`: dev's or a local stack's, never prod's) and a gateway (`internet.relay`, whose origin takes `/api/diag/v1`).
// On a phone, nothing to do but open the page: it marks itself ("Diagnostics on", `./mark.ts`) and sends, with a random
// id for the visit:
// - at the start, the browser's, the device's and the build's facts (`./beat.ts`), and a previous visit that ended
//   without its page's goodbye, with its last beat (`./unclean.ts`), as an iPhone's ended process leaves;
// - a beat every `BEAT_MS`: the emulator's speed and time, the page's frames and long tasks (`./frames.ts`), the JS
//   heap where the browser gives it, the core's memory, the stage's size, scale and pixel ratio, its lights lit, the
//   page's visibility and sound state, and the page's own estimates of its pictures, canvases and layers
//   (`./estimate.ts`);
// - between beats, what changed (the phone, its size, the bars, a sound kept) and every error (the page's, an unhandled
//   rejection, the app's own `console.error`).
//
// Its own cost is measured at each beat (`cost_us`) and kept small: the frames are sampled for `FRAMES_MS` only before
// every `FRAMES_EVERY`th beat (into a fixed ring; between windows no frame is asked for, so the page rests, sparing a
// phone's GPU and battery; the beats between report `frames_ms` 0), what changed is read every `LOOK_MS`, and a beat
// reads the app's state and the stage's layers once each.

import { boxOf } from "@ngfxe/ui-kit/frame";

import { beatFields, changes, startFields, type AppView } from "./beat";
import { estimate, lightsLit } from "./estimate";
import { Frames } from "./frames";
import { showMark } from "./mark";
import { Sender } from "./send";
import { clear, mark, previous, type Keep } from "./unclean";
import { DIAG_PATH, event, sessionId, type Kind } from "./wire";

/** A beat each this many ms. */
export const BEAT_MS = 10_000;
/** The frames sampled this many ms before a beat (`./frames.ts`), every this many beats. */
export const FRAMES_MS = 1000;
export const FRAMES_EVERY = 2;
/** What changed is read each this many ms. */
export const LOOK_MS = 2000;
/** Errors sent a minute at most. */
export const ERRORS_PER_MINUTE = 20;

/** The build the collector was made with (`../../build/diag.ts` sets them). */
declare const __NGFXE_DIAG_VERSION__: string;
declare const __NGFXE_DIAG_COMMIT__: string;

/** The page's environment as the collector reads it. */
interface Env {
  env?: string;
  diag?: { note?: string } | null;
  internet?: { relay?: string } | null;
}

/** Where the batches go: the relay's origin and the diagnostics' path; null where the environment names none or no
 *  diagnostics. */
export function endpointOf(env: Env | null): string | null {
  if (!env?.diag || env.env === "prod") return null;
  const relay = env.internet?.relay;
  if (!relay) return null;
  try {
    return new URL(DIAG_PATH, new URL(relay).origin).href;
  } catch {
    return null;
  }
}

/** The app's state through its drivers' hook, or null before the app has started. */
function appState(): AppView | null {
  const hook = (globalThis as { __ngfxe?: { state?: () => unknown } }).__ngfxe;
  try {
    return (hook?.state?.() as AppView | null | undefined) ?? null;
  } catch {
    return null;
  }
}

/** A text of an error's (its message, or what it says of itself). */
function words(e: unknown): string {
  if (e instanceof Error) return `${e.name}: ${e.message}`;
  try {
    return typeof e === "string" ? e : JSON.stringify(e);
  } catch {
    return String(e);
  }
}

/** The page's environment (its `env.json`, beside it), or null. */
async function loadEnv(win: Window): Promise<Env | null> {
  try {
    const r = await win.fetch(new URL("env.json", win.location.href).href, { cache: "no-cache" });
    return r.ok ? ((await r.json()) as Env) : null;
  } catch {
    return null;
  }
}

/** Starts the collector on this page. */
export async function startCollector(win: Window = window): Promise<void> {
  const url = endpointOf(await loadEnv(win));
  if (url === null) return;
  const t0 = win.performance.now();
  const at = () => win.performance.now() - t0;
  const session = sessionId();
  const keep: Keep | null = (() => {
    try {
      return win.localStorage;
    } catch {
      return null;
    }
  })();
  const sender = new Sender(url, session, {
    beacon: typeof win.navigator.sendBeacon === "function" ? (u, b) => win.navigator.sendBeacon(u, b) : undefined,
    fetch: (u, init) => win.fetch(u, init),
  });
  const add = (kind: Kind, fields: Record<string, unknown>) => {
    sender.add(event(kind, fields));
  };
  // the previous visit's unclean end, first
  const prev = previous(keep, Date.now(), at());
  if (prev) {
    add("unclean", prev);
    sender.flush();
  }
  // errors: the page's, an unhandled rejection's, the app's own console.error's, at most a few a minute
  let errors = 0;
  let minute = 0;
  const error = (source: string, e: unknown, stack?: string) => {
    const m = Math.floor(at() / 60_000);
    if (m !== minute) {
      minute = m;
      errors = 0;
    }
    if (++errors > ERRORS_PER_MINUTE) return;
    add("error", { t: at(), source, message: words(e), stack: stack ?? (e instanceof Error ? e.stack : undefined) });
    win.setTimeout(() => {
      sender.flush();
    }, 1000);
  };
  win.addEventListener("error", (ev) => {
    error("window", ev.error ?? ev.message);
  });
  win.addEventListener("unhandledrejection", (ev) => {
    error("rejection", ev.reason);
  });
  const con = globalThis.console;
  const console0 = con.error.bind(con);
  con.error = (...args: unknown[]) => {
    error("console", args.map(words).join(" "));
    console0(...args);
  };
  // the mark, once the page has a body
  if (win.document.readyState === "loading")
    win.addEventListener("DOMContentLoaded", () => showMark(win.document), { once: true });
  else showMark(win.document);
  // the start's facts
  const nav = win.navigator as Navigator & { deviceMemory?: number };
  const root = win.document.documentElement;
  add(
    "start",
    startFields(
      nav,
      win.screen,
      win.devicePixelRatio,
      {
        version: typeof __NGFXE_DIAG_VERSION__ === "string" ? __NGFXE_DIAG_VERSION__ : undefined,
        commit: typeof __NGFXE_DIAG_COMMIT__ === "string" ? __NGFXE_DIAG_COMMIT__ : undefined,
      },
      { theme: root.dataset.uiTheme ?? "default", mode: root.dataset.mode ?? undefined },
      (win as { crossOriginIsolated?: boolean }).crossOriginIsolated === true,
      at(),
    ),
  );
  sender.flush();
  // the frames
  const frames = new Frames({
    now: () => win.performance.now(),
    raf: (cb) => win.requestAnimationFrame(cb),
    cancel: (id) => {
      win.cancelAnimationFrame(id);
    },
  });
  frames.start();
  // a window of frames before every other beat: the first before the first beat, then one every two beats. Its cost at
  // a display's own rate (160 Hz): during a pinch or a drag, that second's main thread does a third more (an animation
  // frame runs the main thread at every display frame, where the eases would run on the compositor alone), with frames
  // drawn and input latency unchanged; nothing at rest
  win.setTimeout(() => {
    frames.sample(FRAMES_MS);
    win.setInterval(() => {
      frames.sample(FRAMES_MS);
    }, BEAT_MS * FRAMES_EVERY);
  }, BEAT_MS - FRAMES_MS);
  // what changed, and the beats
  let last: AppView | null = null;
  // a page being left (its pagehide), until it is shown again
  let leaving = false;
  const look = () => {
    const s = appState();
    if (s === null) return;
    for (const c of changes(last, s, at())) add(c.kind as Kind, c.fields);
    last = s;
  };
  const beat = () => {
    const c0 = win.performance.now();
    look();
    const s = last ?? {};
    const stageEl = win.document.querySelector("[data-phone-scroll], [data-stage]");
    const r = boxOf(stageEl);
    const mem = (win.performance as Performance & { memory?: { usedJSHeapSize?: number } }).memory;
    const fields = beatFields(s, {
      frames: frames.read(),
      est: estimate(win.document, win.devicePixelRatio),
      lights_lit: lightsLit(win.document),
      js_heap_mb: typeof mem?.usedJSHeapSize === "number" ? mem.usedJSHeapSize / (1024 * 1024) : null,
      stage: r ? [Math.round(r.width), Math.round(r.height)] : null,
      dpr: win.devicePixelRatio,
      visible: win.document.visibilityState === "visible",
      t: at(),
    });
    fields.cost_us = Math.round((win.performance.now() - c0) * 1000);
    add("beat", fields);
    // a page being left keeps no mark: its hidden beat comes after its pagehide (the browser hides a page it leaves
    // after that event), and a mark kept then would make every clean end look unclean
    if (!leaving)
      mark(keep, { session, at: Date.now(), visible: fields.visible === true, beat: event("beat", fields) });
    sender.flush();
  };
  win.setInterval(look, LOOK_MS);
  win.setInterval(beat, BEAT_MS);
  // left cleanly: the mark taken away and the queue sent; a page kept in the back-forward cache marks itself again once
  // shown
  win.addEventListener("pagehide", () => {
    leaving = true;
    clear(keep);
    sender.flush(true);
  });
  win.addEventListener("pageshow", () => {
    leaving = false;
  });
  win.document.addEventListener("visibilitychange", () => {
    if (win.document.visibilityState === "hidden") beat();
  });
}

// started where the script is loaded as the page's (not in a test, which imports the functions)
if (typeof window !== "undefined" && !(globalThis as { __ngfxeDiagTest?: boolean }).__ngfxeDiagTest) {
  void startCollector(window);
}

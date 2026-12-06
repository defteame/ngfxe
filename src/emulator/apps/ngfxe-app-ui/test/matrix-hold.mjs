// SPDX-License-Identifier: MPL-2.0
// The shot matrix's guard against a held page sound in a shot (`./matrix.mjs`'s `d.shot`): what of a hold the page
// shows, how one is waited out and reported, and a capture kept only where no hold shows, read before the capture and
// again right after it, since a hold let go can come back just before a capture.
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { sleep } from "../../../../../tools/browser/cdp.mjs";

/** How long a held sound may show before a shot until the state fails, ms (`unheldCapture`). */
export const HOLD_CLEARS_MS = 3000;

/** How often a hold met at a shot is read while it lasts, ms (`holdSeen`). */
const HOLD_READ_MS = 100;

/** The page's threshold for a stalled clock (`src/app/audio.ts`'s `STALL_MS`), read from its source and reported with
 *  each hold met. */
const STALL_MS = Number(
  /export const STALL_MS = (\d+);/.exec(
    readFileSync(join(import.meta.dirname, "..", "src", "app", "audio.ts"), "utf8"),
  )?.[1] ?? Number.NaN,
);

/** The page's audio contexts as the harness sees them (added to every page before its scripts): each one made is kept
 *  in `window.__matrixAudio` through a proxy on the constructor, which leaves the page's behaviour unchanged, so a hold
 *  met at a shot is read against the context's own clock. */
export const AUDIO_SEEN = `(() => {
  const Made = window.AudioContext;
  if (typeof Made !== "function") return;
  const seen = [];
  Object.defineProperty(window, "__matrixAudio", { value: seen });
  window.AudioContext = new Proxy(Made, {
    construct(target, args, newTarget) {
      const c = Reflect.construct(target, args, newTarget);
      seen.push(c);
      return c;
    },
  });
})()`;

/** A held sound met at the shot `name`, read every `HOLD_READ_MS` until it goes or `HOLD_CLEARS_MS` pass (no tap
 *  meanwhile). Returns when it was met and what showed; the page's sound then (`window.__ngfxe.state().sound`: context
 *  state, held, stalled, `replacedFor`, ...); the page's `STALL_MS`; the latest context's state and clock at each
 *  reading (ms from the hold, state, `currentTime`); the clock's longest stand-still and whether it moved again by
 *  itself; and when the hold went (null: it stayed). This tells a host's clock stalled under load from a context the
 *  page could not run. */
export async function holdSeen(p, name) {
  const read = () =>
    p.eval(`(() => {
      const c = window.__matrixAudio?.at(-1) ?? null;
      return { state: c?.state ?? null, time: c ? c.currentTime : null, shown: ${HOLD_SHOWN} };
    })()`);
  const met = Date.now();
  const first = await read();
  const sound = await p.eval("window.__ngfxe?.state().sound ?? null").catch(() => null);
  const readings = [[0, first.state, first.time]];
  let cleared = null;
  while (Date.now() - met < HOLD_CLEARS_MS) {
    await sleep(HOLD_READ_MS);
    const r = await read();
    const at = Date.now() - met;
    readings.push([at, r.state, r.time]);
    if (r.shown === null) {
      cleared = at;
      break;
    }
  }
  // the longest run of readings with one clock value, and whether a later reading moved after one stood
  let still = 0;
  let from = 0;
  let stood = false;
  let movedAgain = false;
  for (let i = 1; i < readings.length; i++) {
    if (readings[i][2] !== null && readings[i][2] === readings[i - 1][2]) {
      still = Math.max(still, readings[i][0] - readings[from][0]);
      stood = true;
    } else {
      if (stood && readings[i][2] !== null) movedAgain = true;
      from = i;
    }
  }
  return {
    shot: name,
    at: new Date(met).toISOString(),
    shown: first.shown,
    sound,
    stall_ms: STALL_MS,
    still_ms: still,
    moved_again: movedAgain,
    cleared_after_ms: cleared,
    readings,
  };
}

/** What of a held sound the page shows (the page's expression): its sound sign held, or a toast or the bar's hint
 *  saying what brings it back (*Tap anywhere for sound*, *Click for sound*), in words; null where none shows. */
export const HOLD_SHOWN = `(() => {
  const words = /Tap anywhere for sound|Click for sound/;
  const seen = [];
  if (document.querySelector('[data-indicator="sound"][data-sound="held"]')) seen.push("the sound sign held");
  for (const t of document.querySelectorAll("[data-sonner-toast]"))
    if (words.test(t.textContent ?? "")) seen.push("a toast: " + t.textContent.trim());
  for (const h of document.querySelectorAll("[data-hint]"))
    if (!h.classList.contains("sr-only") && words.test(h.textContent ?? "")) seen.push("the bar's hint: " + h.textContent.trim());
  return seen.length > 0 ? seen.join("; ") : null;
})()`;

/** How many captures a shot gets while a held sound shows in each (`unheldCapture`). */
export const HOLD_TAKES = 3;

/** A shot's capture with no held sound in it (`name` is the shot's). A hold showing before it is waited out
 *  (`holdSeen`, `HOLD_CLEARS_MS`); if it stays, the state fails (`fail(why)`, which throws). Then the capture
 *  (`capture()`) and an immediate second reading: a hold that came back in between (as a clock that stalls again does)
 *  is in the capture, so the capture is dropped, the hold waited out and the capture taken again, `HOLD_TAKES` at most;
 *  a hold in each fails the state. Each hold met is reported (`say`) on the console, never in the shots or the report's
 *  verdict. Returns the capture kept. */
export async function unheldCapture(p, name, capture, { fail, say = console.log }) {
  for (let take = 1; ; take++) {
    if ((await p.eval(HOLD_SHOWN)) !== null) {
      const seen = await holdSeen(p, name);
      say(`matrix: hold ${JSON.stringify(seen)}`);
      if (seen.cleared_after_ms === null) fail(`the page's sound held at the shot: ${seen.shown}`);
    }
    const shot = await capture();
    const after = await p.eval(HOLD_SHOWN);
    if (after === null) return shot;
    say(`matrix: hold in the capture ${JSON.stringify({ shot: name, take, shown: after })}`);
    if (take >= HOLD_TAKES) fail(`the page's sound held in each of its ${String(HOLD_TAKES)} captures: ${after}`);
  }
}

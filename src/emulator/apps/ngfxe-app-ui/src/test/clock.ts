// SPDX-License-Identifier: MPL-2.0
// The tests' clock, for a test file whose page runs a phone or waits on timers. Once a test freezes it (`freeze`), the
// page's timers and clock run on it, so nothing the page or the demo core waits for (a machine's tick, a key held a
// second, a snapshot's listing, a stop's files, a draft's keep) happens until the test moves the clock on (`advance`)
// or Testing Library's waits do (their fake-timer mode, taken where `jest` is defined). A loaded host's slowness then
// changes nothing a test sees. React's own scheduling stays on the host's clock. `onTestsClock()` at a file's top level
// installs it; a test that never freezes runs on the host's clock. Apart from it, the presses' clock (`stamped`) gives
// each event its own time, whatever clock runs.

import { act, createEvent, fireEvent, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterAll, afterEach, beforeAll, beforeEach, expect, vi } from "vitest";

import type { Harness } from "./harness";

const RealDate = Date;
const realNow = Date.now.bind(Date);

/** The page's timers and clock on the tests' clock (where they are not already). */
export function freeze(): void {
  if (!vi.isFakeTimers())
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"],
      now: realNow(),
    });
}

/** The tests' clock moved on by `ms`: what falls due run, and the promises it settles settled. */
export async function advance(ms: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/** `p` settled, the tests' clock moved on meanwhile a twentieth of a second at a time, `ms` of it at most. */
export async function settle<T>(p: Promise<T>, ms = 15_000): Promise<T> {
  const seen: { done: boolean } = { done: false };
  const out = p.finally(() => {
    seen.done = true;
  });
  for (let t = 0; !seen.done && t < ms; t += 50) await advance(50);
  if (!seen.done) throw new Error(`not settled in ${String(ms)} ms of the tests' clock`);
  return out;
}

/** `start()` asked of the page, and settled on the tests' clock. */
export async function settled(start: () => Promise<unknown>): Promise<void> {
  let p: Promise<unknown> = Promise.resolve();
  act(() => {
    p = start();
  });
  await settle(p);
}

/** Waits until the phone runs and is switched on (on the tests' clock once it is frozen). */
export async function runningOn(h: Harness): Promise<void> {
  await waitFor(() => {
    expect(h.store.getState().phone?.state).toBe("running");
    expect(h.store.getState().phone?.status.powered).toBe(true);
  });
}

/** A person at the keyboard and the pointer, their waits on whichever clock runs. */
export function person() {
  return userEvent.setup({
    advanceTimers: async (ms) => {
      if (vi.isFakeTimers()) await vi.advanceTimersByTimeAsync(ms);
    },
  });
}

/** The presses' clock's last time, ms. */
let pressedAt = 1_000_000;

/** An event of `type` fired at `el` on the presses' clock. */
function stampedOf(type: "pointerDown" | "pointerMove" | "pointerUp" | "keyDown") {
  return (el: Element, init: Record<string, unknown>) => {
    pressedAt += 10;
    const e = createEvent[type](el, init);
    Object.defineProperty(e, "timeStamp", { value: pressedAt });
    return fireEvent(el, e);
  };
}

/** The pointer's and the keys' events fired each 10 ms after the one before by their own `timeStamp` (what a page
 *  counts a press's second by), never the host's time: a loaded host's render between two presses changes nothing. */
export const stamped = {
  pointerDown: stampedOf("pointerDown"),
  pointerMove: stampedOf("pointerMove"),
  pointerUp: stampedOf("pointerUp"),
  keyDown: stampedOf("keyDown"),
};

/** The tests' clock for this file: Testing Library's waits move it on once it is frozen, a clock read before the
 *  freeze (`Date.now` taken as a value) follows it, and each test ends on the host's again. */
export function onTestsClock(): void {
  beforeAll(() => {
    (globalThis as { jest?: unknown }).jest = {
      advanceTimersByTime: (ms: number) => {
        vi.advanceTimersByTime(ms);
      },
    };
  });
  afterAll(() => {
    Reflect.deleteProperty(globalThis, "jest");
  });
  beforeEach(() => {
    vi.spyOn(Date, "now").mockImplementation(() => (globalThis.Date === RealDate ? realNow() : globalThis.Date.now()));
  });
  afterEach(() => {
    vi.useRealTimers();
  });
}

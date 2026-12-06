// SPDX-License-Identifier: MPL-2.0
// One owner per phone across this browser's tabs, in the store over the demo core: a Start of a phone another tab holds
// asks first; a browser without Web Locks starts unasked; and the core closing the phone (another tab took it over)
// brings Home back.

import { afterEach, describe, expect, it } from "vitest";

import { running, started } from "../test/harness";

const KEPT = "phone:everyday";
const LOCK = "ngfxe-phone:phones/everyday";

/** This test's own `navigator.locks`: the names held, and the steals asked. */
function withLocks(held: string[]) {
  const steals: string[] = [];
  const nav = globalThis.navigator as unknown as { locks?: unknown };
  const before = nav.locks;
  Object.defineProperty(nav, "locks", {
    configurable: true,
    value: {
      query: () => Promise.resolve({ held: held.map((name) => ({ name })) }),
      request: (name: string, options: { steal?: boolean }, cb: () => unknown) => {
        if (options.steal) {
          steals.push(name);
          held.splice(0);
        }
        return Promise.resolve(cb());
      },
    },
  });
  return {
    steals,
    held,
    restore: () => Object.defineProperty(nav, "locks", { configurable: true, value: before }),
  };
}

let restore: (() => void) | null = null;
afterEach(() => {
  restore?.();
  restore = null;
});

describe("one owner a phone across the browser's tabs", () => {
  it("asks before starting a phone another tab holds; taken over, the lock is stolen and the phone starts", async () => {
    const l = withLocks([LOCK]);
    restore = l.restore;
    const h = await started({ tickMs: 20 });
    await h.store.getState().powerOn(KEPT);
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().dialog).toBe("held");
    expect(h.store.getState().heldAsk).toMatchObject({ key: KEPT, lock: LOCK });
    await h.store.getState().answerHeld(true);
    expect(l.steals).toEqual([LOCK]);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(KEPT);
    expect(h.store.getState().dialog).toBeNull();
  });

  it("left, nothing starts and nothing is taken", async () => {
    const l = withLocks([LOCK]);
    restore = l.restore;
    const h = await started({ tickMs: 20 });
    await h.store.getState().powerOn(KEPT);
    expect(h.store.getState().dialog).toBe("held");
    await h.store.getState().answerHeld(false);
    expect(l.steals).toEqual([]);
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().heldAsk).toBeNull();
  });

  it("starts by itself once the other tab lets the phone go within the wait", async () => {
    const l = withLocks([LOCK]);
    restore = l.restore;
    const h = await started({ tickMs: 20 });
    await h.store.getState().powerOn(KEPT);
    expect(h.store.getState().dialog).toBe("held");
    l.held.splice(0);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(KEPT);
    expect(h.store.getState().dialog).toBeNull();
    expect(l.steals).toEqual([]);
  });

  it("a browser without Web Locks starts the phone unasked, as before", async () => {
    const nav = globalThis.navigator as unknown as { locks?: unknown };
    const before = nav.locks;
    Object.defineProperty(nav, "locks", { configurable: true, value: undefined });
    restore = () => Object.defineProperty(nav, "locks", { configurable: true, value: before });
    const h = await started({ tickMs: 20 });
    await h.store.getState().powerOn(KEPT);
    await running(h);
    expect(h.store.getState().phone?.key).toBe(KEPT);
  });
});

// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  deviceOf,
  feelOf,
  NO_FEEL,
  pageHaptics,
  TICK_MS,
  VIBRA_CHUNK_MS,
  VIBRA_MIN_MS,
  VIBRA_RENEW_MS,
  VibraMirror,
  type Device,
  type Timers,
} from "./haptics";

/** A device's facts: a desktop's browser unless said otherwise. */
const device = (d: Partial<Device>): Device => ({
  vibrate: false,
  android: false,
  iphone: false,
  switchInput: false,
  touch: false,
  ...d,
});

/** Timers on a clock the test moves (`advance`). */
function testTimers() {
  let now = 0;
  let next = 1;
  const due = new Map<number, { at: number; f: () => void }>();
  const t: Timers & { advance(ms: number): void } = {
    now: () => now,
    after(ms, f) {
      const id = next++;
      due.set(id, { at: now + ms, f });
      return id;
    },
    cancel(id) {
      due.delete(id);
    },
    advance(ms) {
      const end = now + ms;
      for (;;) {
        const first = [...due.entries()].filter(([, x]) => x.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (!first) break;
        due.delete(first[0]);
        now = first[1].at;
        first[1].f();
      }
      now = end;
    },
  };
  return t;
}

/** The calls a mirror makes as the motor goes on and off at `edges` (ms, alternately on and off from the first), read
 *  until `end`: each `[at, ms]`. */
function pattern(edges: number[], end: number): [number, number][] {
  const t = testTimers();
  const calls: [number, number][] = [];
  const m = new VibraMirror((ms) => calls.push([t.now(), ms]), t);
  edges.forEach((at, i) => {
    t.advance(at - t.now());
    m.set(i % 2 === 0);
  });
  t.advance(end - t.now());
  return calls;
}

describe("the way a device feels", () => {
  it("picks Android's vibration, the iPhone's switch, or nothing, by the device", () => {
    // an Android phone's browser: its vibration, for the keys and the vibra
    expect(feelOf(device({ vibrate: true, android: true, touch: true }))).toEqual({ tick: "vibrate", vibra: true });
    // an iPhone's Safari since iOS 18 (no Vibration API, the native switch): the tap's tick, no vibration
    expect(feelOf(device({ iphone: true, switchInput: true, touch: true }))).toEqual({ tick: "tap", vibra: false });
    // an iPhone whose browser had the Vibration API would vibrate
    expect(feelOf(device({ iphone: true, switchInput: true, vibrate: true, touch: true })).tick).toBe("vibrate");
    // an iPhone before the switch (iOS 17.3 and earlier): nothing
    expect(feelOf(device({ iphone: true, touch: true }))).toEqual(NO_FEEL);
    // a desktop's Chrome has the call and nothing to vibrate; a touch laptop alike; an iPad has no tick to give
    expect(feelOf(device({ vibrate: true }))).toEqual(NO_FEEL);
    expect(feelOf(device({ vibrate: true, touch: true }))).toEqual(NO_FEEL);
    expect(feelOf(device({ switchInput: true, touch: true }))).toEqual(NO_FEEL);
    // Android with no touch screen (a box on a television): nothing
    expect(feelOf(device({ vibrate: true, android: true }))).toEqual(NO_FEEL);
  });

  it("reads the device from the browser", () => {
    const nav = (ua: string, vibrate: boolean, platform?: string) =>
      ({
        userAgent: ua,
        ...(vibrate ? { vibrate: () => true } : {}),
        ...(platform === undefined ? {} : { userAgentData: { platform } }),
      }) as unknown as Navigator;
    const win = (coarse: boolean, withSwitch: boolean) =>
      ({
        matchMedia: (q: string) => ({ matches: coarse && q.includes("coarse") }),
        HTMLInputElement: { prototype: withSwitch ? { switch: false } : {} },
      }) as unknown as Window;
    const pixel = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile";
    const iphone =
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148";
    const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Safari/605.1";
    expect(feelOf(deviceOf(nav(pixel, true), win(true, false))).tick).toBe("vibrate");
    expect(feelOf(deviceOf(nav("Mozilla/5.0 (X11; Linux x86_64)", true, "Android"), win(true, false))).vibra).toBe(
      true,
    );
    // a home-screen app's user agent names no Safari version: the switch is what counts
    expect(feelOf(deviceOf(nav(iphone, false), win(true, true))).tick).toBe("tap");
    expect(feelOf(deviceOf(nav(iphone, false), win(true, false))).tick).toBe("none");
    // an iPad says it is a Mac
    expect(feelOf(deviceOf(nav(mac, false), win(true, true))).tick).toBe("none");
  });
});

describe("the device's vibration with the phone's vibra", () => {
  it("is a chunk at each run, renewed while it lasts, cancelled at its end", () => {
    // a ring's run of 0.8 s: one call, cancelled at its end
    expect(pattern([0, 800], 3000)).toEqual([
      [0, VIBRA_CHUNK_MS],
      [800, 0],
    ]);
    // a run longer than a chunk: renewed before it runs out, every VIBRA_RENEW_MS
    expect(pattern([100, 4600], 6000)).toEqual([
      [100, VIBRA_CHUNK_MS],
      [100 + VIBRA_RENEW_MS, VIBRA_CHUNK_MS],
      [100 + 2 * VIBRA_RENEW_MS, VIBRA_CHUNK_MS],
      [4600, 0],
    ]);
    expect(VIBRA_RENEW_MS).toBeLessThan(VIBRA_CHUNK_MS);
    // a ring's rhythm: each run its own
    expect(pattern([0, 800, 1500, 2300], 4000)).toEqual([
      [0, VIBRA_CHUNK_MS],
      [800, 0],
      [1500, VIBRA_CHUNK_MS],
      [2300, 0],
    ]);
  });

  it("holds a run shorter than the least a device gives, and a run that starts again keeps on", () => {
    // 5 ms of the motor: felt for VIBRA_MIN_MS
    expect(pattern([1000, 1005], 2000)).toEqual([
      [1000, VIBRA_CHUNK_MS],
      [1000 + VIBRA_MIN_MS, 0],
    ]);
    // off for a moment and on again before the least was given: one vibration, started again, never cancelled between
    expect(pattern([0, 10, 20, 500], 1000)).toEqual([
      [0, VIBRA_CHUNK_MS],
      [20, VIBRA_CHUNK_MS],
      [500, 0],
    ]);
  });

  it("says it runs until the device's vibration ends", () => {
    const t = testTimers();
    const m = new VibraMirror(() => undefined, t);
    expect(m.running).toBe(false);
    m.set(true);
    expect(m.running).toBe(true);
    m.set(false);
    // the least still running
    expect(m.running).toBe(true);
    t.advance(VIBRA_MIN_MS);
    expect(m.running).toBe(false);
  });
});

describe("the page's haptics", () => {
  afterEach(() => {
    Reflect.deleteProperty(navigator, "vibrate");
  });

  it("ticks on Android at the finger's down, and never over the vibra's vibration", () => {
    const vibrate = vi.fn(() => true);
    Object.defineProperty(navigator, "vibrate", { configurable: true, value: vibrate });
    const h = pageHaptics(() => null, { tick: "vibrate", vibra: true });
    h.tick();
    expect(vibrate.mock.calls).toEqual([[TICK_MS]]);
    // the phone's vibra runs: the device vibrates, and a key's tick would cut it short
    h.vibrate(true);
    h.tick();
    expect(vibrate.mock.calls).toEqual([[TICK_MS], [VIBRA_CHUNK_MS]]);
    h.dispose();
    // no tap's tick here
    expect(h.takeTap()).toBe(false);
  });

  it("ticks on an iPhone at the tap that pressed a key, once, and never vibrates", () => {
    const vibrate = vi.fn(() => true);
    Object.defineProperty(navigator, "vibrate", { configurable: true, value: vibrate });
    const h = pageHaptics(() => null, { tick: "tap", vibra: false });
    // a tap on the ground: no key pressed, no tick
    expect(h.takeTap()).toBe(false);
    h.tick();
    expect(h.takeTap()).toBe(true);
    expect(h.takeTap()).toBe(false);
    h.vibrate(true);
    expect(vibrate).not.toHaveBeenCalled();
    expect(h.facts()).toMatchObject({ tick: "tap", vibra: false, vibrating: false });
    h.dispose();
  });

  it("feels nothing where the device has nothing", () => {
    const vibrate = vi.fn(() => true);
    Object.defineProperty(navigator, "vibrate", { configurable: true, value: vibrate });
    const h = pageHaptics(() => null, NO_FEEL);
    h.tick();
    h.vibrate(true);
    expect(vibrate).not.toHaveBeenCalled();
    expect(h.takeTap()).toBe(false);
    h.dispose();
  });
});

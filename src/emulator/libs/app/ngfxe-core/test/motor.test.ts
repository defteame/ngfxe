// SPDX-License-Identifier: MPL-2.0
// The vibra in the sound (src/motor.ts): the marks (placed at the ring's write total, taken where its read total passes
// them, every sample let go of counting as read, the latest winning); the motor's speed and envelope sample by sample
// against Web Audio automation as the page's buzz uses it (`setTargetAtTime`, a hold and a linear close); the
// messages' codes; and a heard sample's time on the page's clock.

import { afterEach, describe, expect, it, vi } from "vitest";

import {
  AHEAD,
  aheadOf,
  heardAt,
  type HeardClock,
  isPagePort,
  Motor,
  motorModelOf,
  PAGE_PORT,
  vibraCode,
  VibraMarks,
  vibraOf,
  vibraOfCode,
} from "../src/motor.ts";

/** The page's buzz model's numbers (`@ngfxe/app-ui`'s `BUZZ`), as its node's options carry them. */
const MODEL = { tauUp: 0.032, tauDown: 0.045, opening: 0.004, hold: 0.05, fadeOut: 0.03, peak: 0.05 };
const RATE = 48_000;

describe("the vibra's marks", () => {
  it("takes a state where the sound said before it has been let go of, not before", () => {
    const m = new VibraMarks();
    m.written = 1000;
    m.place(true);
    expect(m.next).toBe(1000);
    expect(m.pass(999)).toBeUndefined();
    expect(m.heard).toBeNull();
    expect(m.pass(1)).toBe(true);
    expect(m.heard).toBe(true);
    expect(m.next).toBe(Infinity);
  });

  it("counts the ons on the sound's way: one more where one is placed, one fewer where one is taken", () => {
    const m = new VibraMarks();
    m.written = 1000;
    m.place(true);
    m.written = 1100;
    m.place(false);
    m.written = 1200;
    m.place(true);
    m.place(null);
    // two ons placed (an off and the stream's end not counted), none taken
    expect(m.ons).toBe(2);
    // the first one's sound played; then the rest let go of at once (a flush)
    m.pass(1001);
    expect(m.ons).toBe(1);
    m.pass(1000);
    expect(m.ons).toBe(0);
    expect(m.heard).toBeNull();
  });

  it("takes a state said with nothing before it at once", () => {
    const m = new VibraMarks();
    m.written = 500;
    m.read = 500;
    m.place(false);
    expect(m.pass()).toBe(false);
  });

  it("takes every state in sound dropped at once, in order, the latest winning, and says only a change", () => {
    const m = new VibraMarks();
    m.written = 100;
    m.place(true);
    m.written = 200;
    m.place(false);
    m.written = 300;
    m.place(true);
    m.written = 400;
    // a trim of 350: the three taken, on last; the one after it waits
    m.place(false);
    expect(m.pass(350)).toBe(true);
    expect(m.next).toBe(400);
    // off then on again, both in what is dropped: unchanged, nothing reported
    m.written = 500;
    m.place(true);
    expect(m.pass(150)).toBeUndefined();
    expect(m.heard).toBe(true);
  });

  it("says the stream's end as a change of its own", () => {
    const m = new VibraMarks();
    m.place(true);
    expect(m.pass()).toBe(true);
    m.place(null);
    expect(m.pass()).toBeNull();
    expect(m.heard).toBeNull();
  });

  it("keeps the states in the silence an onset drops where they were said: only the silence before the first dropped", () => {
    const m = new VibraMarks();
    m.written = 1000;
    m.place(true);
    m.written = 1100;
    m.place(false);
    m.written = 1200;
    m.place(true);
    m.written = 1500;
    m.place(false);
    // the onset offered the 1200 samples of silence queued, its goal far past them: the 999 before the first state
    // dropped, the last sample before it and the 200 after it kept -- nothing taken, its two ons on the way
    expect(m.onset(1200, 24000)).toBe(999);
    expect([m.read, m.next, m.heard, m.ons]).toEqual([999, 1000, null, 2]);
    // the kept stretch plays: each state where the machine sent it, ahead of the sound; the one past the silence waits
    expect(m.pass(1)).toBe(true);
    expect(m.pass(100)).toBe(false);
    expect(m.pass(100)).toBe(true);
    expect([m.next, m.ons]).toEqual([1500, 0]);
  });

  it("keeps at most the goal's silence at an onset, a state said further back carried to its first sample", () => {
    const m = new VibraMarks();
    m.written = 1000;
    m.place(true);
    m.written = 1200;
    // the goal 100 samples: the 1100 before them dropped, the state in them carried to the first one kept
    expect(m.onset(1200, 100)).toBe(1100);
    expect([m.read, m.next, m.heard, m.ons]).toEqual([1100, 1101, null, 1]);
    // no state in the silence: all of it dropped
    const none = new VibraMarks();
    none.written = 1200;
    expect(none.onset(1200, 24000)).toBe(1200);
    expect(none.read).toBe(1200);
  });
});

describe("the motor's speed and envelope", () => {
  it("spins up and opens as `setTargetAtTime` from rest", () => {
    const motor = new Motor(MODEL, RATE);
    expect(motor.resting).toBe(true);
    motor.set(true);
    for (let k = 1; k <= 4800; k++) {
      motor.step();
      if (k % 480 !== 0) continue;
      const t = k / RATE;
      expect(motor.speed).toBeCloseTo(1 - Math.exp(-t / MODEL.tauUp), 9);
      expect(motor.level).toBeCloseTo(MODEL.peak * (1 - Math.exp(-t / MODEL.opening)), 9);
    }
  });

  it("coasts down as `setTargetAtTime` and holds its envelope, then closes it in a line, to rest", () => {
    const motor = new Motor(MODEL, RATE);
    motor.set(true);
    for (let k = 0; k < 9600; k++) motor.step();
    const s0 = motor.speed;
    const l0 = motor.level;
    motor.set(false);
    const hold = Math.round(MODEL.hold * RATE);
    const fade = Math.round(MODEL.fadeOut * RATE);
    for (let k = 1; k <= hold + fade + 10; k++) {
      motor.step();
      expect(motor.speed).toBeCloseTo(s0 * Math.exp(-k / (MODEL.tauDown * RATE)), 9);
      const want = k <= hold ? l0 : Math.max(0, l0 * (1 - (k - hold) / fade));
      expect(motor.level).toBeCloseTo(want, 9);
    }
    expect(motor.level).toBe(0);
    for (let k = 0; k < RATE; k++) motor.step();
    expect(motor.resting).toBe(true);
  });

  it("spins up again from where it coasts, the envelope from its level", () => {
    const motor = new Motor(MODEL, RATE);
    motor.set(true);
    for (let k = 0; k < 2400; k++) motor.step();
    motor.set(false);
    for (let k = 0; k < 1200; k++) motor.step();
    const s0 = motor.speed;
    const l0 = motor.level;
    motor.set(true);
    motor.step();
    expect(motor.speed).toBeCloseTo(1 + (s0 - 1) * Math.exp(-1 / (MODEL.tauUp * RATE)), 12);
    expect(motor.level).toBeCloseTo(MODEL.peak + (l0 - MODEL.peak) * Math.exp(-1 / (MODEL.opening * RATE)), 12);
  });

  it("takes a model only whole, its lags and close above 0", () => {
    expect(motorModelOf(MODEL)).toEqual(MODEL);
    expect(motorModelOf(null)).toBeNull();
    expect(motorModelOf({ ...MODEL, tauUp: 0 })).toBeNull();
    expect(motorModelOf({ ...MODEL, peak: Number.NaN })).toBeNull();
    const { fadeOut: _, ...short } = MODEL;
    expect(motorModelOf(short)).toBeNull();
  });
});

describe("the vibra's words", () => {
  it("reads the core's messages and the sink's codes, and nothing else", () => {
    expect([vibraOf("vibra-on"), vibraOf("vibra-off"), vibraOf("vibra-none")]).toEqual([true, false, null]);
    expect([vibraOf("flush"), vibraOf("key"), vibraOf(1)]).toEqual([undefined, undefined, undefined]);
    for (const s of [true, false, null]) expect(vibraOfCode(vibraCode(s))).toBe(s);
    expect(vibraOfCode(2)).toBeUndefined();
  });

  it("reads the ons on the sound's way the sink says, and nothing else", () => {
    expect(aheadOf([AHEAD, 1.5, 2])).toEqual({ t: 1.5, ons: 2 });
    expect(aheadOf([AHEAD, 1.5, 0])).toEqual({ t: 1.5, ons: 0 });
    for (const x of [[1, 1.5], [AHEAD, "1.5", 1], [AHEAD, 1.5, -1], [AHEAD, 1.5, 0.5], [AHEAD, 1.5], AHEAD, null]) {
      expect(aheadOf(x)).toBeNull();
    }
  });

  it("knows the page's port by its message's type and its one port", () => {
    const port = {} as MessagePort;
    expect(isPagePort({ type: PAGE_PORT }, [port])).toBe(true);
    expect(isPagePort({ type: PAGE_PORT }, [])).toBe(false);
    expect(isPagePort({ type: PAGE_PORT }, [port, port])).toBe(false);
    expect(isPagePort({ type: "other" }, [port])).toBe(false);
    expect(isPagePort(PAGE_PORT, [port])).toBe(false);
  });
});

describe("a heard sample's time", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  /** A context that counts how often each of the two is read. */
  const counted = () => {
    const reads = { timestamp: 0, latency: 0 };
    const c: HeardClock = {
      currentTime: 10,
      baseLatency: 0.01,
      get getOutputTimestamp() {
        reads.timestamp++;
        return () => ({ contextTime: 0, performanceTime: 0 });
      },
      get outputLatency() {
        reads.latency++;
        return 0.02;
      },
    };
    return { c, reads };
  };

  it.each([
    ["on Linux", "Mozilla/5.0 (X11; Linux x86_64; rv:162.0) Gecko/20100101 Firefox/162.0"],
    ["on Windows", "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:162.0) Gecko/20100101 Firefox/162.0"],
    ["on a Mac", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:162.0) Gecko/20100101 Firefox/162.0"],
    ["on Android", "Mozilla/5.0 (Android 16; Mobile; rv:162.0) Gecko/162.0 Firefox/162.0"],
  ])("asks Firefox %s for neither the timestamp nor the output's latency", (_where, userAgent) => {
    vi.stubGlobal("navigator", { userAgent });
    const { c, reads } = counted();
    expect(heardAt(10.1, c, 1000)).toBeCloseTo(1110, 6);
    expect(heardAt(10.1, { currentTime: 10 }, 1000)).toBeCloseTo(1100, 6);
    expect(reads).toEqual({ timestamp: 0, latency: 0 });
  });

  it.each([
    ["Chrome", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Safari/537.36"],
    [
      "Safari",
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.2 Safari/605.1.15",
    ],
    [
      "Firefox on an iPhone",
      "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/162.0 Mobile/15E148 Safari/605.1.15",
    ],
  ])("asks %s for both", (_name, userAgent) => {
    vi.stubGlobal("navigator", { userAgent });
    const { c, reads } = counted();
    expect(heardAt(10.1, c, 1000)).toBeCloseTo(1120, 6);
    expect(reads).toEqual({ timestamp: 1, latency: 1 });
  });

  it("is the output's, on the page's clock, from the context's output timestamp", () => {
    const c = { currentTime: 10, getOutputTimestamp: () => ({ contextTime: 9.98, performanceTime: 5000 }) };
    expect(heardAt(10.1, c, 1234)).toBeCloseTo(5120, 6);
  });

  it("is the clock now and the output's latency where the context has no timestamp yet", () => {
    const c = {
      currentTime: 10,
      getOutputTimestamp: () => ({ contextTime: 0, performanceTime: 0 }),
      outputLatency: 0.02,
    };
    expect(heardAt(10.1, c, 1000)).toBeCloseTo(1120, 6);
    expect(heardAt(10.1, { currentTime: 10, baseLatency: 0.01 }, 1000)).toBeCloseTo(1110, 6);
  });
});

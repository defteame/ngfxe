// SPDX-License-Identifier: MPL-2.0
// The stage's Phone lights and their limits, on the demo board's scripted lights (`../../core/mockLights.ts`) reported
// as the core reports them (an envelope every 20 ms), the follower turned on the test's own clock.

import { describe, expect, it } from "vitest";

import { DEMO_LIGHTS, envelope, type LightScript } from "../../core/mockLights";
import type { FaceLight } from "../../core/types";
import { OUT, type Light } from "./ambient";
import { toLinear } from "./lights";
import {
  FLASH_GAP_MS,
  FLASH_STEP,
  Follower,
  RED_SHARE,
  TURN_MS,
  ZoneFollower,
  lightOfZones,
  redTakenDown,
} from "./phoneLights";

/** The window the core reports over, milliseconds. */
const WINDOW = 20;

interface Run {
  /** The left zone's light drawn at each turn (the light its glow gives: linear, as the guidance measures), with its
   *  time. */
  left: [number, number][];
  shown: Light[];
  turnsPending: () => number;
}

/** The follower on `lights`, fed `levels(t)` (percent, the face's order) as reports of 20 ms windows for `ms`. */
function run(
  lights: readonly FaceLight[],
  window: (from: number, to: number) => { now: number; peak: number; mean: number }[],
  ms: number,
): Run {
  let clock = 0;
  const timers: { at: number; f: () => void }[] = [];
  const shown: Light[] = [];
  const f = new Follower(
    {
      now: () => clock,
      later: (fn, after) => {
        const t = { at: clock + after, f: fn };
        timers.push(t);
        return () => {
          const i = timers.indexOf(t);
          if (i >= 0) timers.splice(i, 1);
        };
      },
      show: (l) => shown.push(l),
      hidden: () => false,
    },
    lights,
  );
  const left: [number, number][] = [];
  const advance = (to: number) => {
    for (;;) {
      timers.sort((a, b) => a.at - b.at);
      const t = timers[0];
      if (t === undefined || t.at > to) break;
      timers.shift();
      clock = t.at;
      t.f();
      const l = shown[shown.length - 1] ?? OUT;
      left.push([clock, toLinear(Math.round(l.level * (l.zones.left.a || 0) * 255))]);
    }
    clock = to;
  };
  for (let t = 0; t < ms; t += WINDOW) {
    advance(t + WINDOW);
    const r = window(t, t + WINDOW);
    f.report(
      r.map((x) => x.peak),
      r.map((x) => x.mean),
      r.map((x) => x.now),
    );
  }
  advance(ms + 3000);
  return { left, shown, turnsPending: () => timers.length };
}

/** A script's reports (the demo core's envelope). */
const scripted = (s: LightScript) => (from: number, to: number) => envelope(s, from, to);

/** The flashes in a series of levels, WCAG's way: a pair of opposing changes of a tenth or more — a rise from a
 *  trough, then a fall from its peak —, each at its peak's time. A slow rise alone is no flash. */
function flashes(series: [number, number][]): number[] {
  const at: number[] = [];
  let trough = Number.POSITIVE_INFINITY;
  let peak = Number.NEGATIVE_INFINITY;
  let peakAt = 0;
  for (const [t, v] of series) {
    if (v > peak) {
      peak = v;
      peakAt = t;
    }
    if (peak - trough >= FLASH_STEP - 1e-9 && peak - v >= FLASH_STEP - 1e-9) {
      at.push(peakAt);
      trough = v;
      peak = v;
      peakAt = t;
      continue;
    }
    if (v < trough) {
      trough = v;
      peak = v;
      peakAt = t;
    }
  }
  return at;
}

/** The most flashes in any one second. */
function mostInASecond(at: number[]): number {
  let most = 0;
  for (const t0 of at) {
    most = Math.max(most, at.filter((t) => t >= t0 && t < t0 + 1000).length);
  }
  return most;
}

/** The 3220's fastest pattern, as measured [C]: 21 rises a second of a grip, here its red, full. */
function fastest(from: number, to: number) {
  const red = DEMO_LIGHTS.findIndex((l) => l.id === "side.upper-left.red");
  const period = 1000 / 21;
  let peak = 0;
  let sum = 0;
  for (let t = from; t < to; t++) {
    const v = t % period < period / 2 ? 100 : 0;
    peak = Math.max(peak, v);
    sum += v;
  }
  const now = (to - 1) % period < period / 2 ? 100 : 0;
  return DEMO_LIGHTS.map((_, i) =>
    i === red ? { now, peak, mean: Math.round(sum / (to - from)) } : { now: 0, peak: 0, mean: 0 },
  );
}

describe("Phone lights", () => {
  it("lets a ring's beats through as beats", () => {
    const r = run(DEMO_LIGHTS, scripted("ring"), 4000);
    const f = flashes(r.left);
    // a beat every half second: about eight in four seconds, two a second
    expect(f.length).toBeGreaterThanOrEqual(7);
    expect(mostInASecond(f)).toBeLessThanOrEqual(3);
  });

  it("merges a strobe into a glow that flashes three times a second at most", () => {
    for (const w of [scripted("strobe"), fastest]) {
      const r = run(DEMO_LIGHTS, w, 5000);
      const f = flashes(r.left);
      expect(mostInASecond(f)).toBeLessThanOrEqual(3);
      // it glows: the light is up most of the time
      const lit = r.left.filter(([t, v]) => t > 200 && t < 5000 && v > 0.5).length;
      expect(lit).toBeGreaterThan(r.left.filter(([t]) => t > 200 && t < 5000).length / 2);
      // and settles once the reports stop
      expect(r.turnsPending()).toBe(0);
    }
  });

  it("follows a fade without flashing", () => {
    const r = run(DEMO_LIGHTS, scripted("fade"), 6000);
    const levels = r.left.map(([, v]) => v);
    expect(Math.max(...levels)).toBeGreaterThan(0.8);
    expect(mostInASecond(flashes(r.left))).toBeLessThanOrEqual(1);
  });

  it("never draws a saturated red", () => {
    const r = run(DEMO_LIGHTS, scripted("strobe"), 1000);
    const reds = r.shown.filter((l) => l.level > 0).map((l) => l.zones.left.rgb);
    expect(reds.length).toBeGreaterThan(0);
    for (const [cr, cg, cb] of reds) {
      const [lr, lg, lb] = [toLinear(cr), toLinear(cg), toLinear(cb)];
      expect(lr / (lr + lg + lb)).toBeLessThan(0.8);
    }
    expect(redTakenDown([255, 0, 0])[1]).toBeGreaterThan(0);
    const [lr, lg] = redTakenDown([255, 0, 0]).map(toLinear) as [number, number];
    expect(lr / (lr + lg)).toBeCloseTo(RED_SHARE, 2);
    // a colour that is no saturated red is drawn as it is
    expect(redTakenDown([150, 255, 0])).toEqual([150, 255, 0]);
  });

  it("is Minimal's stage while nothing signals, and a phone without such lights lights nothing", () => {
    const dark = run(
      DEMO_LIGHTS,
      (from, to) => envelope("ring", from + 400, to + 400).map(() => ({ now: 0, peak: 0, mean: 0 })),
      500,
    );
    expect(dark.shown.every((l) => l.level === 0)).toBe(true);
    // the display's and the keypad's lights do not feed it
    const plain = run(
      DEMO_LIGHTS.slice(0, 2),
      () => [
        { now: 100, peak: 100, mean: 100 },
        { now: 100, peak: 100, mean: 100 },
      ],
      500,
    );
    expect(plain.shown.every((l) => l.level === 0)).toBe(true);
  });
});

describe("the stage's light", () => {
  it("gives the LEDs' light: a level drawn as a glow shows it, each zone's share likewise", () => {
    const white: [number, number, number] = [255, 255, 255];
    const colours = { top: white, bottom: white, left: white, right: white, centre: white };
    // an eighth of the full duty (half of the firmware's scale, through its cube curve): the page's light an eighth
    const l = lightOfZones({ top: 0, bottom: 0, left: 0.125, right: 0.0625, centre: 0 }, colours);
    expect(l.level).toBe(0.39);
    expect(toLinear(l.level * 255)).toBeCloseTo(0.125, 2);
    expect(toLinear(l.level * l.zones.right.a * 255)).toBeCloseTo(0.0625, 2);
    expect(lightOfZones({ top: 0, bottom: 0, left: 1, right: 0, centre: 0 }, colours).level).toBe(1);
  });
});

describe("a zone's follower", () => {
  it("rises within a turn, falls slowly, admits a flash a third of a second after the last", () => {
    const z = new ZoneFollower();
    z.turn(0, TURN_MS, 1, 0);
    expect(z.level).toBe(1);
    // the fall within the hold: a tenth at most
    z.turn(TURN_MS, TURN_MS, 0, 0);
    expect(z.level).toBeGreaterThan(1 - FLASH_STEP);
    // past the hold it falls on
    for (let t = 2 * TURN_MS; t < FLASH_GAP_MS + 600; t += TURN_MS) z.turn(t, TURN_MS, 0, 0);
    expect(z.level).toBeLessThan(0.2);
    z.turn(FLASH_GAP_MS + 640, TURN_MS, 1, 1);
    expect(z.level).toBe(1);
  });
});

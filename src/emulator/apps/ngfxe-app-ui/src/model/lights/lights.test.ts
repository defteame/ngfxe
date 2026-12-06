// SPDX-License-Identifier: MPL-2.0
// The phone's lights on the page: a place's members, its glow's colour mixed in linear light and its level its
// brightest member's; the hub's reports told to its listeners; the steady glow's average.

import { describe, expect, it } from "vitest";

import { DEMO_LIGHTS } from "../../core/mockLights";
import { LightsHub, Steady, glowOf, membersOf, shown, signals, toLinear, toSrgb } from "./lights";

const red = DEMO_LIGHTS.findIndex((l) => l.id === "side.upper-left.red");
const green = DEMO_LIGHTS.findIndex((l) => l.id === "side.upper-left.green");

describe("a place's glow", () => {
  it("is the mix of its lit members, as bright as the brightest", () => {
    const grip = membersOf(DEMO_LIGHTS, "side.upper-left");
    expect(grip).toEqual([red, green]);
    expect(membersOf(DEMO_LIGHTS, "side.upper-left.red")).toEqual([red]);
    const levels = DEMO_LIGHTS.map(() => 0);
    expect(glowOf(DEMO_LIGHTS, grip, levels).level).toBe(0);
    levels[red] = 100;
    expect(glowOf(DEMO_LIGHTS, grip, levels)).toEqual({ rgb: [255, 0, 0], level: 1 });
    levels[green] = 50;
    const mixed = glowOf(DEMO_LIGHTS, grip, levels);
    // red and the yellow-green together: a yellow, red its strongest channel, no blue
    expect(mixed.level).toBe(1);
    expect(mixed.rgb[0]).toBe(255);
    expect(mixed.rgb[1]).toBeGreaterThan(150);
    expect(mixed.rgb[2]).toBe(0);
    // a light without a colour of its own glows in the skin's (at full brightness: its level is apart), else white
    expect(glowOf(DEMO_LIGHTS, [0], [80], [0, 128, 255])).toEqual({ rgb: [0, 128, 255], level: 0.8 });
    expect(glowOf(DEMO_LIGHTS, [0], [80], [10, 20, 30]).rgb).toEqual([133, 194, 255]);
    expect(glowOf(DEMO_LIGHTS, [0], [80]).rgb).toEqual([255, 255, 255]);
    expect(signals(DEMO_LIGHTS)).toBe(true);
    expect(signals(DEMO_LIGHTS.slice(0, 2))).toBe(false);
  });

  it("shows a level as bright as the LED's light at it", () => {
    // the light a glow's opacity gives (its value decoded) is the level: the LEDs' duty, linear light
    for (const level of [0, 0.01, 0.05, 0.125, 0.3, 0.5, 0.8, 1]) {
      expect(toLinear(shown(level) * 255)).toBeCloseTo(level, 2);
    }
    // a twentieth of the duty glows plainly — a quarter of the opacity, not a twentieth —; a fade the firmware steps
    // through its cube curve (percent p at p³ of the duty) rises evenly, never all at its end
    expect(shown(0.05)).toBeGreaterThan(0.24);
    const fade = [0.25, 0.5, 0.75, 1].map((p) => shown(p ** 3));
    const steps = fade.map((v, i) => v - (i === 0 ? 0 : (fade[i - 1] ?? 0)));
    expect(Math.max(...steps) / Math.min(...steps)).toBeLessThan(2.5);
  });

  it("converts sRGB and linear light both ways", () => {
    for (const c of [0, 1, 10, 128, 200, 255]) expect(toSrgb(toLinear(c))).toBe(c);
  });
});

describe("the hub", () => {
  it("tells its listeners each report, the face's order kept", () => {
    const hub = new LightsHub();
    const told: (string | null)[] = [];
    const off = hub.listen((r) => told.push(r === null ? null : String(r.levels.length)));
    hub.open(DEMO_LIGHTS);
    hub.publish({ levels: DEMO_LIGHTS.map((_, i) => ({ now: i, peak: 2 * i, mean: 3 * i })) });
    expect(told).toEqual([null, "10"]);
    expect(hub.now[4]).toBe(4);
    expect(hub.peak[4]).toBe(8);
    expect(hub.mean[4]).toBe(12);
    off();
    hub.publish({ levels: [] });
    expect(told).toHaveLength(2);
    expect(hub.now.every((v) => v === 0)).toBe(true);
  });
});

describe("the steady glow", () => {
  it("averages each light's means over two seconds, by the time each held", () => {
    const s = new Steady();
    s.take(0, [100, 0]);
    s.take(500, [0, 0]);
    // 100 for 500 ms, 0 for 1500 ms
    expect(s.levels(2000, 2)).toEqual([25, 0]);
    // later: the first sample's time falls out of the span
    s.take(3000, [100, 50]);
    expect(s.levels(4000, 2)).toEqual([50, 25]);
  });
});

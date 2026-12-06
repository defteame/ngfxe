// SPDX-License-Identifier: MPL-2.0
// The demo core's lights: the board's list, and the scripts' reports as the core's envelope makes them — a strobe's
// flash kept by its peak, a fade by its mean, a steady light the same at every moment.

import { describe, expect, it } from "vitest";

import { DEMO_LIGHTS, PLAIN_LIGHTS, envelope, isLightScript, levelsAt } from "./mockLights";

const index = (id: string) => DEMO_LIGHTS.findIndex((l) => l.id === id);

describe("the demo board's lights", () => {
  it("lists the display's, the keypad's and four grips of a red and a green, the grips signalling", () => {
    expect(DEMO_LIGHTS.map((l) => l.id).slice(0, 4)).toEqual([
      "display",
      "keypad",
      "side.upper-left.red",
      "side.upper-left.green",
    ]);
    expect(DEMO_LIGHTS).toHaveLength(10);
    expect(DEMO_LIGHTS.filter((l) => l.signals).map((l) => l.group)).toEqual(
      ["upper-left", "upper-right", "lower-left", "lower-right"].flatMap((g) => [`side.${g}`, `side.${g}`]),
    );
    expect(PLAIN_LIGHTS.some((l) => l.signals)).toBe(false);
    expect(["ring", "strobe", "fade", "steady"].every(isLightScript)).toBe(true);
    expect(isLightScript("disco")).toBe(false);
  });

  it("keeps a strobe's flash in its peak, a fade's level in its mean", () => {
    const red = index("side.upper-left.red");
    const green = index("side.upper-left.green");
    // ten flashes a second, 40 ms each: a window of 100 ms holds one, whatever its phase
    const s = envelope("strobe", 50, 150);
    expect(s[red]).toEqual({ now: 0, peak: 100, mean: 40 });
    // the fade: dark at its start, full half way, its mean over the cycle a half
    expect(levelsAt("fade", 0)[green]).toBe(0);
    expect(levelsAt("fade", 1500)[green]).toBe(100);
    expect(envelope("fade", 0, 3000)[green]?.mean).toBe(50);
    // the ring: yellow beats, then green ones
    expect([levelsAt("ring", 50)[red], levelsAt("ring", 50)[green]]).toEqual([100, 100]);
    expect([levelsAt("ring", 2050)[red], levelsAt("ring", 2050)[green]]).toEqual([0, 100]);
    expect(levelsAt("ring", 200)[green]).toBe(0);
  });

  it("holds every light lit under steady, whenever it is read: a still page's shot shows a level, never a flash", () => {
    for (const ms of [0, 40, 99, 1500, 2999, 3000, 12345])
      expect(levelsAt("steady", ms)).toEqual(DEMO_LIGHTS.map(() => 100));
    // its report the same now, at its peak and on average, over any window
    for (const [from, to] of [
      [0, 100],
      [2950, 3050],
    ] as const)
      expect(envelope("steady", from, to).every((l) => l.now === 100 && l.peak === 100 && l.mean === 100)).toBe(true);
  });
});

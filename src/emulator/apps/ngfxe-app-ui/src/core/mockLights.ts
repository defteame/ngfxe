// SPDX-License-Identifier: MPL-2.0
// The demo core's lights: a demo board with the display's, the keypad's and four signalling grips (a red and a green
// each, along the sides), and the scripts the grips play, chosen by `?core=demo&lights=ring|strobe|fade|steady`: a
// ring's rhythm (yellow beats, then green), a red strobe at ten flashes a second (past the stage's limit of three, so
// the limits are tested on it), a green fade over three seconds, and every light held lit (the shot matrix's lit phone,
// whose still page shows a level, never a flash). The report is the core's (`ngfxe-app-driver`'s
// `src/driver/lights.rs`): each light's level at a window's end, its highest and its mean. The grips are the demo's own
// (`side.*`), no product's.

import type { FaceLight, LightLevel } from "./types";

/** The scripts the demo board's grips play. */
export type LightScript = "ring" | "strobe" | "fade" | "steady";

export function isLightScript(s: string | null): s is LightScript {
  return s === "ring" || s === "strobe" || s === "fade" || s === "steady";
}

const GRIPS = [
  ["side.upper-left", "left", 12, 42],
  ["side.upper-right", "right", 12, 42],
  ["side.lower-left", "left", 58, 88],
  ["side.lower-right", "right", 58, 88],
] as const;

/** The demo board's lights: the display's, the keypad's, then each grip's red and green. */
export const DEMO_LIGHTS: FaceLight[] = [
  {
    id: "display",
    kind: "display",
    group: "display",
    leds: 3,
    rgb: null,
    edge: "front",
    from: 0,
    to: 100,
    signals: false,
  },
  {
    id: "keypad",
    kind: "keypad",
    group: "keypad",
    leds: 2,
    rgb: null,
    edge: "front",
    from: 0,
    to: 100,
    signals: false,
  },
  ...GRIPS.flatMap(([group, edge, from, to]): FaceLight[] => [
    { id: `${group}.red`, kind: "signal", group, leds: 1, rgb: [255, 0, 0], edge, from, to, signals: true },
    { id: `${group}.green`, kind: "signal", group, leds: 1, rgb: [150, 255, 0], edge, from, to, signals: true },
  ]),
];

/** A board without lights of its own: the display's and the keypad's. */
export const PLAIN_LIGHTS: FaceLight[] = DEMO_LIGHTS.slice(0, 2);

/** Each DEMO_LIGHTS level at `ms` of guest time under `script`, percent (the display lit, the keypad dark except under
 *  `steady`, which lights everything). */
export function levelsAt(script: LightScript, ms: number): number[] {
  if (script === "steady") return DEMO_LIGHTS.map(() => 100);
  let red = 0;
  let green = 0;
  if (script === "ring") {
    // a beat every half second, 100 ms lit: four yellow beats, then four green
    const beat = Math.floor(ms / 500);
    const lit = ms % 500 < 100;
    red = lit && beat % 8 < 4 ? 100 : 0;
    green = lit ? 100 : 0;
  } else if (script === "strobe") {
    // ten flashes a second, 40 ms each, red
    red = ms % 100 < 40 ? 100 : 0;
  } else {
    // green breathing up and down over three seconds
    green = Math.round(50 - 50 * Math.cos((2 * Math.PI * (ms % 3000)) / 3000));
  }
  return [100, 0, ...GRIPS.flatMap(() => [red, green])];
}

/** The lights over guest window `[from, to)` under `script`: each one's level at its end, highest and mean (sampled
 *  every millisecond). */
export function envelope(script: LightScript, from: number, to: number): LightLevel[] {
  const n = DEMO_LIGHTS.length;
  const peak = new Array<number>(n).fill(0);
  const sum = new Array<number>(n).fill(0);
  const span = Math.max(1, Math.floor(to - from));
  for (let t = 0; t < span; t++) {
    const l = levelsAt(script, from + t);
    for (let i = 0; i < n; i++) {
      peak[i] = Math.max(peak[i] ?? 0, l[i] ?? 0);
      sum[i] = (sum[i] ?? 0) + (l[i] ?? 0);
    }
  }
  const now = levelsAt(script, Math.max(from, to - 1));
  return now.map((level, i) => ({ now: level, peak: peak[i] ?? 0, mean: Math.round((sum[i] ?? 0) / span) }));
}

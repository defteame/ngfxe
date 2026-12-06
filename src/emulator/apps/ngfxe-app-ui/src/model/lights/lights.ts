// SPDX-License-Identifier: MPL-2.0
// The phone's lights on the page: the face's list (`Face.lights`) and the core's `lights` reports (each light over
// about 20 ms: its level now, its highest, its mean). The hub keeps the latest and tells its listeners (the views' glow
// layers, the drawn phone's edge bars, the Phone lights stage), which write their own elements: a report renders
// nothing in React.
//
// What a place shows (`glowOf`): a group of lights (a grip's red and green) or one light glows in the mix of its lit
// LEDs' colours in linear light, as bright as its brightest member; red and yellow-green both lit glow yellow. A light
// without a colour is white, or the skin's colour for it.
//
// How bright a level shows (`shown`): a level is the LED's duty, so its light is proportional to it, while a glow's
// opacity is an encoded value whose light goes as its power 2.2. A glow is drawn at the level's sRGB encoding, so a
// fade the firmware steps through its cube curve looks even on the page too, and an LED at a twentieth of full duty
// glows as plainly as on the phone.
//
// On the phone's picture the lights are shown as played: a report's peak for one frame, then its level now (a flash
// shorter than the window still shows). Under `prefers-reduced-motion`, a steady glow: each light's mean over the last
// two seconds, a step every half second (`Steady`).

import { linearToSrgb, srgbToLinear } from "@ngfxe/ui-tokens/color";

import type { FaceLight, LightLevel, LightsReport } from "../../core/types";

/** A place's glow: its colour (sRGB at full brightness, 0..255) and level (0..1). */
export interface Glow {
  rgb: [number, number, number];
  level: number;
}

const DARK: Glow = { rgb: [255, 255, 255], level: 0 };

export function toLinear(c: number): number {
  return srgbToLinear(c / 255);
}

export function toSrgb(v: number): number {
  return Math.round(Math.min(1, Math.max(0, linearToSrgb(v))) * 255);
}

/** A level (0..1, the LED's duty, linear) as a glow's opacity: its sRGB encoding. */
export function shown(level: number): number {
  return toSrgb(level) / 255;
}

/** The face's lights a place names: a light by id, or every member of a group. */
export function membersOf(lights: readonly FaceLight[], name: string): number[] {
  const out: number[] = [];
  lights.forEach((l, i) => {
    if (l.id === name || l.group === name) out.push(i);
  });
  return out;
}

/** The glow of `members` at `levels` (percent, the face's order); `colour` where a lit member gives none. */
export function glowOf(
  lights: readonly FaceLight[],
  members: readonly number[],
  levels: readonly number[],
  colour: [number, number, number] | null = null,
): Glow {
  let level = 0;
  const mix = [0, 0, 0];
  for (const i of members) {
    const l = lights[i];
    const v = levels[i] ?? 0;
    if (l === undefined || v <= 0) continue;
    level = Math.max(level, v / 100);
    const rgb = l.rgb ?? colour ?? [255, 255, 255];
    const weight = (v / 100) * Math.max(1, l.leds);
    for (let c = 0; c < 3; c++) mix[c] = (mix[c] ?? 0) + toLinear(rgb[c] ?? 255) * weight;
  }
  if (level === 0) return DARK;
  const top = Math.max(mix[0] ?? 0, mix[1] ?? 0, mix[2] ?? 0, 1e-9);
  return { rgb: [toSrgb((mix[0] ?? 0) / top), toSrgb((mix[1] ?? 0) / top), toSrgb((mix[2] ?? 0) / top)], level };
}

/** Whether the face lists a light that signals (the Phone lights stage is offered then). */
export function signals(lights: readonly FaceLight[]): boolean {
  return lights.some((l) => l.signals);
}

/** The page's lights: the face's list and the latest report, told to every listener. */
export class LightsHub {
  lights: readonly FaceLight[] = [];
  /** The latest report's levels now, percent, in the face's order. */
  now: number[] = [];
  mean: number[] = [];
  peak: number[] = [];
  private listeners = new Set<(r: LightsReport | null) => void>();

  /** A phone opened: its face's lights, all dark. */
  open(lights: readonly FaceLight[]): void {
    this.lights = lights;
    this.now = lights.map(() => 0);
    this.mean = [...this.now];
    this.peak = [...this.now];
    this.tell(null);
  }

  publish(r: LightsReport): void {
    const take = (f: (l: LightLevel) => number) => this.lights.map((_, i) => (r.levels[i] ? f(r.levels[i]) : 0));
    this.now = take((l) => l.now);
    this.mean = take((l) => l.mean);
    this.peak = take((l) => l.peak);
    this.tell(r);
  }

  /** Listens (`null`: the lights opened afresh); the function returned stops it. */
  listen(f: (r: LightsReport | null) => void): () => void {
    this.listeners.add(f);
    return () => {
      this.listeners.delete(f);
    };
  }

  private tell(r: LightsReport | null): void {
    for (const f of this.listeners) f(r);
  }
}

/** How long a steady glow averages and how often it steps, ms. */
const STEADY_SPAN_MS = 2000;
export const STEADY_STEP_MS = 500;

/** A steady glow's average: each light's mean over the last STEADY_SPAN_MS, the reports' means weighted by how long
 *  each held. */
export class Steady {
  private samples: { at: number; levels: readonly number[] }[] = [];

  /** A report's means at `at` (ms). */
  take(at: number, means: readonly number[]): void {
    this.samples.push({ at, levels: [...means] });
    while (this.samples.length > 1 && (this.samples[1]?.at ?? at) <= at - STEADY_SPAN_MS) this.samples.shift();
  }

  /** The levels to show at `at`: each light's mean over the span (the latest sample holding until now). */
  levels(at: number, n: number): number[] {
    const from = at - STEADY_SPAN_MS;
    const sum = new Array<number>(n).fill(0);
    let total = 0;
    this.samples.forEach((s, k) => {
      const start = Math.max(s.at, from);
      const end = this.samples[k + 1]?.at ?? at;
      const held = Math.max(0, end - start);
      if (held === 0) return;
      total += held;
      for (let i = 0; i < n; i++) sum[i] = (sum[i] ?? 0) + (s.levels[i] ?? 0) * held;
    });
    return sum.map((v) => (total > 0 ? Math.round(v / total) : 0));
  }
}

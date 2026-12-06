// SPDX-License-Identifier: MPL-2.0
// The Phone lights stage: Screen light's halo (one layer, its opacity the level; `Stage.tsx`'s painter,
// `./ambient.ts`'s `Light`) lit by the phone's own lights instead of its screen. Its only source is the core's lights
// reports (`./lights.ts`'s hub); nothing is read back.
//
// Which lights: the face's that signal (`FaceLight.signals`: a grip, an indicator; never the display's or the keypad's,
// or a lit phone would glow white all day), each group in the zone of its edge (left, right, top, bottom; front or back
// in `centre`). A zone's colour mixes its lit groups in linear light (`glowOf`).
//
// How it follows (`Follower`): it rises within one turn (TURN_MS) to the report's peak, so a flash shorter than a turn
// still shows, and falls towards its mean with FALL_TAU_MS. Turns run 25 a second from a change until the glow settles,
// none otherwise. The follow and the limits work in the LEDs' levels; what is drawn is that level as a glow shows it
// (`./lights.ts`'s `shown`), so the limits hold for what is seen.
//
// No flash may strobe the room (WCAG 2.2 SC 2.3.1, level A: at most three flashes a second, a flash being a pair of
// opposing changes of a tenth of the luminance or more, red the stricter; the glow is a large area and the 3220's
// lights are red). These limits always hold on the stage:
// 1. At most three rises a second: after a rise of a tenth of the full level or more, the next comes a third of a
//   second later at the earliest (FLASH_GAP_MS); until then the glow falls by less than a tenth (FLASH_STEP). Faster
//   lights merge into a steady glow with a ripple below the threshold.
// 2. Red taken down: a colour whose red is 80 % or more of its channels' sum (linear light, as the guidance measures
//   it) is drawn towards amber, its red RED_SHARE of the sum.
// 3. Under `prefers-reduced-motion`, no flashing: a steady glow at each group's mean over the last two seconds, a step
//   every half second (`./lights.ts`'s `Steady`); the lights on the phone's picture likewise.
//
// The lights on the phone's picture, a small area, are shown as played (`ViewLights.tsx`).

import { luminanceRgb } from "@ngfxe/ui-tokens/color";

import type { FaceLight } from "../../core/types";
import type { Glow as AmbientGlow, Light, Zone } from "./ambient";
import { OUT, ZONES } from "./ambient";
import { glowOf, shown, toLinear, toSrgb } from "./lights";
import { roundHundredths } from "../../shared/lib/round";

/** A turn's length while the glow moves: 25 a second. */
export const TURN_MS = 40;
/** The fall's time constant: 63 % of a fall in this time. */
const FALL_TAU_MS = 300;
/** The least time between two flashes (rises of a tenth or more): three a second at most. */
export const FLASH_GAP_MS = 1000 / 3;
export const FLASH_STEP = 0.1;
/** Red's largest share of a colour's channels (linear light; the guidance's saturated red is 0.8 or more). */
export const RED_SHARE = 0.78;
/** A glow this close to its goal has settled: the turns stop. */
const SETTLED = 0.004;

function zoneOf(l: FaceLight): Zone {
  switch (l.edge) {
    case "left":
      return "left";
    case "right":
      return "right";
    case "top":
      return "top";
    case "bottom":
      return "bottom";
    default:
      return "centre";
  }
}

/** The face's signalling lights by zone (indices into the face's lights); a zone no light signals in has none. */
function zonesOfFace(lights: readonly FaceLight[]): Record<Zone, number[]> {
  const out: Record<Zone, number[]> = { top: [], bottom: [], left: [], right: [], centre: [] };
  lights.forEach((l, i) => {
    if (l.signals) out[zoneOf(l)].push(i);
  });
  return out;
}

/** A colour with its red taken down (rule 2): red at most RED_SHARE of the channels' sum in linear light, the rest
 *  raised towards amber (green, then blue). sRGB at full brightness, 0..255. */
export function redTakenDown(rgb: readonly [number, number, number]): [number, number, number] {
  const [r, g, b] = rgb.map(toLinear) as [number, number, number];
  const sum = r + g + b;
  if (sum <= 0 || r / sum < RED_SHARE) return [rgb[0], rgb[1], rgb[2]];
  // the green that brings red's share to RED_SHARE: r / (r + g' + b) = RED_SHARE
  const g2 = Math.max(g, r / RED_SHARE - r - b);
  const top = Math.max(r, g2, b);
  return [toSrgb(r / top), toSrgb(g2 / top), toSrgb(b / top)];
}

/** One zone's level as drawn (rule 1 and the follow). */
export class ZoneFollower {
  level = 0;
  /** The time of the last admitted rise (a flash) and the level it rose to. */
  private riseAt = Number.NEGATIVE_INFINITY;
  private held = 0;
  /** The lowest the glow has been since that rise. */
  private trough = 0;

  /** One turn at `now` (ms), `dt` since the last: towards `up` (the zone's highest since the last turn: the rise) and
   *  `down` (its level overall now: the fall). */
  turn(now: number, dt: number, up: number, down: number): void {
    let l = this.level;
    if (up > l + 1e-9) {
      const flash = up - this.trough >= FLASH_STEP;
      if (flash && now - this.riseAt < FLASH_GAP_MS) {
        // not admitted: the glow rises, but by less than a flash above its lowest since the last
        l = Math.max(l, Math.min(up, this.trough + FLASH_STEP * 0.95));
      } else {
        l = up;
        if (flash) {
          this.riseAt = now;
          this.held = l;
          this.trough = l;
        }
      }
    } else if (down < l) {
      l = l + (down - l) * (1 - Math.exp(-Math.max(0, dt) / FALL_TAU_MS));
      // within a third of a second of a flash the glow falls by less than a tenth
      if (now - this.riseAt < FLASH_GAP_MS) l = Math.max(l, this.held - FLASH_STEP * 0.95);
      if (l < SETTLED) l = down <= 0 ? 0 : l;
    }
    this.level = l;
    this.trough = Math.min(this.trough, l);
  }

  /** Whether it has reached `down` and holds there. */
  settled(down: number): boolean {
    return Math.abs(this.level - down) < SETTLED;
  }
}

const NONE: AmbientGlow = { rgb: [0, 0, 0], a: 0, k: 1 };

/** The stage's light from each zone's level (0..1) and colour: the brightest zone's level as a glow shows it (`shown`),
 *  each zone's share, its colour with red taken down, and its lift as `./ambient.ts` computes it. Rounded as there, so
 *  a light that has all but settled is no longer written. */
export function lightOfZones(levels: Record<Zone, number>, colours: Record<Zone, [number, number, number]>): Light {
  const top = shown(Math.min(1, Math.max(...ZONES.map((z) => levels[z]))));
  const level = roundHundredths(top);
  if (level <= 0) return OUT;
  const zone = (z: Zone): AmbientGlow => {
    const a = Math.round((shown(Math.min(1, levels[z])) / top) * 50) / 50;
    if (a <= 0) return NONE;
    const rgb = redTakenDown(colours[z]);
    const lum = luminanceRgb(rgb[0] / 255, rgb[1] / 255, rgb[2] / 255);
    const k = Math.round(Math.min(2.2, Math.max(1e-6, lum) ** -0.45) * 20) / 20;
    return { rgb, a, k };
  };
  return {
    level,
    zones: {
      top: zone("top"),
      bottom: zone("bottom"),
      left: zone("left"),
      right: zone("right"),
      centre: zone("centre"),
    },
  };
}

/** What the follower needs of the page. */
interface FollowerHost {
  now(): number;
  later(f: () => void, ms: number): () => void;
  show(l: Light): void;
  hidden(): boolean;
}

/** The stage's light from the phone's lights: given each report (`report`: the lights' peaks and means, percent), it
 *  turns every TURN_MS until the glow settles and draws what changed; `stop` ends it. Under reduced motion (`reduced`)
 *  it draws each zone's steady mean instead, given every half second by its caller. */
export class Follower {
  private zones: Record<Zone, number[]>;
  private followers: Record<Zone, ZoneFollower>;
  private up: Record<Zone, number>;
  private down: Record<Zone, number>;
  private colour: Record<Zone, [number, number, number]>;
  private last = Number.NaN;
  private cancel: (() => void) | null = null;
  private shown = "";
  private host: FollowerHost;
  private lights: readonly FaceLight[];

  constructor(host: FollowerHost, lights: readonly FaceLight[]) {
    this.host = host;
    this.lights = lights;
    this.zones = zonesOfFace(lights);
    const each = <T>(f: () => T) => ({ top: f(), bottom: f(), left: f(), right: f(), centre: f() });
    this.followers = each(() => new ZoneFollower());
    this.up = each(() => 0);
    this.down = each(() => 0);
    this.colour = each((): [number, number, number] => [255, 255, 255]);
  }

  /** A report: each zone's brightest group's peak (taken by the next turn) and mean, and its colour now. */
  report(peaks: readonly number[], means: readonly number[], nows: readonly number[]): void {
    for (const z of ZONES) {
      const m = this.zones[z];
      if (m.length === 0) continue;
      const peak = glowOf(this.lights, m, peaks);
      const mean = glowOf(this.lights, m, means);
      const now = glowOf(this.lights, m, nows);
      this.up[z] = Math.max(this.up[z], peak.level);
      this.down[z] = mean.level;
      const lit = now.level > 0 ? now : peak.level > 0 ? peak : mean;
      if (lit.level > 0) this.colour[z] = lit.rgb;
    }
    this.wake();
  }

  /** Draws each zone at `levels` with no follow (reduced motion: the steady means), in the colours of `nows`. */
  steady(levels: readonly number[]): void {
    const out = { top: 0, bottom: 0, left: 0, right: 0, centre: 0 };
    for (const z of ZONES) {
      const m = this.zones[z];
      if (m.length === 0) continue;
      const g = glowOf(this.lights, m, levels);
      out[z] = g.level;
      if (g.level > 0) this.colour[z] = g.rgb;
    }
    this.draw(out);
  }

  private wake(): void {
    if (this.cancel !== null) return;
    this.last = this.host.now();
    this.cancel = this.host.later(() => {
      this.cancel = null;
      this.turn();
    }, TURN_MS);
  }

  private turn(): void {
    const now = this.host.now();
    const dt = Number.isNaN(this.last) ? TURN_MS : now - this.last;
    this.last = now;
    const levels = { top: 0, bottom: 0, left: 0, right: 0, centre: 0 };
    let settled = true;
    for (const z of ZONES) {
      const f = this.followers[z];
      f.turn(now, dt, this.up[z], this.down[z]);
      // the peak is taken: the next rise is the next report's
      this.up[z] = 0;
      levels[z] = f.level;
      settled &&= f.settled(this.down[z]);
    }
    if (!this.host.hidden()) this.draw(levels);
    if (!settled) {
      this.cancel = this.host.later(() => {
        this.cancel = null;
        this.turn();
      }, TURN_MS);
    }
  }

  private draw(levels: Record<Zone, number>): void {
    const l = lightOfZones(levels, this.colour);
    const key = JSON.stringify(l);
    if (key === this.shown) return;
    this.shown = key;
    this.host.show(l);
  }

  stop(): void {
    this.cancel?.();
    this.cancel = null;
  }
}

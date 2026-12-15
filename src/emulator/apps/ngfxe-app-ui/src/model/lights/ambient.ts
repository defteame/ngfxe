// SPDX-License-Identifier: MPL-2.0
// The Screen light stage: an ambient backlight whose colours follow the phone's screen. The screen's own canvas (no new
// data from the core) is drawn into a SIDE × SIDE canvas a few times a second; its zones (the top, bottom, left and
// right bands, and the whole picture behind the phone) are averaged in linear light, each colour leaning to what is
// coloured in it (VIVID: a phone's screen is mostly white with a little colour). The zones follow the picture through a
// low-pass (TAU_MS, in sRGB values so the light rises and falls evenly): a scrolling menu or a blinking cursor does not
// flicker.
//
// The stage draws the light's level (the brightest zone's brightness times the screen's backlight) as one layer's
// opacity, which costs no paint, and per zone a glow (its hue at full brightness and its share of the level), repainted
// only when a colour or share changes. Nothing animates between turns: the light moves a step a turn. A black or unlit
// screen, or a phone switched off, lights nothing.
//
// The sampling runs on the page's timers, never in the emulator's loop. It stops while the page is hidden or the
// machine is paused, slows to two a second while the picture holds still (a key or click wakes it: `nudge`), rests once
// the light is out, and backs off while samples are expensive (SHARE). Under `prefers-reduced-motion` it follows slowly
// (REDUCED_TAU_MS), a step every STILL_MS.

import { linearToSrgb, srgbToLinear } from "@ngfxe/ui-tokens/color";

/** The sampled picture's side, pixels: a 128-pixel screen's 4 × 4 blocks, small enough to read back at once, fine
 *  enough that a coloured mark keeps its colour. */
export const SIDE = 32;
/** A side zone's depth, a fraction of the picture (a coloured header of a fifth of the screen lights the top). */
export const BAND = 0.3;
/** Sampling while the picture changes or the light settles: 12.5 a second. */
export const FAST_MS = 80;
/** Sampling while the level has far to go (more than FAR: the screen lit or put out, the phone switched on or off): 25
 *  a second, each step half as large. */
export const QUICK_MS = 40;
export const FAR = 0.1;
/** Sampling once the picture holds still and the light has settled: 2 a second. */
export const STILL_MS = 500;
/** How long the sampling stays at FAST_MS after a key or click (`nudge`): the picture is about to change. */
export const ALERT_MS = 1000;
/** A machine set running again is first read this long after: by then it has drawn, and a machine run in shorter slices
 *  (the web tier's driver typing, 60 ms at a time) is not read at all. */
export const RESUME_MS = 250;
/** The most of the page's time samples may take: after two in a row that each took `c` ms or more, none for `c / SHARE`
 *  (BACK_OFF_MS at most). A sample costs half a millisecond; a read-back stalled 100 ms behind starved graphics waits
 *  0.4 s. One slow sample (the first, which sets the canvas up, or a collector pause) is no reason to wait. */
export const SHARE = 0.25;
export const BACK_OFF_MS = 2000;
/** The low-pass time constant: 63 % of a change in this time, 95 % in three. */
export const TAU_MS = 450;
/** Under `prefers-reduced-motion`: a slow follow, a step every STILL_MS. */
export const REDUCED_TAU_MS = 2000;
/** How far a zone's colour leans from its plain average to the hue of its coloured pixels: VIVID times their share
 *  (mean saturation), wholly from a third. A blue title bar over white lights blue; white with a few coloured marks
 *  stays white. */
export const VIVID = 3;
/** A pixel darker than this (brightest channel, linear) has no hue. */
const HUELESS = 0.02;
/** A zone darker than this (brightest channel, 0..1 sRGB) lights nothing. */
const KNEE = 0.06;
/** The most a low-luminance colour (a saturated blue or red) is lifted over white's strength (`Glow.k`). */
export const LIFT_MAX = 2.2;

export const ZONES = ["top", "bottom", "left", "right", "centre"] as const;
export type Zone = (typeof ZONES)[number];

/** A zone's light: red, green and blue in linear light, 0..1. */
export interface Rgb {
  r: number;
  g: number;
  b: number;
}

type Zones = Record<Zone, Rgb>;

/** A zone's glow as the stage draws it: its colour (sRGB at full brightness, 0..255), its share of the level (0..1, the
 *  brightest zone's 1), and its lift (1..LIFT_MAX): how much stronger than white a theme may draw it, since a saturated
 *  colour carries little luminance (on the dark theme a blue screen then lights the room as a white one does, and the
 *  stage's text keeps its contrast). */
export interface Glow {
  rgb: [number, number, number];
  a: number;
  k: number;
}

/** The stage's light as drawn: its level (0..1, the brightest zone's brightness times the screen's light) and each
 *  zone's glow. */
export interface Light {
  level: number;
  zones: Record<Zone, Glow>;
}

const BLACK: Rgb = { r: 0, g: 0, b: 0 };
export const DARK: Zones = { top: BLACK, bottom: BLACK, left: BLACK, right: BLACK, centre: BLACK };
const NONE: Glow = { rgb: [0, 0, 0], a: 0, k: 1 };
export const OUT: Light = { level: 0, zones: { top: NONE, bottom: NONE, left: NONE, right: NONE, centre: NONE } };

const LINEAR = Float64Array.from({ length: 256 }, (_, v) => srgbToLinear(v / 255));

function encode(l: number): number {
  return linearToSrgb(Math.min(1, Math.max(0, l)));
}

function decode(v: number): number {
  return srgbToLinear(Math.min(1, Math.max(0, v)));
}

function each(z: Zones, f: (v: number) => number): Zones {
  const of = (c: Rgb): Rgb => ({ r: f(c.r), g: f(c.g), b: f(c.b) });
  return { top: of(z.top), bottom: of(z.bottom), left: of(z.left), right: of(z.right), centre: of(z.centre) };
}

/** The zones' lights of a `w` × `h` RGBA picture (as `getImageData` gives it), in linear light; a transparent pixel is
 *  black. The side zones are the bands BAND deep along each edge (corners in two); `centre` is the whole picture. A
 *  zone's brightness is its plain average's; its colour leans from that to the mean hue of its coloured pixels (each at
 *  full brightness, weighted by saturation), by VIVID times their share. */
export function zonesOf(px: ArrayLike<number>, w: number, h: number): Zones {
  const bw = Math.max(1, Math.round(w * BAND));
  const bh = Math.max(1, Math.round(h * BAND));
  // per zone, in ZONES' order: the colour sums, the pixel count, the saturation-weighted hue sums, the saturation sum
  const sum = ZONES.map(() => ({ r: 0, g: 0, b: 0, n: 0, hr: 0, hg: 0, hb: 0, s: 0 }));
  const [top, bottom, left, right, centre] = sum as [Sum, Sum, Sum, Sum, Sum];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      const a = (px[i + 3] ?? 0) / 255;
      const r = (LINEAR[px[i] ?? 0] ?? 0) * a;
      const g = (LINEAR[px[i + 1] ?? 0] ?? 0) * a;
      const b = (LINEAR[px[i + 2] ?? 0] ?? 0) * a;
      const m = Math.max(r, g, b);
      const s = m > HUELESS ? (m - Math.min(r, g, b)) / m : 0;
      const k = s > 0 ? s / m : 0;
      add(centre, r, g, b, k, s);
      if (y < bh) add(top, r, g, b, k, s);
      if (y >= h - bh) add(bottom, r, g, b, k, s);
      if (x < bw) add(left, r, g, b, k, s);
      if (x >= w - bw) add(right, r, g, b, k, s);
    }
  }
  return { top: light(top), bottom: light(bottom), left: light(left), right: light(right), centre: light(centre) };
}

/** A pixel into a zone's sums: its colour, and its hue (the colour times `k`, at full brightness) weighted by `s`. */
function add(z: Sum, r: number, g: number, b: number, k: number, s: number): void {
  z.r += r;
  z.g += g;
  z.b += b;
  z.n += 1;
  z.hr += r * k;
  z.hg += g * k;
  z.hb += b * k;
  z.s += s;
}

interface Sum {
  r: number;
  g: number;
  b: number;
  n: number;
  hr: number;
  hg: number;
  hb: number;
  s: number;
}

function light(z: Sum): Rgb {
  const n = Math.max(1, z.n);
  const plain = { r: z.r / n, g: z.g / n, b: z.b / n };
  const m = Math.max(plain.r, plain.g, plain.b);
  const hm = Math.max(z.hr, z.hg, z.hb);
  const t = Math.min(1, (z.s / n) * VIVID);
  if (m <= 0 || hm <= 0 || t <= 0) return plain;
  // both at full brightness, mixed, and back to the zone's own brightness
  const r = (plain.r / m) * (1 - t) + (z.hr / hm) * t;
  const g = (plain.g / m) * (1 - t) + (z.hg / hm) * t;
  const b = (plain.b / m) * (1 - t) + (z.hb / hm) * t;
  const f = m / Math.max(r, g, b);
  return { r: r * f, g: g * f, b: b * f };
}

/** The low-pass step: the share of the way covered in `dtMs` with time constant `tauMs`. */
export function follow(dtMs: number, tauMs: number): number {
  if (dtMs <= 0) return 0;
  return 1 - Math.exp(-dtMs / Math.max(1, tauMs));
}

export function approach(from: Zones, to: Zones, k: number): Zones {
  const mix = (a: Rgb, b: Rgb): Rgb => ({
    r: a.r + (b.r - a.r) * k,
    g: a.g + (b.g - a.g) * k,
    b: a.b + (b.b - a.b) * k,
  });
  return {
    top: mix(from.top, to.top),
    bottom: mix(from.bottom, to.bottom),
    left: mix(from.left, to.left),
    right: mix(from.right, to.right),
    centre: mix(from.centre, to.centre),
  };
}

const near = (v: number, step: number) => Math.round(Math.round(v / step) * step * 1000) / 1000;

/** The stage's light from the zones in sRGB values (`encode`) under the screen's light `screen` (0..1). The level is
 *  the brightest zone's brightest channel (nothing below KNEE) times the screen's light. A zone's glow: its colour with
 *  the brightest channel raised to the top; its share, its brightest channel against the brightest zone's; its lift,
 *  the colour's relative luminance (WCAG) to the power −0.45, at most LIFT_MAX (the alpha that matches white at 1 on a
 *  dark backdrop). Colours and shares are ratios, so a picture fading as a whole moves the level alone. Each value is
 *  rounded (level to hundredths, channels to threes of 255, shares to fiftieths, lifts to twentieths), so a light that
 *  has all but settled is no longer written. */
function drawn(d: Zones, screen: number): Light {
  const top = Math.max(...ZONES.map((n) => Math.max(d[n].r, d[n].g, d[n].b)));
  const level = near(Math.max(0, (top - KNEE) / (1 - KNEE)) * Math.min(1, Math.max(0, screen)), 0.01);
  if (level <= 0) return OUT;
  const glow = (c: Rgb): Glow => {
    const m = Math.max(c.r, c.g, c.b);
    const a = near(m / top, 0.02);
    if (a <= 0) return NONE;
    const luminance = 0.2126 * decode(c.r / m) + 0.7152 * decode(c.g / m) + 0.0722 * decode(c.b / m);
    const ch = (v: number) => near((v / m) * 255, 3);
    return { rgb: [ch(c.r), ch(c.g), ch(c.b)], a, k: near(Math.min(LIFT_MAX, luminance ** -0.45), 0.05) };
  };
  return {
    level,
    zones: {
      top: glow(d.top),
      bottom: glow(d.bottom),
      left: glow(d.left),
      right: glow(d.right),
      centre: glow(d.centre),
    },
  };
}

/** The stage's light from the linear zones (`zonesOf`) under the screen's light (0..1). */
export function lightOf(z: Zones, screen: number): Light {
  return drawn(each(z, encode), screen);
}

function sameGlow(a: Glow, b: Glow): boolean {
  if (a.a !== b.a) return false;
  return a.a === 0 || (a.k === b.k && a.rgb[0] === b.rgb[0] && a.rgb[1] === b.rgb[1] && a.rgb[2] === b.rgb[2]);
}

function sameLight(a: Light, b: Light): boolean {
  if (a.level !== b.level) return false;
  return a.level === 0 || ZONES.every((z) => sameGlow(a.zones[z], b.zones[z]));
}

export function lit(l: Light): boolean {
  return l.level > 0;
}

/** A zone's strength, 0..1: its share of the level. */
export function strength(l: Light, z: Zone): number {
  return l.level * l.zones[z].a;
}

/** What the light needs of the page. */
export interface AmbientHost {
  /** The screen's picture now, SIDE × SIDE RGBA; null when there is none. */
  read(): ArrayLike<number> | null;
  show(light: Light): void;
  /** Milliseconds, monotonic. */
  now(): number;
  /** Calls `f` after `ms`; the function returned cancels it. */
  later(f: () => void, ms: number): () => void;
  /** Whether the page is hidden: nothing is sampled then. */
  hidden(): boolean;
}

/** The light's loop: `start` it, give it the screen's light (`setLight`) and whether the machine is paused
 *  (`setPaused`), `wake` it when the page shows again, `nudge` it on a key or click, `stop` it. Each turn reads the
 *  picture, moves the light towards it, draws what changed and schedules the next: FAST_MS while anything moves
 *  (QUICK_MS while the level has far to go) or just after a nudge, STILL_MS once still; none while the page is hidden,
 *  the light is out (a light coming back restarts it), or the machine is paused and the light has settled. The light
 *  starts dark: no colour shows before the first read. It moves in sRGB values, so each step looks as large as the
 *  last, and the first step after a still spell is a FAST_MS one however long the spell (the light sets off, it does
 *  not jump). */
export class AmbientLight {
  /** The zones' light now, in sRGB values (`encode`). */
  private zones: Zones = DARK;
  private level = 0;
  private target = 0;
  private shown: Light = OUT;
  private last = Number.NaN;
  private seen: string | null = null;
  /** The zones as last read: where the light goes while nothing is read (the machine paused). */
  private read: Zones = DARK;
  private paused = false;
  /** When the machine last ran again (`setPaused`): nothing is read for RESUME_MS after. */
  private resumed = Number.NEGATIVE_INFINITY;
  /** What the previous read cost, ms (SHARE counts two in a row). */
  private cost = 0;
  private cancel: (() => void) | null = null;
  /** The delay of the waiting turn (`cancel`). */
  private waiting = 0;
  /** Until when sampling stays fast (`nudge`). */
  private alert = Number.NEGATIVE_INFINITY;
  private running = false;
  private readonly host: AmbientHost;
  private reduced: boolean;

  constructor(host: AmbientHost, reduced = false) {
    this.host = host;
    this.reduced = reduced;
  }

  /** Starts the loop, the first turn at once. */
  start(): void {
    this.running = true;
    this.last = Number.NaN;
    this.schedule(0);
  }

  /** Stops the loop; what was drawn stays (the stage clears it). */
  stop(): void {
    this.running = false;
    this.cancel?.();
    this.cancel = null;
  }

  /** The screen's light, 0..1 (0: unlit, or the phone off). */
  setLight(v: number): void {
    this.target = Math.min(1, Math.max(0, v));
    this.wake();
  }

  setReduced(r: boolean): void {
    this.reduced = r;
  }

  /** The machine is paused, or runs again. Paused, nothing is read: the light finishes its way, then the loop rests.
   *  Running again, the next read is RESUME_MS on, whatever turn was waiting. */
  setPaused(paused: boolean): void {
    if (paused === this.paused) return;
    this.paused = paused;
    if (paused || !this.running) return;
    this.resumed = this.host.now();
    if (this.cancel === null) {
      this.last = Number.NaN;
      this.schedule(RESUME_MS);
    }
  }

  /** A turn soon, if the loop is resting (the page shown again, the light back). */
  wake(): void {
    if (this.running && this.cancel === null) {
      this.last = Number.NaN;
      this.schedule(0);
    }
  }

  /** A key or click: the next turn is at most a fast turn away, and turns stay fast for ALERT_MS. Nothing while the
   *  light is out or the loop rests. */
  nudge(): void {
    if (!this.running || this.cancel === null) return;
    this.alert = this.host.now() + ALERT_MS;
    if (this.waiting > FAST_MS) this.schedule(FAST_MS);
  }

  get light(): Light {
    return this.shown;
  }

  private schedule(ms: number): void {
    this.cancel?.();
    this.waiting = ms;
    this.cancel = this.host.later(() => {
      this.cancel = null;
      this.turn();
    }, ms);
  }

  /** One turn. */
  private turn(): void {
    if (!this.running || this.host.hidden()) return;
    const t = this.host.now();
    const since = Number.isNaN(this.last) ? 0 : t - this.last;
    this.last = t;
    // read while there is light to draw and the machine has run for RESUME_MS; else the last read stands
    const held = this.paused || t - this.resumed < RESUME_MS;
    const reading = this.target > 0 && !held;
    const px = reading ? this.host.read() : null;
    const cost = reading ? this.host.now() - t : 0;
    const dear = Math.min(cost, this.cost);
    this.cost = cost;
    const raw = px ? zonesOf(px, SIDE, SIDE) : held && this.target > 0 ? this.read : DARK;
    this.read = raw;
    const key = reading ? (px ? ZONES.map((z) => `${raw[z].r},${raw[z].g},${raw[z].b}`).join(";") : null) : this.seen;
    const changed = key !== this.seen;
    this.seen = key;
    const tau = this.reduced ? REDUCED_TAU_MS : TAU_MS;
    // a change after a still spell (or a late turn): its first step no longer than a fast turn's
    const k = follow(Math.min(since, changed ? FAST_MS : 1000), tau);
    this.zones = approach(this.zones, each(raw, encode), k);
    this.level += (this.target - this.level) * k;
    const now = drawn(this.zones, this.level);
    if (!sameLight(now, this.shown)) {
      this.shown = now;
      this.host.show(now);
    }
    const goal = lightOf(raw, this.target);
    const settled = sameLight(now, goal);
    // nothing to draw or read: the loop rests (the light back, or the machine running, restarts it)
    if (settled && (this.paused || (this.target === 0 && !lit(now)))) return;
    // just set running and settled: the next turn is the first that reads
    if (settled && held) {
      this.schedule(Math.max(FAST_MS, this.resumed + RESUME_MS - t));
      return;
    }
    let next = FAST_MS;
    if (this.reduced) next = STILL_MS;
    else if (settled && !changed) next = t < this.alert ? FAST_MS : STILL_MS;
    else if (Math.abs(goal.level - now.level) > FAR) next = QUICK_MS;
    // expensive samples are not asked for again soon (SHARE)
    this.schedule(Math.max(next, Math.min(BACK_OFF_MS, dear / SHARE)));
  }
}

type Ctx2d = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/** The sample's own canvas, SIDE × SIDE, read back often so kept off the GPU: an `OffscreenCanvas` where there is one.
 */
function sampleCanvas(): Ctx2d | null {
  if (typeof OffscreenCanvas === "function") {
    return new OffscreenCanvas(SIDE, SIDE).getContext("2d", { willReadFrequently: true });
  }
  const c = document.createElement("canvas");
  c.width = SIDE;
  c.height = SIDE;
  return c.getContext("2d", { willReadFrequently: true });
}

/** A reader of the screen's canvas, drawn into a SIDE × SIDE canvas and read back; a canvas that cannot be read (none
 *  drawn yet, or a browser that refuses) reads as nothing. */
export function canvasReader(source: HTMLCanvasElement): () => ArrayLike<number> | null {
  let ctx: Ctx2d | null | undefined;
  return () => {
    try {
      // made once: a page without a 2D context is not asked again
      if (ctx === undefined) ctx = sampleCanvas();
      if (!ctx) return null;
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "medium";
      ctx.clearRect(0, 0, SIDE, SIDE);
      ctx.drawImage(source, 0, 0, SIDE, SIDE);
      return ctx.getImageData(0, 0, SIDE, SIDE).data;
    } catch {
      return null;
    }
  };
}

/** A glow's colour for the stage's CSS: the colour with its share as alpha; nothing lit is clear. */
export function colourOf(g: Pick<Glow, "rgb" | "a">): string {
  return g.a > 0 ? `rgb(${g.rgb[0]} ${g.rgb[1]} ${g.rgb[2]} / ${g.a})` : "rgb(0 0 0 / 0)";
}

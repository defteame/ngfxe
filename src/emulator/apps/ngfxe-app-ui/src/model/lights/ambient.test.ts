// SPDX-License-Identifier: MPL-2.0
// The Screen light: the zones of synthetic pictures, the light they give, and the loop over a fake clock.

import { describe, expect, it } from "vitest";

import {
  ALERT_MS,
  AmbientLight,
  approach,
  BACK_OFF_MS,
  BAND,
  colourOf,
  DARK,
  FAR,
  FAST_MS,
  follow,
  LIFT_MAX,
  lightOf,
  lit,
  OUT,
  QUICK_MS,
  REDUCED_TAU_MS,
  RESUME_MS,
  SHARE,
  SIDE,
  STILL_MS,
  strength,
  TAU_MS,
  ZONES,
  zonesOf,
  type AmbientHost,
  type Light,
} from "./ambient";

type Px = [number, number, number];

/** A SIDE × SIDE picture, RGBA, each pixel `f(x, y)`'s colour, opaque. */
function picture(f: (x: number, y: number) => Px): Uint8ClampedArray {
  const p = new Uint8ClampedArray(SIDE * SIDE * 4);
  for (let y = 0; y < SIDE; y++) {
    for (let x = 0; x < SIDE; x++) {
      const [r, g, b] = f(x, y);
      p.set([r, g, b, 255], (y * SIDE + x) * 4);
    }
  }
  return p;
}

const RED: Px = [255, 0, 0];
const BLACK: Px = [0, 0, 0];
const WHITE: Px = [255, 255, 255];
const redTop = picture((_, y) => (y < SIDE / 2 ? RED : BLACK));
const black = picture(() => BLACK);
const white = picture(() => WHITE);

/** The light of a picture under the screen's full light. */
const of = (p: Uint8ClampedArray, screen = 1) => lightOf(zonesOf(p, SIDE, SIDE), screen);

/** A host on a fake clock: its timers run as `advance` moves the clock; what was shown and read is kept. */
function fakeHost(frame: () => ArrayLike<number> | null) {
  let t = 0;
  let timers: { at: number; f: () => void; live: boolean }[] = [];
  const h = {
    shown: [] as Light[],
    reads: 0,
    delays: [] as number[],
    hidden: false,
    /** What a read costs, milliseconds of the clock. */
    cost: 0,
    host: {} as AmbientHost,
    /** Moves the clock `ms` on, running every timer due on the way, in order. */
    advance(ms: number) {
      const end = t + ms;
      for (;;) {
        const due = timers.filter((e) => e.live && e.at <= end).sort((a, b) => a.at - b.at)[0];
        if (!due) break;
        due.live = false;
        t = due.at;
        due.f();
      }
      timers = timers.filter((e) => e.live);
      // (a read that costs time may have run the clock past the end)
      t = Math.max(t, end);
    },
    /** Timers waiting. */
    pending: () => timers.filter((e) => e.live).length,
  };
  h.host = {
    read: () => {
      h.reads++;
      t += h.cost;
      return frame();
    },
    show: (l) => {
      h.shown.push(l);
    },
    now: () => t,
    later: (f, ms) => {
      h.delays.push(ms);
      const e = { at: t + ms, f, live: true };
      timers.push(e);
      return () => {
        e.live = false;
      };
    },
    hidden: () => h.hidden,
  };
  return h;
}

describe("the screen's zones", () => {
  it("light the top red from a red top half, and nothing from a black bottom", () => {
    const z = zonesOf(redTop, SIDE, SIDE);
    expect(z.top).toEqual({ r: 1, g: 0, b: 0 });
    expect(z.bottom).toEqual({ r: 0, g: 0, b: 0 });
    // the side bands run the picture's height: half red; the whole picture likewise
    expect(z.left.r).toBeCloseTo(0.5, 9);
    expect(z.right.r).toBeCloseTo(0.5, 9);
    expect(z.centre.r).toBeCloseTo(0.5, 9);
    const l = lightOf(z, 1);
    // the light's level is its brightest zone's; red carries a fifth of white's luminance: it may be drawn twice as
    // strong
    expect(l.level).toBe(1);
    expect(l.zones.top).toEqual({ rgb: [255, 0, 0], a: 1, k: 2 });
    expect(l.zones.bottom.a).toBe(0);
    // half the light in linear light: red at its full hue, its share the eye's (0.5 → 0.74 in sRGB, less the knee)
    expect(l.zones.left.rgb).toEqual([255, 0, 0]);
    expect(l.zones.left.a).toBeGreaterThan(0.6);
    expect(l.zones.left.a).toBeLessThan(0.8);
  });

  it("light a coloured header's band and not the rest", () => {
    // a blue header a fifth of the screen deep over white: the top band lights blue, the bottom white
    const l = of(picture((_, y) => (y < SIDE * 0.18 ? [20, 60, 200] : WHITE)));
    expect(l.zones.top.rgb[2]).toBe(255);
    expect(l.zones.top.rgb[0]).toBeLessThan(l.zones.top.rgb[2]);
    expect(l.zones.bottom).toEqual({ rgb: [255, 255, 255], a: 1, k: 1 });
  });

  it("lean to what is coloured: a zone a quarter red lights redder than its plain average, white stays white", () => {
    // the top band's left quarter red, the rest of the picture white
    const l = of(picture((x, y) => (y < Math.round(SIDE * BAND) && x < SIDE / 4 ? RED : WHITE)));
    // the plain average of a quarter red on white is pink, (255, 225, 225); the light is redder than that, and no red
    expect(l.zones.top.rgb[0]).toBe(255);
    expect(l.zones.top.rgb[1]).toBe(l.zones.top.rgb[2]);
    expect(l.zones.top.rgb[1]).toBeLessThan(200);
    expect(l.zones.top.rgb[1]).toBeGreaterThan(60);
    // as bright as its average: the colour leans, the brightness does not
    expect(l.zones.top.a).toBe(1);
    // the bottom band has no colour in it: white
    expect(l.zones.bottom).toEqual({ rgb: [255, 255, 255], a: 1, k: 1 });
    // a few coloured pixels on white paper: nearly white
    const dot = of(picture((x, y) => (x === SIDE / 2 && y === SIDE / 2 ? RED : WHITE)));
    expect(dot.zones.centre.rgb[1]).toBeGreaterThan(245);
    // grey has no hue: a grey picture is a dimmer white
    const grey = of(picture(() => [128, 128, 128]));
    expect(grey.zones.centre.rgb).toEqual([255, 255, 255]);
    expect(grey.level).toBeLessThan(0.6);
    expect(grey.zones.centre.a).toBe(1);
  });

  it("read a transparent picture as black", () => {
    const clear = new Uint8ClampedArray(SIDE * SIDE * 4).fill(255).map((v, i) => (i % 4 === 3 ? 0 : v));
    expect(lit(of(clear))).toBe(false);
  });

  it("give nothing for a black screen, an unlit one, or a near-black one", () => {
    expect(of(black)).toBe(OUT);
    expect(of(white, 0)).toBe(OUT);
    const dim = { r: 0.001, g: 0.001, b: 0.001 };
    expect(lit(lightOf({ top: dim, bottom: dim, left: dim, right: dim, centre: dim }, 1))).toBe(false);
    // the screen's light scales the level, not the colours nor their shares
    const half = of(white, 0.5);
    expect(half.level).toBe(0.5);
    expect(half.zones.top).toEqual({ rgb: [255, 255, 255], a: 1, k: 1 });
    expect(strength(half, "top")).toBe(0.5);
  });

  it("lift a colour of little luminance: white not at all, green a little, blue the most allowed", () => {
    const one = (c: Px) => of(picture(() => c)).zones.centre.k;
    expect(one(WHITE)).toBe(1);
    expect(one([0, 255, 0])).toBe(1.15);
    expect(one(RED)).toBe(2);
    expect(one([0, 0, 255])).toBe(LIFT_MAX);
    expect(one([0, 0, 120])).toBe(LIFT_MAX);
  });

  it("round what is drawn, and write a glow as its colour with its share", () => {
    // a colour's channels to threes of 255, a share to fiftieths, a lift to twentieths, the level to hundredths
    const l = of(
      picture((x) => (x < SIDE / 2 ? [200, 120, 40] : [97, 60, 20])),
      0.777,
    );
    expect(l.zones.left.rgb.every((c) => c % 3 === 0)).toBe(true);
    expect(Math.round(l.zones.right.a * 100) % 2).toBe(0);
    expect(l.zones.right.a).toBeLessThan(1);
    expect(Math.round(l.zones.left.k * 100) % 5).toBe(0);
    expect(Math.round(l.level * 1000) % 10).toBe(0);
    expect(colourOf(of(redTop).zones.top)).toBe("rgb(255 0 0 / 1)");
    expect(colourOf(of(redTop).zones.left)).toMatch(/^rgb\(255 0 0 \/ 0\.7\d?\)$/);
    expect(colourOf(of(redTop).zones.bottom)).toBe("rgb(0 0 0 / 0)");
    expect(ZONES.every((z) => colourOf(OUT.zones[z]) === "rgb(0 0 0 / 0)")).toBe(true);
  });
});

describe("the low-pass", () => {
  it("covers 63 % of a change in its time constant, and all of it in time", () => {
    expect(follow(TAU_MS, TAU_MS)).toBeCloseTo(1 - Math.exp(-1), 9);
    expect(follow(0, TAU_MS)).toBe(0);
    let z = DARK;
    for (let i = 0; i < 100; i++) z = approach(z, zonesOf(redTop, SIDE, SIDE), follow(FAST_MS, TAU_MS));
    expect(z.top.r).toBeCloseTo(1, 6);
  });
});

describe("the light's loop", () => {
  it("follows the screen smoothly, converges, then samples slowly while it holds still", () => {
    const h = fakeHost(() => redTop);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(2 * FAST_MS);
    // on its way: some light, not all of it
    expect(a.light.level).toBeGreaterThan(0);
    expect(a.light.level).toBeLessThan(1);
    expect(a.light.zones.top.rgb).toEqual([255, 0, 0]);
    // each step brighter than the last, never past the picture's
    h.advance(4000);
    const seen = h.shown.map((l) => strength(l, "top"));
    for (let i = 1; i < seen.length; i++) expect(seen[i]).toBeGreaterThanOrEqual(seen[i - 1] ?? 0);
    expect(a.light.level).toBe(1);
    expect(a.light.zones.top).toEqual({ rgb: [255, 0, 0], a: 1, k: 2 });
    expect(a.light.zones.bottom.a).toBe(0);
    // settled: nothing more drawn, the samples slower
    const drawn = h.shown.length;
    h.delays.length = 0;
    h.advance(2000);
    expect(h.shown.length).toBe(drawn);
    expect(h.delays.every((d) => d === STILL_MS)).toBe(true);
    a.stop();
    expect(h.pending()).toBe(0);
  });

  it("comes up from nothing in even steps: no colour before the first picture, no jump after a still spell", () => {
    let frame: Uint8ClampedArray | null = null;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    // lit, but no picture yet (the phone just powered on): nothing drawn, for as long as it lasts
    h.advance(3000);
    expect(h.shown).toEqual([]);
    expect(lit(a.light)).toBe(false);
    // the first picture, found on a slow turn: the light sets off from nothing, each step small
    frame = white;
    for (let i = 0; i < STILL_MS && h.shown.length === 0; i++) h.advance(1);
    const first = h.shown[0]?.level ?? 1;
    expect(first).toBeGreaterThan(0);
    expect(first).toBeLessThan(0.2);
    h.advance(4000);
    const steps = h.shown.map((l) => l.level);
    for (let i = 1; i < steps.length; i++) expect((steps[i] ?? 0) - (steps[i - 1] ?? 0)).toBeLessThan(0.2);
    expect(a.light.level).toBe(1);
    // settled and sampled slowly; the picture goes: the light sets off down in a step as small
    h.advance(3000);
    const before = h.shown.length;
    frame = black;
    for (let i = 0; i < STILL_MS && h.shown.length === before; i++) h.advance(1);
    expect(h.shown.length).toBe(before + 1);
    expect(a.light.level).toBeGreaterThan(0.8);
    a.stop();
  });

  it("moves the level alone while the whole picture fades: the colours and their shares are not written again", () => {
    let frame = white;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(4000);
    const before = h.shown.length;
    frame = black;
    h.advance(6000);
    const fade = h.shown.slice(before);
    expect(fade.length).toBeGreaterThan(10);
    // every step of the fade: a lower level, the same glows — but the last, which is out
    for (const l of fade.slice(0, -1)) {
      expect(ZONES.every((z) => l.zones[z].a === 1 && l.zones[z].rgb.every((c) => c === 255))).toBe(true);
    }
    expect(fade.at(-1)).toBe(OUT);
    // and with the screen's light: the level alone
    frame = white;
    h.advance(4000);
    const lit0 = h.shown.length;
    a.setLight(0.4);
    h.advance(4000);
    const dimmed = h.shown.slice(lit0);
    expect(dimmed.length).toBeGreaterThan(5);
    expect(dimmed.every((l) => ZONES.every((z) => l.zones[z].a === 1))).toBe(true);
    expect(a.light.level).toBe(0.4);
    a.stop();
    // a picture of several colours and brightnesses coming up from nothing: its glows the same at every step
    const dusk = picture((_, y) => [Math.round(40 + (215 * y) / SIDE), 60, Math.round(200 - (150 * y) / SIDE)]);
    const g = fakeHost(() => dusk);
    const b = new AmbientLight(g.host);
    b.setLight(1);
    b.start();
    g.advance(5000);
    expect(g.shown.length).toBeGreaterThan(10);
    expect(new Set(g.shown.map((l) => JSON.stringify(l.zones))).size).toBe(1);
    expect(new Set(g.shown.map((l) => l.level)).size).toBe(g.shown.length);
    expect(g.shown.at(-1)).toEqual(of(dusk));
    b.stop();
  });

  it("steps closer together while the level has far to go, and no closer for a small change", () => {
    let frame = white;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    // from nothing to a white screen: far to go — quick turns, then fast ones, then still
    h.advance(6000);
    const up = h.delays.filter((d) => d > 0);
    expect(up[0]).toBe(QUICK_MS);
    expect(up).toContain(FAST_MS);
    expect(up.at(-1)).toBe(STILL_MS);
    expect(up.indexOf(FAST_MS)).toBeGreaterThan(up.lastIndexOf(QUICK_MS));
    // a menu to the next (a little less white): never quick
    h.delays.length = 0;
    frame = picture((x) => (x < SIDE / 8 ? [200, 200, 200] : WHITE));
    h.advance(6000);
    expect(h.delays).toContain(FAST_MS);
    expect(h.delays).not.toContain(QUICK_MS);
    expect(Math.abs(a.light.level - 1)).toBeLessThan(FAR);
    a.stop();
  });

  it("samples twice a second while the picture holds still, and at once after a key or a click", () => {
    let frame = white;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(6000);
    // still: two samples a second
    const reads = h.reads;
    h.advance(10000);
    expect(h.reads - reads).toBe(10000 / STILL_MS);
    // the person presses a key; the picture changes with it: found within a fast turn, not a still one
    a.nudge();
    frame = black;
    const drawn = h.shown.length;
    h.advance(FAST_MS);
    expect(h.shown.length).toBe(drawn + 1);
    // and the turns stay fast for a while after a key even if nothing came of it
    frame = white;
    h.advance(8000);
    a.nudge();
    h.delays.length = 0;
    h.advance(ALERT_MS - 1);
    expect(h.delays.every((d) => d === FAST_MS)).toBe(true);
    expect(h.delays.length).toBeGreaterThan(8);
    h.delays.length = 0;
    h.advance(3000);
    expect(h.delays.filter((d) => d === STILL_MS).length).toBeGreaterThan(3);
    // with the light out the loop rests: a key does not start it
    a.setLight(0);
    h.advance(8000);
    expect(h.pending()).toBe(0);
    a.nudge();
    expect(h.pending()).toBe(0);
    a.stop();
  });

  it("reads nothing while the machine is paused: the light goes on to where it was going, then the loop rests", () => {
    let frame = white;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    // paused on the light's way up: no more reads, the light still gets there, then no timer
    h.advance(FAST_MS * 3);
    expect(a.light.level).toBeLessThan(1);
    a.setPaused(true);
    const reads = h.reads;
    h.advance(6000);
    expect(h.reads).toBe(reads);
    expect(a.light.level).toBe(1);
    expect(h.pending()).toBe(0);
    // a key while paused starts nothing; nor does the picture (it cannot change: the machine does not run)
    a.nudge();
    frame = black;
    h.advance(5000);
    expect(h.reads).toBe(reads);
    expect(a.light.level).toBe(1);
    // running again: read a quarter of a second on, and the light follows the picture
    a.setPaused(false);
    h.advance(RESUME_MS - 1);
    expect(h.reads).toBe(reads);
    h.advance(1);
    expect(h.reads).toBe(reads + 1);
    h.advance(6000);
    expect(lit(a.light)).toBe(false);
    a.stop();
  });

  it("reads nothing of a machine run in slices (a test's driver typing a letter), however late the page hears of each pause", () => {
    const h = fakeHost(() => white);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(6000);
    a.setPaused(true);
    h.advance(1000);
    const reads = h.reads;
    // 60 ms slices, the pause heard of at once
    for (let i = 0; i < 100; i++) {
      a.setPaused(false);
      h.advance(60);
      a.setPaused(true);
      h.advance(40);
    }
    expect(h.reads).toBe(reads);
    // the same with each pause heard of 150 ms late (a status behind a loaded page), and no gap between the slices
    for (let i = 0; i < 100; i++) {
      a.setPaused(false);
      h.advance(60 + 150);
      a.setPaused(true);
    }
    expect(h.reads).toBe(reads);
    // and with the light still on its way when the slices begin (a turn already waiting)
    a.setPaused(false);
    h.advance(1000);
    a.setLight(0.5);
    for (let i = 0; i < 30; i++) {
      a.setPaused(true);
      h.advance(40);
      const before = h.reads;
      a.setPaused(false);
      h.advance(200);
      expect(h.reads).toBe(before);
    }
    a.stop();
  });

  it("holds back while the samples keep coming dear — a quarter of the page's time at most — and not for one slow one", () => {
    let frame = white;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    // the first read is slow (it sets the sample's canvas up): the light comes up as promptly all the same
    h.cost = 400;
    a.start();
    h.advance(1);
    h.cost = 0;
    h.advance(1500);
    expect(a.light.level).toBeGreaterThan(0.8);
    h.advance(6000);
    // the read-back stalls 100 ms a time (starved graphics) while the picture keeps changing: 400 ms between reads
    h.cost = 100;
    let reads = h.reads;
    for (let i = 0; i < 40; i++) {
      frame = i % 2 === 0 ? black : white;
      h.advance(250);
    }
    expect(h.reads - reads).toBeLessThanOrEqual(Math.ceil(10000 / (100 / SHARE + 100)) + 2);
    expect(h.reads - reads).toBeGreaterThan(10);
    // a read that hangs for seconds: BACK_OFF_MS between them at most
    h.cost = 5000;
    reads = h.reads;
    h.advance(60000);
    expect(h.reads - reads).toBeGreaterThanOrEqual(Math.floor(60000 / (5000 + BACK_OFF_MS)) - 1);
    expect(h.reads - reads).toBeLessThanOrEqual(Math.ceil(60000 / (5000 + BACK_OFF_MS)) + 1);
    // a few milliseconds a read (software graphics): the usual rates, no wait
    h.cost = 8;
    frame = white;
    h.advance(8000);
    reads = h.reads;
    for (let i = 0; i < 20; i++) {
      frame = i % 2 === 0 ? black : white;
      h.advance(500);
    }
    expect(h.reads - reads).toBeGreaterThan(10000 / (FAST_MS + 8) - 15);
    // cheap again, and still: two a second
    h.cost = 0;
    frame = white;
    h.advance(8000);
    reads = h.reads;
    h.advance(10000);
    expect(h.reads - reads).toBe(10000 / STILL_MS);
    a.stop();
  });

  it("fades to nothing when the screen goes black", () => {
    let frame = white;
    const h = fakeHost(() => frame);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(4000);
    expect(lit(a.light)).toBe(true);
    frame = black;
    h.advance(STILL_MS + FAST_MS * 2);
    // fading, not cut
    expect(a.light.level).toBeGreaterThan(0);
    expect(a.light.level).toBeLessThan(1);
    h.advance(6000);
    expect(lit(a.light)).toBe(false);
    a.stop();
  });

  it("fades out with the screen's light, then rests until the light comes back", () => {
    const h = fakeHost(() => white);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(4000);
    expect(a.light.level).toBe(1);
    a.setLight(0);
    h.advance(FAST_MS * 2);
    expect(a.light.level).toBeGreaterThan(0);
    h.advance(6000);
    expect(lit(a.light)).toBe(false);
    // resting: no timer, no sample
    expect(h.pending()).toBe(0);
    const reads = h.reads;
    h.advance(5000);
    expect(h.reads).toBe(reads);
    // the light back: it samples again and lights
    a.setLight(1);
    h.advance(4000);
    expect(h.reads).toBeGreaterThan(reads);
    expect(a.light.level).toBe(1);
    a.stop();
  });

  it("samples nothing while the page is hidden, and starts again when it shows", () => {
    const h = fakeHost(() => white);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(1000);
    h.hidden = true;
    h.advance(FAST_MS * 2);
    const reads = h.reads;
    h.advance(5000);
    expect(h.reads).toBe(reads);
    expect(h.pending()).toBe(0);
    h.hidden = false;
    a.wake();
    h.advance(1000);
    expect(h.reads).toBeGreaterThan(reads);
    a.stop();
  });

  it("follows slowly under prefers-reduced-motion, sampled at the slow rate", () => {
    const fast = fakeHost(() => white);
    const slow = fakeHost(() => white);
    const a = new AmbientLight(fast.host);
    const b = new AmbientLight(slow.host, true);
    for (const [l, h] of [
      [a, fast],
      [b, slow],
    ] as const) {
      l.setLight(1);
      l.start();
      h.advance(TAU_MS * 2);
    }
    expect(b.light.level).toBeGreaterThan(0);
    expect(b.light.level).toBeLessThan(a.light.level);
    expect(slow.delays.filter((d) => d > 0).every((d) => d === STILL_MS)).toBe(true);
    // and still gets there
    slow.advance(REDUCED_TAU_MS * 8);
    expect(b.light.level).toBe(1);
    // the person's setting changed: the usual rates again (the screen's light far from where it was: the quick one)
    b.setReduced(false);
    b.setLight(0.2);
    slow.delays.length = 0;
    slow.advance(STILL_MS + FAST_MS * 3);
    expect(slow.delays).toContain(QUICK_MS);
    a.stop();
    b.stop();
  });

  it("lights nothing from a picture it cannot read", () => {
    const h = fakeHost(() => null);
    const a = new AmbientLight(h.host);
    a.setLight(1);
    a.start();
    h.advance(3000);
    expect(lit(a.light)).toBe(false);
    expect(h.shown).toEqual([]);
    a.stop();
  });
});

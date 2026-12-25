// SPDX-License-Identifier: MPL-2.0
// The drawn phone's geometry (`./drawn.ts`): its proportions round its display at any scale, its parts in order down
// the body, each placed key once in its own shape, no two overlapping, all on the phone; a closed fold shorter, no
// narrower. And every phone's keys (`@ngfxe/core/key-faces`) so: a phone whose key is drawn nowhere fails here.

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import type { Face } from "../../core/types";
import {
  boundsOf,
  CORNER,
  drawnLayout,
  filleted,
  MIN_WIDTH,
  SHARE,
  shapePath,
  type DrawnLayout,
  type PlacedKey,
} from "./drawn";
import { keyPlaces, placeOrder, type PlacedFace } from "./keys";
import { contains, type Box } from "./scene";

const BAR = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end volup voldown power".split(" ");
const kinds = (names: string[]) => names.map(() => "press") as Face["kinds"];
/** The keys of a face that are on the phone, as the Generic presenter hands them on: of a pose, those it reaches. */
const placed = (face: PlacedFace, reached: ReadonlySet<number> | null = null): PlacedKey[] =>
  keyPlaces(face)
    .flatMap((place, key) => (place !== null && (reached?.has(key) ?? true) ? [{ key, place }] : []))
    .sort((a, b) => placeOrder(a.place) - placeOrder(b.place));
const keysOf = (names: string[], reached: ReadonlySet<number> | null = null) =>
  placed({ names, kinds: kinds(names) }, reached);
const lay = (names: string[], w: number, h = w) => drawnLayout(keysOf(names), w, { w, h });

const inside = (outer: Box, inner: Box, e = 1e-6) =>
  inner.x >= outer.x - e &&
  inner.y >= outer.y - e &&
  inner.x + inner.w <= outer.x + outer.w + e &&
  inner.y + inner.h <= outer.y + outer.h + e;

/** Whether two keys' shapes overlap: a grid over the overlap of their boxes has a point well inside both (keys that
 *  only touch, as a rocker's halves do, share an edge). */
function overlap(a: DrawnLayout["keys"][number], b: DrawnLayout["keys"][number]): boolean {
  const p = boundsOf(a.shape);
  const q = boundsOf(b.shape);
  const x0 = Math.max(p.x, q.x);
  const y0 = Math.max(p.y, q.y);
  const x1 = Math.min(p.x + p.w, q.x + q.w);
  const y1 = Math.min(p.y + p.h, q.y + q.h);
  if (x1 - x0 < 0.01 || y1 - y0 < 0.01) return false;
  for (let i = 0; i <= 12; i++) {
    for (let j = 0; j <= 12; j++) {
      const x = x0 + ((x1 - x0) * i) / 12;
      const y = y0 + ((y1 - y0) * j) / 12;
      if (contains(a.shape, x, y) && contains(b.shape, x, y)) return true;
    }
  }
  return false;
}

/** The keys of `keys` that lie over another. */
const overlaps = (keys: DrawnLayout["keys"]) =>
  keys.flatMap((a, i) => keys.slice(i + 1).flatMap((b) => (overlap(a, b) ? [[a.key, b.key]] : [])));

describe("a monochrome display on the drawn phone", () => {
  // 84 × 48 cells of 4 × 5.25 pixels, its glass 13, 24, 13 and 6 pixels past them
  const [w, h] = [336, 252];
  const round = [13, 24, 13, 6] as const;

  it("stands in a frame as wide as a colour one's, its glass to an even edge inside it", () => {
    const colour = drawnLayout(keysOf(BAR), w, { w, h });
    const d = drawnLayout(keysOf(BAR), w, { w, h, round });
    expect(colour.pane).toBeNull();
    expect(d.pane).not.toBeNull();
    if (d.pane === null) return;
    expect(d.glass.w).toBeCloseTo(colour.glass.w, 9);
    expect(d.body).toEqual({ ...colour.body, h: d.body.h });
    // the glass: past the cells by its own lengths, as far from the frame on every side, its corners within the frame's
    expect(d.screen.x - d.pane.x).toBeCloseTo(13, 9);
    expect(d.screen.y - d.pane.y).toBeCloseTo(24, 9);
    expect(d.pane.x + d.pane.w - d.screen.x - w).toBeCloseTo(13, 9);
    expect(d.pane.y + d.pane.h - d.screen.y - h).toBeCloseTo(6, 9);
    const edge = d.pane.x - d.glass.x;
    expect(edge).toBeGreaterThan(2);
    expect(d.pane.y - d.glass.y).toBeCloseTo(edge, 9);
    expect(d.glass.x + d.glass.w - d.pane.x - d.pane.w).toBeCloseTo(edge, 9);
    expect(d.glass.y + d.glass.h - d.pane.y - d.pane.h).toBeCloseTo(edge, 9);
    expect(d.pane.r).toBeCloseTo(Math.max(0, d.glass.r - edge), 9);
    // the cells in the body's middle
    expect(d.screen.x + w / 2).toBeCloseTo(d.body.x + d.body.w / 2, 9);
  });

  it("widens its frame for a glass that goes on further, never to its line", () => {
    const d = drawnLayout(keysOf(BAR), w, { w, h, round: [30, 24, 30, 6] });
    if (d.pane === null) throw new Error("no glass");
    expect(d.pane.x - d.glass.x).toBeGreaterThan(2);
    expect(inside(d.body, d.glass)).toBe(true);
    expect(inside(d.glass, d.pane)).toBe(true);
  });
});

describe("the drawn phone's proportions", () => {
  it("are built round the display: the body its share wider, a phone's shape at every scale", () => {
    const aspects: number[] = [];
    for (const w of [128, 192, 256, 341.33, 384, 512, 768, 1024]) {
      const d = lay(BAR, w);
      expect(d.body.w).toBeCloseTo(Math.max(MIN_WIDTH, w / SHARE), 9);
      expect(d.screen.w).toBe(w);
      // the screen centred across the body, behind its glass, in the body's top half
      expect(d.screen.x + d.screen.w / 2).toBeCloseTo(d.body.x + d.body.w / 2, 9);
      expect(inside(d.glass, d.screen)).toBe(true);
      expect(inside(d.body, d.glass)).toBe(true);
      expect(d.screen.y + d.screen.h).toBeLessThan(d.body.y + d.body.h / 2);
      // the box: the body and its bumps, the body centred in it
      expect(d.box.w).toBeCloseTo(d.body.w + 2 * d.bump, 9);
      expect(d.box.h).toBeCloseTo(d.body.h + d.bump, 9);
      if (w / SHARE >= MIN_WIDTH) aspects.push(d.body.h / d.body.w);
    }
    // never a slab: the same shape at every scale, about twice as tall as wide
    for (const a of aspects) expect(a).toBeCloseTo(aspects[0] ?? 0, 9);
    expect(aspects[0]).toBeGreaterThan(1.85);
    expect(aspects[0]).toBeLessThan(2.05);
  });

  it("keeps a least width: a small scale still a phone a finger can press", () => {
    const d = lay(BAR, 64);
    expect(d.body.w).toBe(MIN_WIDTH);
    const five = d.keys.find((k) => k.key === BAR.indexOf("5"));
    expect(boundsOf(five?.shape ?? { rect: { x: 0, y: 0, w: 0, h: 0 } }).h).toBeGreaterThanOrEqual(20);
  });

  it("stacks its parts in their order down the body: the earpiece, the glass, the cluster, the keypad, the microphone", () => {
    const d = lay(BAR, 256);
    const nav = d.nav;
    if (!nav || !d.keypad) throw new Error("no cluster or keypad");
    expect(d.earpiece.cy).toBeLessThan(d.glass.y);
    expect(d.glass.y + d.glass.h).toBeLessThan(nav.cy - nav.r);
    expect(nav.cy + nav.r).toBeLessThan(d.keypad.y);
    expect(d.keypad.y + d.keypad.h).toBeLessThan(d.mic.cy);
    expect(d.mic.cy).toBeLessThan(d.body.y + d.body.h);
  });
});

describe("the drawn phone's keys", () => {
  it("place each key of a four-way bar once, in its shape, on the phone, none over another", () => {
    const d = lay(BAR, 256);
    expect(d.keys.map((k) => BAR[k.key]).sort()).toEqual([...BAR].sort());
    const at = (name: string) => d.keys.find((k) => BAR[k.key] === name);
    expect("rect" in (at("5")?.shape ?? {})).toBe(true);
    for (const n of ["lsk", "rsk", "send", "end", "up", "down", "left", "right"])
      expect("polygon" in (at(n)?.shape ?? {}), n).toBe(true);
    expect(d.nav?.select).toBe(false);
    for (const k of d.keys) expect(inside(d.box, boundsOf(k.shape))).toBe(true);
    expect(overlaps(d.keys)).toEqual([]);
  });

  it("put the side keys on the body's edges: the volume keys at its left, the power key on its top", () => {
    const d = lay(BAR, 256);
    const at = (name: string) => boundsOf(d.keys.find((k) => BAR[k.key] === name)?.shape ?? { ellipse: d.box });
    expect(at("volup").x + at("volup").w).toBeCloseTo(d.body.x, 9);
    expect(at("volup").y + at("volup").h).toBeCloseTo(at("voldown").y, 9);
    expect(at("power").y + at("power").h).toBeCloseTo(d.body.y, 9);
    expect(at("power").x + at("power").w / 2).toBeCloseTo(d.body.x + d.body.w / 2, 9);
    expect(d.keys.flatMap(({ place: p }) => (p.on === "edge" ? [p.side] : []))).toEqual(["left", "left", "top"]);
  });

  it("draw a five-way key's centre in the ring, and a push-to-talk key on the right edge", () => {
    const names = [...BAR, "select", "ptt"];
    const d = lay(names, 256);
    const select = d.keys.find((k) => names[k.key] === "select");
    const ptt = d.keys.find((k) => names[k.key] === "ptt");
    const nav = d.nav;
    if (!select || !ptt || !nav) throw new Error("not placed");
    expect(nav.select).toBe(true);
    expect(contains(select.shape, nav.cx, nav.cy)).toBe(true);
    // the arms round it, not over it
    expect(d.keys.filter((k) => contains(k.shape, nav.cx, nav.cy))).toEqual([select]);
    expect(boundsOf(ptt.shape).x).toBeCloseTo(d.body.x + d.body.w, 9);
    expect(overlaps(d.keys)).toEqual([]);
  });

  it("have a row over the digits for the keys that are there, the body longer by it and nothing else moved", () => {
    const d = lay(BAR, 256);
    const names = [...BAR, "edit", "menu", "clear"];
    const more = lay(names, 256);
    const at = (name: string) => boundsOf(more.keys.find((k) => names[k.key] === name)?.shape ?? { ellipse: d.box });
    const row = ["edit", "menu", "clear"].map(at);
    // over 1, 2 and 3, each as large as theirs, a row's step above them
    ["1", "2", "3"].forEach((n, i) => {
      expect(row[i]?.x).toBeCloseTo(at(n).x, 9);
      expect([row[i]?.w, row[i]?.h]).toEqual([at(n).w, at(n).h]);
      expect(at(n).y - (row[i]?.y ?? 0)).toBeCloseTo(at("4").y - at("1").y, 9);
    });
    expect(more.body.h - d.body.h).toBeCloseTo(at("4").y - at("1").y, 9);
    expect([more.body.w, more.glass, more.nav]).toEqual([d.body.w, d.glass, d.nav]);
    expect(overlaps(more.keys)).toEqual([]);
    // of one key there, its own place, the two beside it empty
    const one = lay([...BAR, "clear"], 256);
    expect(boundsOf(one.keys.find((k) => k.key === BAR.length)?.shape ?? { ellipse: d.box })).toEqual(at("clear"));
  });

  it("have further rows under the digits for keys of no known place", () => {
    const names = [...BAR, "camera", "music", "radio", "zoom"];
    const d = lay(names, 256);
    const y = (name: string) => boundsOf(d.keys.find((k) => names[k.key] === name)?.shape ?? { ellipse: d.box }).y;
    expect(y("camera")).toBeGreaterThan(y("0"));
    expect(y("zoom")).toBeGreaterThan(y("camera"));
    expect(overlaps(d.keys)).toEqual([]);
    for (const k of d.keys) expect(inside(d.box, boundsOf(k.shape))).toBe(true);
  });

  it("leave a key the board lacks out, and of a closed fold draw its cover display alone on a shorter phone", () => {
    const d = lay(["1", "2", "lsk", "up"], 256);
    expect(d.keys.length).toBe(4);
    // the fold closed: its side keys reached, its cover display shown
    const fold = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end volup voldown power".split(" ");
    const reached = new Set(["volup", "voldown", "power"].map((n) => fold.indexOf(n)));
    const closed = drawnLayout(keysOf(fold, reached), 256, { w: 192, h: 130 });
    const open = drawnLayout(keysOf(fold), 256, { w: 256, h: 320 });
    expect(closed.body.w).toBe(open.body.w);
    expect(closed.body.h).toBeLessThan(open.body.h / 2);
    expect(closed.nav).toBeNull();
    expect(closed.keypad).toBeNull();
    expect(closed.keys.map((k) => fold[k.key])).toEqual(["volup", "voldown", "power"]);
    expect(closed.screen.w).toBe(192);
  });
});

describe.each(KEY_FACES)("the keys of the $title", (face) => {
  // the display's width in CSS pixels: the least a stage gives a phone, and up to the largest scale on a screen of two
  // device pixels a CSS pixel; the corners of a square theme, the default theme and a round one
  const cases = [0.5, 1, 1.5, 2, 3, 4].flatMap((s) => [0, 0.75, 1, 3].map((corner) => ({ s, corner })));

  it("are each on the drawn phone once, clear of the others and the display, and pressed where they are drawn", () => {
    const pressed = face.names.filter((name, k) => face.kinds[k] === "press" && name !== "hook");
    expect(pressed.length).toBeGreaterThan(15);
    for (const { s, corner } of cases) {
      const [w, h] = [face.lcd_w * s, face.lcd_h * s];
      const d = drawnLayout(placed(face), w, { w, h }, corner);
      const why = `${s} ${corner}`;
      expect(d.keys.map((k) => face.names[k.key]).sort(), why).toEqual([...pressed].sort());
      expect(overlaps(d.keys), why).toEqual([]);
      for (const k of d.keys) {
        const b = boundsOf(k.shape);
        const name = `${face.names[k.key] ?? ""} ${why}`;
        // on the body, or on its edge: a bump that stands on it
        if (k.place.on === "edge") {
          expect(inside(d.box, b), name).toBe(true);
          expect(
            b.x + b.w <= d.body.x + 1e-6 || b.x >= d.body.x + d.body.w - 1e-6 || b.y + b.h <= d.body.y + 1e-6,
          ).toBe(true);
        } else {
          expect(inside(d.body, b), name).toBe(true);
          expect(b.y, name).toBeGreaterThan(d.glass.y + d.glass.h);
          expect(b.y + b.h, name).toBeLessThan(d.mic.cy);
        }
        // a point in the middle of a cap, a wing, a bump or the centre key, and of an arm's chevron, presses it alone
        const [x, y] =
          k.place.on === "nav" && k.place.at !== "centre" && d.nav
            ? [
                d.nav.cx + { up: 0, right: 0.66, down: 0, left: -0.66 }[k.place.at] * d.nav.r,
                d.nav.cy + { up: -0.66, right: 0, down: 0.66, left: 0 }[k.place.at] * d.nav.r,
              ]
            : [b.x + b.w / 2, b.y + b.h / 2];
        expect(
          d.keys.filter((o) => contains(o.shape, x, y)).map((o) => o.key),
          name,
        ).toEqual([k.key]);
        // room for a finger: no key of the front smaller than the digits are, but the parts of a navigation key's disc
        if (k.place.on !== "edge" && (k.place.on !== "nav" || d.nav === null))
          expect(b.h, name).toBeGreaterThanOrEqual(10.6 * d.u - 1e-6);
      }
    }
  });
});

describe("a navigation key without arrows", () => {
  // the Nokia 1100's: the power key over C left of its Menu key, the up key over the down key right of it
  const face = KEY_FACES.find((f) => f.title === "Nokia 1100");
  if (!face) throw new Error("no Nokia 1100");
  const [w, h] = [3 * face.lcd_w, 3 * face.lcd_h];
  const d = drawnLayout(placed(face), w, { w, h });
  const at = (name: string) => boundsOf(d.keys.find((k) => face.names[k.key] === name)?.shape ?? { ellipse: d.box });

  it("has no disc: the keys beside it stand over the digits' columns, as large and as far apart as they are", () => {
    expect(d.nav).toBeNull();
    const step = at("4").y - at("1").y;
    for (const [name, digit, rows] of [
      ["power", "1", 2],
      ["clear", "1", 1],
      ["up", "3", 2],
      ["down", "3", 1],
    ] as const) {
      const [k, of] = [at(name), at(digit)];
      expect([k.x, k.w, k.h], name).toEqual([of.x, of.w, of.h]);
      expect(of.y - k.y, name).toBeCloseTo(rows * step, 9);
    }
  });

  it("is a key of both rows between them, in the middle column", () => {
    const [middle, two, up, down] = [at("select"), at("2"), at("up"), at("down")];
    expect([middle.x, middle.w]).toEqual([two.x, two.w]);
    expect(middle.y).toBeCloseTo(up.y, 9);
    expect(middle.y + middle.h).toBeCloseTo(down.y + down.h, 9);
  });

  it("gets its disc with its first arrow", () => {
    const names = ["1", "2", "3", "select", "up"];
    expect(lay(names, 256).nav).not.toBeNull();
    expect(lay(names.slice(0, 4), 256).nav).toBeNull();
  });
});

describe("the shapes as drawn", () => {
  it("are written as the outline the pointer takes", () => {
    expect(shapePath({ rect: { x: 0, y: 0, w: 10, h: 4 }, r: [2, 2, 2, 2] })).toBe(
      "M2 0H8A2 2 0 0 1 10 2V2A2 2 0 0 1 8 4H2A2 2 0 0 1 0 2V2A2 2 0 0 1 2 0Z",
    );
    expect(
      shapePath({
        polygon: [
          [0, 0],
          [1.234, 0],
          [1, 1],
        ],
      }),
    ).toBe("M0 0L1.23 0L1 1Z");
    expect(shapePath({ ellipse: { x: 0, y: 0, w: 4, h: 2 } })).toBe("M0 1A2 1 0 1 0 4 1A2 1 0 1 0 0 1Z");
  });

  it("round a polygon's corners without moving its sides", () => {
    const square: [number, number][] = [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ];
    const r = filleted(square, [0, 1, 2, 3], [2, 2, 2, 2]);
    const shape = { polygon: r };
    // the middle of each side is still the side's, the corner itself is cut
    expect(contains(shape, 5, 0.01)).toBe(true);
    expect(contains(shape, 9.99, 5)).toBe(true);
    expect(contains(shape, 0.2, 0.2)).toBe(false);
    expect(contains(shape, 5, 5)).toBe(true);
    expect(boundsOf(shape)).toEqual({ x: 0, y: 0, w: 10, h: 10 });
  });
});

describe("the corners", () => {
  it("are the theme's: its scale on every corner, each key's place and size the same whatever its corners", () => {
    const plain = drawnLayout(keysOf(BAR), 256, { w: 256, h: 256 });
    const round = drawnLayout(keysOf(BAR), 256, { w: 256, h: 256 }, 3);
    const square = drawnLayout(keysOf(BAR), 256, { w: 256, h: 256 }, 0);
    // the default's corners: `CORNER` times the unit
    expect(plain.radius.top).toBeCloseTo(CORNER.body * plain.u, 9);
    expect(round.radius.top).toBeCloseTo(3 * plain.radius.top, 9);
    expect(square.radius).toEqual({ top: 0, bottom: 0 });
    expect(square.glass.r).toBe(0);
    // the same body, the same keys in the same boxes — a cap's and a bump's box exactly; a wing's corners rounded
    // inside its square outline — only their corners differ
    expect(round.body).toEqual(plain.body);
    expect(round.box).toEqual(plain.box);
    for (const [i, s] of square.keys.entries()) {
      const box = boundsOf(s.shape);
      for (const l of [plain, round]) {
        const k = l.keys[i];
        expect(k?.key).toBe(s.key);
        const o = boundsOf(k?.shape ?? s.shape);
        if ("polygon" in s.shape) expect(inside(box, o)).toBe(true);
        else {
          expect(o.x).toBeCloseTo(box.x, 9);
          expect(o.y).toBeCloseTo(box.y, 9);
          expect(o.w).toBeCloseTo(box.w, 9);
          expect(o.h).toBeCloseTo(box.h, 9);
        }
      }
    }
    // a cap's corners within its box: never more than half its height, however round the theme
    const five = (l: DrawnLayout) => l.keys.find((k) => BAR[k.key] === "5")?.shape;
    const r5 = five(drawnLayout(keysOf(BAR), 256, { w: 256, h: 256 }, 100));
    if (!r5 || !("rect" in r5)) throw new Error("no cap");
    for (const r of r5.r ?? []) expect(r).toBeLessThanOrEqual(r5.rect.h / 2 + 1e-9);
    const s5 = five(square);
    expect(s5 && "rect" in s5 ? s5.r : null).toEqual([0, 0, 0, 0]);
    // and no two keys over each other at any of them
    for (const l of [round, square]) expect(overlaps(l.keys)).toEqual([]);
  });
});

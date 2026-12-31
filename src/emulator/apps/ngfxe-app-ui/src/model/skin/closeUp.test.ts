// SPDX-License-Identifier: MPL-2.0
// The close up of a phone held sideways (`./closeUp.ts`): what is read of a face, and that on every stage each key lies
// in it, clear of the others, of the display and of the page's own controls, at a size its pointer finds; with the demo
// communicator and the demo phone of one wide display (`../../core/mockDemos.ts`), and every phone of the kind there is
// (`@ngfxe/core/key-faces`).

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { communicatorOf, wideOf } from "../../core/mockDemos";
import type { Face } from "../../core/types";
import { inside } from "../../test/shapes";
import { barFace } from "../../test/skins";
import {
  arrangementOn,
  closeUpFacts,
  closeUpLayout,
  closeUpScene,
  opensWide,
  wordKeys,
  type CloseUpAsk,
  type CloseUpFacts,
  type CloseUpLayout,
} from "./closeUp";
import { contains, shapeBox, type Box } from "./scene";
import { reachOf, touchHit } from "./touch";

const COVER =
  "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right select send end power hook charger headset simout".split(" ");
const lidded = communicatorOf(barFace(128, 128, [], COVER));
const wide = wideOf(barFace(128, 128, [], COVER));

/** What a close up of `face` is laid out from, in its position held sideways. */
const factsOf = (
  face: Face,
  pose = Math.max(
    0,
    face.poses.findIndex((p) => p.hold === "right"),
  ),
): CloseUpFacts => {
  const facts = closeUpFacts(face, pose);
  if (facts === null) throw new Error(`no close up of ${face.title}`);
  return facts;
};
const names = (face: Face, keys: readonly number[]) => keys.map((k) => face.names[k]);

/** Every phone there is that a close up is for, and the two demo ones. */
const PHONES: readonly (readonly [string, Face])[] = [
  ["the demo communicator", lidded],
  ["the demo phone of one wide display", wide],
  ...KEY_FACES.map((f): Face => ({ ...barFace(f.lcd_w, f.lcd_h), ...f }))
    .filter(opensWide)
    .map((f) => [f.title, f] as const),
];

/** The stage of a phone's window held sideways: the window less what a browser keeps of it and less the bar at its
 *  side, the first three turned by the page itself; of one that stands; a tablet's and a computer's. */
const SIDEWAYS = [
  [505, 375],
  [611, 393],
  [697, 393],
  [520, 320],
  [619, 331],
  [686, 343],
  [692, 360],
  [734, 343],
  [747, 369],
  [764, 332],
  [806, 369],
  [814, 366],
  [861, 366],
  [796, 390],
  [884, 430],
] as const;
/** What a stage `w` wide gives with the bar hidden: its tab at the upper right or the lower left, as high as a finger has
 *  it (`tabReach`), and the room a glass keeps for itself at its foot. */
const tabs = (w: number, h: number): Partial<CloseUpAsk>[] => [
  { ends: [2, 24], corner: { x: w - 24, y: 0, w: 24, h: 51 }, foot: 21, bar: 44 },
  { ends: [24, 2], corner: { x: 0, y: h - 51, w: 24, h: 51 }, foot: 21, bar: 44 },
];

/** The stage of phones' windows from 375 by 553 to 932 by 430, those that stand turned by the page: with the bar and
 *  without, a glass with a notch keeping its room at one side and at its foot. */
const LYING: readonly (readonly [number, number, Partial<CloseUpAsk>])[] = [
  ...(
    [
      [375, 553],
      [390, 664],
      [393, 700],
      [412, 760],
      [430, 739],
    ] as const
  ).flatMap(([w, h]) => [[h - 44, w, {}] as const, [h, w, { corner: { x: h - 44, y: 0, w: 44, h: 24 } }] as const]),
  ...(
    [
      [667, 331, 0],
      [667, 375, 0],
      [740, 360, 0],
      [806, 369, 59],
      [852, 329, 59],
      [852, 393, 59],
      [863, 360, 0],
      [932, 366, 59],
      [932, 430, 59],
    ] as const
  ).flatMap(([w, h, notch]) => {
    const foot = notch > 0 ? 21 : 0;
    return [
      [w - notch - 44, h, { foot }] as const,
      ...tabs(w - notch, h).map((more) => [w - notch, h, { ...more, foot }] as const),
    ];
  }),
];
const STANDING = [
  [320, 480],
  [360, 560],
  [375, 553],
  [390, 664],
  [393, 659],
  [412, 760],
  [430, 850],
] as const;
const LARGE = [
  [700, 420],
  [900, 560],
  [1024, 700],
  [1180, 700],
  [1366, 640],
  [1440, 790],
  [1920, 970],
  [2560, 1300],
] as const;

const ask = (w: number, h: number, more: Partial<CloseUpAsk> = {}): CloseUpAsk => ({
  w,
  h,
  dpr: 1,
  arrangement: "drawn",
  keysAt: null,
  bar: 0,
  letters: false,
  programs: false,
  copied: false,
  ends: [0, 0],
  corner: null,
  open: null,
  foot: 0,
  away: 0,
  mouse: false,
  bare: false,
  ...more,
});

/** The same stage with the page's bar beside it, `bar` wide: what a page asks for as the bar comes. */
const barred = (a: CloseUpAsk, bar = 44): CloseUpAsk => ({
  ...a,
  w: a.w - bar,
  ends: [2, 2],
  corner: null,
  open: { w: a.w, ends: a.ends, corner: a.corner },
  bar,
});

/** Where a phone without a keyboard may have its keys, and as the page chooses. */
const PLACES = [{}, { keysAt: "beside" }, { keysAt: "below" }] as const;

/** Every stage, arrangement and set of keys a page may ask for. */
function asksOf(facts: CloseUpFacts): CloseUpAsk[] {
  const board = facts.cells.length > 0;
  const sets = board ? [{}, { letters: true }, { letters: true, programs: true }] : PLACES;
  return sets.flatMap((l) => [
    ...SIDEWAYS.flatMap(([w, h]) =>
      ([1, 2, 3] as const).flatMap((dpr) => [
        ask(w, h, { dpr, ...l }),
        // a glass with round corners, or a notch at one end
        ask(w, h, { dpr, ...l, ends: [44, 6] }),
        ...tabs(w, h).map((more) => ask(w, h, { dpr, ...l, ...more })),
        // the bar beside it, on the glass that much wider
        ...tabs(w + 44, h).map((more) => barred(ask(w + 44, h, { dpr, ...l, ...more }))),
      ]),
    ),
    ...STANDING.map(([w, h]) => ask(w, h, { dpr: 3, arrangement: "upright", ...l })),
    // a tablet, a computer, and its full screen
    ...LARGE.flatMap(([w, h]) => [
      ask(w, h, { dpr: 2, ...l }),
      ask(w, h, { mouse: true }),
      ask(w, h, { mouse: true, dpr: 1.5 }),
      ask(w, h, { mouse: true, bare: true }),
    ]),
  ]);
}

const why = (a: CloseUpAsk) =>
  `${String(a.w)}x${String(a.h)}@${String(a.dpr)} ${a.arrangement}${a.letters ? " letters" : ""}${a.programs ? " programs" : ""}${a.ends[0] > 0 ? " ends" : ""}${a.corner === null ? "" : ` tab at ${String(a.corner.x)}`}${a.open === null ? "" : ` barred on ${String(a.open.w)}`}${a.mouse ? " mouse" : ""}${a.bare ? " bare" : ""} ${a.keysAt ?? ""}`;

/** Whether a key is in the column right of a display with keys at both its sides, in a phone's window: drawn 41 points
 *  wide at the least, a finger has 44 there. */
const inRight = (l: CloseUpLayout, a: CloseUpAsk, b: Box) =>
  l.keysAt === "beside" && !a.mouse && b.x >= l.display.x + l.display.w;

/** The part of two boxes they share, wide and high. */
const shared = (a: Box, b: Box): [number, number] => [
  Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x),
  Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y),
];
const over = (a: Box, b: Box) => shared(a, b).every((n) => n > 0.01);

/** A layout's keys that are boxes of their own: not a word's place on the display, nor the five-way key's parts. */
const caps = (l: CloseUpLayout) => l.keys.filter((k) => !["word", "arm", "centre"].includes(k.look));
/** Whether a layout's five-way key has its parts side by side, as in a row under the display. */
const flat = (l: CloseUpLayout) => l.keys.some(({ shape }) => "polygon" in shape && shape.polygon.length === 4);
/** Its parts then, from the left. */
const PARTS = ["left", "up", "centre", "down", "right"] as const;
/** The layout's own two keys, which are not the phone's. */
const turns = (l: CloseUpLayout) =>
  Object.entries({ swap: l.swap, programs: l.programs }).flatMap(([id, box]) =>
    box === null ? [] : [[id, box] as const],
  );

describe("what a face says of a close up", () => {
  it("is of a phone held sideways before a wide display alone", () => {
    expect(closeUpFacts(lidded, 0)).toBeNull();
    expect(closeUpFacts(barFace(128, 128), 0)).toBeNull();
    expect([lidded, wide].map(opensWide)).toEqual([true, true]);
    // no phone of another kind is shown another way than before
    const others = KEY_FACES.map((f): Face => ({ ...barFace(f.lcd_w, f.lcd_h), ...f })).filter((f) => !opensWide(f));
    expect(others.length).toBeGreaterThan(5);
    for (const f of others)
      expect(
        f.poses.some((p) => p.hold === "right"),
        f.title,
      ).toBe(false);
  });

  it("has a keyboard's keys by what they are for", () => {
    const f = factsOf(lidded);
    expect(names(lidded, f.words)).toEqual(["cba1", "cba2", "cba3", "cba4"]);
    expect(f.programs).toHaveLength(8);
    expect(names(lidded, f.leave)).toEqual(["kb-esc", "kb-menu"]);
    expect(names(lidded, f.hold)).toEqual(["kb-func", "kb-lshift"]);
    expect(names(lidded, f.go)).toEqual(["kb-tab", "kb-enter"]);
    expect(names(lidded, f.arrows)).toEqual(["kb-left", "kb-up", "kb-down", "kb-right"]);
    expect(f.nav.map((n) => n.at).sort()).toEqual(["centre", "down", "left", "right", "up"]);
    expect([f.left, f.right, f.edges, f.power]).toEqual([[], [], [], []]);
    expect(f.display).toMatchObject({ index: 0, w: 640, h: 200, touch: false });
  });

  it("has the keys beside a display that takes touch at their sides, and those on the edges", () => {
    const f = factsOf(wide);
    expect(f.words).toEqual([]);
    expect(names(wide, f.left)).toEqual(["menu", "home"]);
    expect(names(wide, f.right)).toEqual(["app1", "app2", "back"]);
    // the edges' by the side they are nearer to, the one that ends the phone's run among them
    expect([f.rim.left, f.rim.right].map((k) => names(wide, k))).toEqual([["send", "end", "voice"], ["power"]]);
    expect(names(wide, f.power)).toEqual(["power"]);
    expect(f.display.touch).toBe(true);
  });
});

describe("the arrangement a stage shows", () => {
  it("is the upright one where a narrow page stands, and never where it lies", () => {
    expect(arrangementOn({ w: 390, h: 664 })).toBe("upright");
    expect(arrangementOn({ w: 844, h: 390 })).toBe("drawn");
    // a tablet that stands has the room of one that lies
    expect(arrangementOn({ w: 820, h: 1100 })).toBe("drawn");
  });
});

describe.each(PHONES)("the close up of %s", (_, face) => {
  const facts = factsOf(face);
  const all = asksOf(facts).map((a) => [why(a), a, closeUpLayout(face, facts, a)] as const);

  /** Where each key lies by the others and the display, whatever its size: at which side of the display, in which row
   *  there, and which one in that row. */
  const places = (l: CloseUpLayout) => {
    const { x, w } = l.display;
    const boxes = [
      ...caps(l).map((k) => [face.names[k.key] ?? "", shapeBox(k.shape)] as const),
      ...l.pads.map((b) => ["pad", b] as const),
      ...turns(l),
    ];
    const beside = boxes.every(([, b]) => b.x + b.w <= x + 0.5 || b.x >= x + w - 0.5);
    const all = boxes.map(([name, b]) => ({ name, b, side: beside ? (b.x < x ? "left" : "right") : "under" }));
    const nth = (of: readonly number[], n: number) => new Set(of.filter((v) => v < n - 0.5).map(Math.round)).size;
    return all
      .map(({ name, b, side }) => {
        const group = all.filter((o) => o.side === side).map((o) => o.b);
        const row = group.filter((o) => Math.abs(o.y - b.y) < 1);
        return `${name} ${side} ${String(
          nth(
            group.map((o) => o.y),
            b.y,
          ),
        )} ${String(
          nth(
            row.map((o) => o.x),
            b.x,
          ),
        )}`;
      })
      .sort();
  };

  it("keeps every key's place as the page's bar comes beside it, and changes its size alone", () => {
    const sets = facts.cells.length > 0 ? [{}, { letters: true }, { letters: true, programs: true }] : PLACES;
    let nearly = 0;
    for (let w = 480; w <= 932; w += 4)
      for (const h of [276, 300, 320, 331, 343, 360, 368, 375, 393, 412, 430])
        for (const more of tabs(w, h))
          for (const foot of [0, 21])
            for (const l of sets) {
              const bare = ask(w, h, { dpr: 3, ...l, ...more, foot });
              const both = [bare, barred(bare)].map((a) => closeUpLayout(face, facts, a));
              const [hidden, shown] = both.map(places);
              const at = `${why(bare)} foot ${String(foot)}`;
              expect(shown, at).toEqual(hidden);
              // beside the display the row the tab had is the key's next to it: a finger at a key's height has that key
              const [was, is] = both.map((l) => new Map(caps(l).map((k) => [k.key, shapeBox(k.shape)])));
              if (hidden?.some((p) => p.includes(" right ")))
                for (const [key, b] of was ?? []) {
                  const { y = 0, h: high = 0 } = is?.get(key) ?? {};
                  const middle = b.y + b.h / 2;
                  expect(middle > y && middle < y + high, `${at} ${String(face.names[key])}`).toBe(true);
                }
              const alone = closeUpLayout(face, facts, { ...barred(bare), open: null });
              if (places(alone).join() !== hidden?.join()) nearly++;
            }
    // the stages on which the bar's room alone would turn the choice
    expect(nearly).toBeGreaterThan(0);
  });

  it("lies in the stage, its display undistorted", () => {
    for (const [at, a, l] of all) {
      const stage = { x: 0, y: 0, w: a.w, h: a.h };
      expect([l.w, l.h], at).toEqual([a.w, a.h]);
      expect(inside(stage, l.display, 0.01), at).toBe(true);
      expect(l.display.w / l.display.h, at).toBeCloseTo(facts.display.w / facts.display.h, 3);
      for (const k of l.keys)
        expect(inside(stage, shapeBox(k.shape), 0.01), `${at} ${String(face.names[k.key])}`).toBe(true);
      for (const [id, box] of turns(l)) expect(inside(stage, box, 0.01), `${at} ${id}`).toBe(true);
    }
  });

  it("has no key over another, or over the display", () => {
    for (const [at, , l] of all) {
      const boxes: (readonly [string, Box])[] = [
        ...caps(l).map((k) => [`${String(face.names[k.key])} ${k.look}`, shapeBox(k.shape)] as const),
        ...l.pads.map((d) => ["pad", d] as const),
        ...turns(l),
        ["display", l.display],
      ];
      const met = boxes.flatMap(([a, p], i) =>
        boxes.slice(i + 1).flatMap(([b, q]) => (over(p, q) ? [`${a} on ${b}`] : [])),
      );
      expect(met, at).toEqual([]);
    }
  });

  it("has every key once, a word's place on the display beside its key", () => {
    for (const [at, , l] of all) {
      const counted = l.keys.filter((k) => k.look !== "word").map((k) => k.key);
      expect(new Set(counted).size, at).toBe(counted.length);
    }
  });

  it("has every key of the phone's among the letters and the others", () => {
    const wanted = new Set([
      ...facts.words,
      ...facts.programs,
      ...facts.cells.map((c) => c.key),
      ...facts.nav.map((n) => n.key),
      ...facts.left,
      ...facts.right,
      ...facts.edges,
    ]);
    for (const [w, h] of SIDEWAYS) {
      const keys = [{}, { letters: true }, { letters: true, programs: true }].flatMap((l) =>
        closeUpLayout(face, facts, ask(w, h, l)).keys.map((k) => k.key),
      );
      expect(
        [...wanted].filter((k) => !keys.includes(k)).map((k) => face.names[k]),
        `${String(w)}x${String(h)}`,
      ).toEqual([]);
    }
  });

  it("presses the key that is drawn where a finger comes down", () => {
    for (const [at, a, l] of all) {
      const scene = closeUpScene(facts, l, 1, a.dpr);
      const places = scene.items[0]?.places ?? [];
      for (const k of l.keys) {
        if (k.look === "arm") continue;
        const b = shapeBox(k.shape);
        const [x, y] = [b.x + b.w / 2, b.y + b.h / 2];
        const hit = places.find((p) => contains(p.shape, x, y));
        expect(hit !== undefined && "key" in hit ? hit.key : null, `${at} ${String(face.names[k.key])}`).toBe(k.key);
      }
    }
  });

  it("has a five-way key without a dead spot, its arms parted on its diagonals round the middle", () => {
    const at = new Map(facts.nav.map((n) => [n.key, n.at]));
    for (const [where, a, l] of all) {
      const places = closeUpScene(facts, l, 1, a.dpr).items[0]?.places ?? [];
      for (const b of l.pads) {
        const pressed = (u: number, v: number) => {
          const hit = places.find((p) => contains(p.shape, b.x + u * b.w, b.y + v * b.h));
          return hit !== undefined && "key" in hit ? at.get(hit.key) : undefined;
        };
        for (let i = 1; i < 20; i++)
          for (let j = 1; j < 20; j++) {
            // a line between two arms is no place of its own
            if (flat(l) ? i % 4 === 0 : i === j || i + j === 20) continue;
            const [u, v] = [i / 20, j / 20];
            const got = pressed(u, v);
            expect(got, `${where} ${String(u)} ${String(v)}`).toBeDefined();
            if (flat(l)) {
              expect(got, `${where} ${String(u)} ${String(v)}`).toBe(PARTS[Math.floor(5 * u)]);
              continue;
            }
            // the arm of the edge that is nearest, in shares of the key's own width and height
            const [x, y] = [u - 0.5, v - 0.5];
            const arm = Math.abs(x) > Math.abs(y) ? (x < 0 ? "left" : "right") : y < 0 ? "up" : "down";
            if (got !== "centre") expect(got, `${where} ${String(u)} ${String(v)}`).toBe(arm);
          }
        expect(pressed(0.5, 0.5)).toBe("centre");
      }
    }
  });

  it("makes the middle of the five-way key 44 points long, and as wide where the arms beside it have 28 then", () => {
    for (const [where, , l] of all)
      for (const b of l.pads) {
        const { shape } = l.keys.find((k) => k.look === "centre") ?? {};
        if (shape === undefined) throw new Error(`no middle, ${where}`);
        const m = shapeBox(shape);
        if (flat(l)) {
          // side by side each part is one key of the row
          expect(m.w, where).toBeCloseTo(b.w / 5, 3);
          expect(m.h, where).toBeCloseTo(b.h, 3);
          expect(m.w, where).toBeGreaterThanOrEqual(44 - 0.08);
          continue;
        }
        for (const [own, whole, along] of [
          [m.w, b.w, b.w > b.h],
          [m.h, b.h, b.h >= b.w],
        ] as const) {
          const least = along ? 44 : Math.min(44, Math.max(34, whole - 56));
          expect(own, where).toBeGreaterThanOrEqual(Math.min(least, whole - 28) - 0.01);
          expect(own, where).toBeLessThanOrEqual(whole - 28 + 0.01);
        }
        // the line between it and an arm is the arm's
        const { places } = closeUpScene(facts, l, 1, 3).items[0] ?? {};
        const on = (x: number, y: number) => {
          const hit = places?.find((p) => contains(p.shape, x, y));
          return hit !== undefined && "key" in hit ? facts.nav.find((n) => n.key === hit.key)?.at : undefined;
        };
        const [cx, cy] = [b.x + b.w / 2, b.y + b.h / 2];
        const [across, down] = [m.w / 2 + 0.004, m.h / 2 + 0.004];
        for (const [x, y, at] of [
          [cx - across, cy, "left"],
          [cx + across, cy, "right"],
          [cx, cy - down, "up"],
          [cx, cy + down, "down"],
        ] as const)
          expect(on(x, y), where).toBe(at);
        expect(m.x + m.w / 2, where).toBeCloseTo(b.x + b.w / 2, 5);
        expect(m.y + m.h / 2, where).toBeCloseTo(b.y + b.h / 2, 5);
      }
  });

  it("has every key 44 points wide and high in a phone's window, a five-way key's middle as long and 34 wide", () => {
    const places = facts.cells.length > 0 ? [{}] : PLACES;
    for (const [w, h, more] of LYING.flatMap(([w, h, more]) => places.map((p) => [w, h, { ...more, ...p }] as const))) {
      const a = ask(w, h, { dpr: 3, ends: [2, 2], ...more });
      const l = closeUpLayout(face, facts, a);
      const where = `${String(w)}x${String(h)}${more.corner == null ? "" : " tab"} ${String(l.keysAt)}`;
      const scene = closeUpScene(facts, l, 1, 3);
      for (const k of l.keys) {
        if (k.look !== "cap" && k.look !== "centre") continue;
        const b = shapeBox(k.shape);
        const { w: across, h: high } = b;
        const right = k.look === "cap" && inRight(l, a, b);
        const least = right ? 41 : k.look === "cap" ? 44 : 34;
        if (right) {
          let own = 0;
          for (let x = l.display.x + l.display.w + 0.125; x < w; x += 0.25) {
            const hit = touchHit(scene, x, b.y + high / 2, reachOf(6.04));
            if (hit !== null && "key" in hit && hit.key === k.key) own += 0.25;
          }
          expect(own, `${where} ${String(face.names[k.key])}`).toBeGreaterThanOrEqual(43.75);
        }
        expect(Math.min(across, high), `${where} ${String(face.names[k.key])}`).toBeGreaterThanOrEqual(least - 0.01);
        expect(Math.max(across, high), `${where} ${String(face.names[k.key])}`).toBeGreaterThanOrEqual(44 - 0.01);
      }
      // a finger's way over the key from side to side, and from top to foot: 24 points of each arm on it, but for one that
      // gives the keys over it, or the display, their room on a low stage
      if (flat(l)) continue;
      const low = l.pads.some((b) => b.h < 88);
      const enough = low ? 14 : 24;
      for (const b of l.pads) {
        const own = new Map<string, number>();
        const count = (x: number, y: number) => {
          const hit = touchHit(scene, x, y, reachOf(6.04));
          const at = hit !== null && "key" in hit ? facts.nav.find((n) => n.key === hit.key)?.at : undefined;
          if (at !== undefined && at !== "centre") own.set(at, (own.get(at) ?? 0) + 0.25);
        };
        for (let x = 0.125; x < w; x += 0.25) count(x, b.y + b.h / 2);
        for (let y = 0.125; y < h; y += 0.25) count(b.x + b.w / 2, y);
        for (const [at, n] of own) expect(n, `${where} ${at} ${JSON.stringify(b)}`).toBeGreaterThanOrEqual(enough);
        expect(own.size, where).toBe(4);
      }
    }
  });

  it("has one gap between any two keys, without a hole, and every key on the lines of the others", () => {
    /** The boxes that lie together, by a gap or less. */
    const blocksOf = (boxes: readonly Box[]): Box[][] => {
      const near = (a: Box, b: Box) => shared(a, b).every((n) => n > -4.6);
      return boxes.reduce<Box[][]>((blocks, b) => {
        const [own, others] = [
          blocks.filter((g) => g.some((o) => near(o, b))),
          blocks.filter((g) => !g.some((o) => near(o, b))),
        ];
        return [...others, [b, ...own.flat()]];
      }, []);
    };
    for (const [at, a, l] of all) {
      const boxes = [...caps(l).map((k) => shapeBox(k.shape)), ...l.pads, ...turns(l).map(([, b]) => b)];
      const blocks = blocksOf(boxes);
      const beside = boxes.every((b) => b.x + b.w <= l.display.x || b.x >= l.display.x + l.display.w);
      expect(blocks.length, at).toBe(beside ? 2 : 1);
      const gap = a.mouse ? 12 : 4;
      for (const block of blocks) {
        const [x, y] = [Math.min(...block.map((b) => b.x)), Math.min(...block.map((b) => b.y))];
        const [w, h] = [Math.max(...block.map((b) => b.x + b.w)) - x, Math.max(...block.map((b) => b.y + b.h)) - y];
        // with half of the gap round each they fill their block: a wider one or a hole leaves some of it, a narrower one
        // takes some twice
        for (const b of block)
          for (const o of block)
            if (b !== o)
              expect(
                shared(b, o).some((n) => Math.abs(n + 4) < 0.51 || n < -4),
                at,
              ).toBe(true);
        const full = block.reduce((sum, b) => sum + (b.w + 4) * (b.h + 4), 0) / ((w + 4) * (h + 4));
        expect(Math.abs(full - 1), `${at} ${String(full)}`).toBeLessThan(0.006);
        // their distance from the display; on an upright page this stands in the middle of what is free
        const d = l.display;
        const to = beside ? (x < d.x ? d.x - x - w : x - d.x - d.w) : y - d.y - d.h;
        if (a.arrangement === "upright") expect(to, at).toBeGreaterThan(gap - 0.51);
        else expect(Math.abs(to - (beside && !a.mouse ? 2 : gap)), `${at} ${String(to)}`).toBeLessThan(0.51);
      }
      // two edges are in line or clearly apart
      if (a.mouse || a.w >= 1000) continue;
      const apart = (edges: number[], least: number) => {
        const sorted = [...edges].sort((p, q) => p - q);
        for (const [i, e] of sorted.entries()) {
          const by = e - (sorted[i - 1] ?? -Infinity);
          expect(by < 0.51 || by > least, `${at} ${String(by)}`).toBe(true);
        }
      };
      for (const block of blocks) {
        apart(
          block.map((b) => b.x),
          6,
        );
        apart(
          block.map((b) => b.x + b.w),
          6,
        );
      }
      apart(
        boxes.map((b) => b.y),
        20,
      );
      apart(
        boxes.map((b) => b.y + b.h),
        20,
      );
    }
  });

  it("has keys a finger finds, and a mouse", () => {
    for (const [at, a, l] of all) {
      for (const k of caps(l)) {
        const b = shapeBox(k.shape);
        // an upright page of 320 pixels has the eight programs in a row beside the key that takes the letters away
        const row = a.arrangement === "upright" && facts.programs.includes(k.key);
        // the letters' five rows are as low as a thumb can bear; without them a finger has every key of a phone held
        // sideways
        const typed = l.keys.some((o) => face.names[o.key] === "kb-q");
        const held = inRight(l, a, b) ? [41, 44] : [44, 44];
        const [across = 0, high = 0] = a.arrangement === "upright" ? [row ? 19 : 23, 24] : typed ? [23, 29] : held;
        const least = a.mouse ? [18, 22] : [across, high];
        expect(
          [b.w >= (least[0] ?? 0), b.h >= (least[1] ?? 0)],
          `${at} ${String(face.names[k.key])} ${JSON.stringify(b)}`,
        ).toEqual([true, true]);
      }
      for (const [id, box] of turns(l))
        expect([box.w >= 40, box.h >= 26], `${at} ${id} ${JSON.stringify(box)}`).toEqual([true, true]);
    }
  });
});

describe.each(PHONES)("the frame of a larger display of %s", (_, face) => {
  const facts = factsOf(face);
  const outer = (w: number, h: number): Box => ({ x: -0.01, y: -0.01, w: w + 0.02, h: h + 0.02 });

  it("is in the stage round the display, clear of every key and of what the page has there", () => {
    const wrong = asksOf(facts).flatMap((a) => {
      const l = closeUpLayout(face, facts, a);
      const { room, display } = l;
      const taken = [
        ...caps(l).map((k) => shapeBox(k.shape)),
        ...l.pads,
        ...turns(l).map(([, b]) => b),
        ...(a.corner === null ? [] : [a.corner]),
      ];
      const whole = { x: room.x - 0.01, y: room.y - 0.01, w: room.w + 0.02, h: room.h + 0.02 };
      return [
        ...(inside(whole, display) ? [] : [`${why(a)}: not round the display`]),
        ...(inside(outer(a.w, a.h), room) ? [] : [`${why(a)}: past the stage`]),
        ...taken.flatMap((b) => (over(room, b) && !over(display, b) ? [`${why(a)}: over ${JSON.stringify(b)}`] : [])),
      ];
    });
    expect(wrong).toEqual([]);
  });
});

describe("the scene of a display larger than its frame", () => {
  it("has the display as it is seen, and of its words what is", () => {
    const board = factsOf(lidded);
    const l = closeUpLayout(lidded, board, ask(814, 430, { dpr: 3, ends: [2, 2] }));
    const words = l.keys.flatMap((k) => (k.look === "word" ? [k.key] : []));
    expect(words).toHaveLength(4);
    const { display: at } = l;
    const [w, h] = [2 * at.w, 2 * at.h];
    const scene = (whole: Box, seen: Box) => closeUpScene(board, l, 4, 3, { whole, seen }).items[0];
    const boxes = (item: ReturnType<typeof scene>) =>
      item?.places.flatMap((p) => ("key" in p && words.includes(p.key) ? [shapeBox(p.shape)] : []));
    // its left half: no word is there
    const left = scene({ x: at.x, y: at.y, w, h }, at);
    expect([left?.screens[0]?.box, boxes(left)]).toEqual([at, []]);
    // its lower right quarter: the lower two, twice as large
    const right = scene({ x: at.x - at.w, y: at.y - at.h, w, h }, at);
    const wide = (2 * at.w * board.display.commands) / board.display.w;
    expect(boxes(right)?.map((b) => [b.x, b.y, b.w, b.h].map(Math.round))).toEqual(
      [0, 1].map((i) => [at.x + at.w - wide, at.y + (i * at.h) / 2, wide, at.h / 2].map(Math.round)),
    );
  });
});

describe("a close up's display", () => {
  const board = factsOf(lidded);

  /** What a page gives a close up on a glass held sideways: two points free at both ends. */
  const held = (w: number, h: number, more: Partial<CloseUpAsk> = {}) => ask(w, h, { dpr: 3, ends: [2, 2], ...more });
  const heights = (l: CloseUpLayout) =>
    [...new Set(caps(l).map((k) => Math.floor(shapeBox(k.shape).h + 0.01)))].sort((p, q) => p - q);

  it.each([
    // a browser that keeps its own bars, and the page alone on the glass
    [615, 393, [611, 190], [62, 128]],
    [734, 322, [710, 221], [44, 92]],
    [814, 430, [810, 253], [82, 169]],
  ] as const)(
    "of a phone with a keyboard is as large as leaves its rows of keys to a finger: %i by %i",
    (w, h, size, rows) => {
      const l = closeUpLayout(lidded, board, held(w, h));
      expect([l.display.w, l.display.h].map(Math.floor)).toEqual(size);
      expect(heights(l)).toEqual(rows);
      // the letters need more of the stage than those rows
      const typed = closeUpLayout(lidded, board, held(w, h, { letters: true }));
      expect(typed.display.w).toBeLessThanOrEqual(l.display.w);
    },
  );

  it("has the same keys over two rows as over three", () => {
    const keysOf = (w: number, h: number) =>
      closeUpLayout(lidded, board, held(w, h))
        .keys.map((k) => lidded.names[k.key])
        .sort();
    expect(keysOf(734, 322)).toEqual(keysOf(615, 393));
  });

  // the display over them, the row and the five-way key in it, each with the tab at the right and at the left
  it.each([
    ["an iPhone's Chrome", 805, 368, 20, [596, 596], 44, true],
    ["its Safari", 873, 366, 21, [590, 590], 44, true],
    ["one that stands, its page turned", 751, 430, 0, [725, 725], 59, true],
    ["the same in Safari", 739, 430, 0, [713, 720], 62, false],
    ["an Android phone", 863, 360, 0, [616, 616], 44, true],
    ["one that stands", 785, 412, 0, [720, 720], 44, true],
    ["a small iPhone alone on the glass", 667, 375, 0, [610, 610], 62, false],
  ] as const)(
    "of a phone without one is over all its keys in one row, as low as a finger bears: %s",
    (_, w, h, foot, sizes, row, parted) => {
      const facts = factsOf(wide);
      tabs(w, h).forEach((more, i) => {
        const bare = held(w, h, { ...more, foot, keysAt: "below" });
        const l = closeUpLayout(wide, facts, bare);
        expect(Math.floor(l.display.w)).toBe(sizes[i]);
        const line = [
          ...caps(l).map((k) => [wide.names[k.key] ?? "", shapeBox(k.shape)] as const),
          ...l.pads.map((b) => ["*", b] as const),
          ...turns(l),
        ].sort(([, a], [, b]) => a.x - b.x);
        // the layout's own key is the last, beside a key of the display's, never beside power or the end of a call
        expect(line.map(([name]) => name)).toEqual("* menu home send end voice power app1 app2 back swap".split(" "));
        expect(new Set(line.map(([, b]) => `${b.y.toFixed(1)} ${b.h.toFixed(1)}`)).size).toBe(1);
        expect(Math.floor(line[0]?.[1].h ?? 0)).toBeGreaterThanOrEqual(row);
        expect(flat(l)).toBe(parted);
        // and so it is with the bar beside it
        const shown = closeUpLayout(wide, facts, barred(bare));
        expect(flat(shown)).toBe(parted);
        for (const k of caps(shown)) expect(shapeBox(k.shape).w).toBeGreaterThanOrEqual(44 - 0.01);
      });
    },
  );

  it("of a phone without one is over two rows of keys where one leaves them too narrow", () => {
    const facts = factsOf(wide);
    for (const more of tabs(553, 375)) {
      const l = closeUpLayout(wide, facts, held(553, 375, { ...more, foot: 0, keysAt: "below" }));
      const top = Math.min(...caps(l).map((k) => shapeBox(k.shape).y));
      const [first, second] = [true, false].map((over) =>
        caps(l)
          .filter((k) => shapeBox(k.shape).y < top + 1 === over)
          .map((k) => wide.names[k.key]),
      );
      expect([first, second]).toEqual([
        ["menu", "home", "send", "end", "voice"],
        ["power", "app1", "app2", "back"],
      ]);
      expect(l.display.w).toBeGreaterThanOrEqual(527);
    }
  });

  it("of a phone without one has its keys where it is the larger, until they are put elsewhere", () => {
    const facts = factsOf(wide);
    for (const [w, h, more] of LYING) {
      const on = (keysAt: CloseUpAsk["keysAt"]) => closeUpLayout(wide, facts, held(w, h, { ...more, keysAt }));
      const [own, beside, below] = [on(null), on("beside"), on("below")];
      const where = `${String(w)}x${String(h)}`;
      expect(below.keysAt, where).toBe("below");
      expect(own.display.w, where).toBe(Math.max(beside.display.w, below.display.w));
      // the key that changes it is there where there is another place
      expect(own.swap === null, where).toBe(beside.keysAt === "below");
    }
    // and on a computer's page, whose window may be as high as it is wide
    for (const [w, h] of LARGE) {
      const on = (keysAt: CloseUpAsk["keysAt"]) => closeUpLayout(wide, facts, ask(w, h, { mouse: true, keysAt }));
      expect([on("beside").keysAt, on("below").keysAt]).toEqual(["beside", "below"]);
      expect(on(null).display.w).toBe(Math.max(on("beside").display.w, on("below").display.w));
      for (const l of [on("beside"), on("below")]) expect(l.swap).not.toBeNull();
    }
  });

  it("of a phone without one has the layout's own key at one place, wherever the keys are and whatever the stage", () => {
    const facts = factsOf(wide);
    const tablets = [
      [1180, 776],
      [1136, 820],
      [1024, 768],
      [1366, 980],
    ] as const;
    const asks = [
      ...LYING.map(([w, h, more]) => held(w, h, more)),
      ...[...SIDEWAYS, ...tablets].flatMap(([w, h]) => [
        ask(w, h, { dpr: 2, ends: [2, 2] }),
        ...tabs(w, h).map((more) => held(w, h, more)),
      ]),
      ...[...LARGE, [820, 1100] as const].flatMap(([w, h]) =>
        [false, true].map((bare) => ask(w, h, { mouse: true, bare })),
      ),
    ];
    let seen = 0;
    for (const a of asks.flatMap((a) => (a.open === null && a.corner !== null ? [a, barred(a)] : [a]))) {
      const both = (["beside", "below"] as const).map((keysAt) => closeUpLayout(wide, facts, { ...a, keysAt }));
      const [one, other] = both.map((l) => l.swap);
      if (one == null || other == null || both[0]?.keysAt !== "beside") continue;
      seen += 1;
      // a finger that comes down where it just did has it again: the middle of each lies in the other, to a pixel
      const middle = (b: Box) => ({ x: b.x + b.w / 2 - 1, y: b.y + b.h / 2 - 1, w: 2, h: 2 });
      expect([over(middle(one), other), over(middle(other), one)], why(a)).toEqual([true, true]);
      expect(Math.abs(one.x + one.w - other.x - other.w), why(a)).toBeLessThan(12);
      expect(Math.abs(one.y + one.h - other.y - other.h), why(a)).toBeLessThan(12);
      // and it isn't much higher than the one over it, which is pressed more often
      const column = caps(both[0])
        .map((k) => shapeBox(k.shape))
        .filter((b) => b.x < one.x + one.w && b.x + b.w > one.x);
      const [back] = column.filter((b) => b.y < one.y).sort((p, q) => q.y - p.y);
      expect(one.h - (back?.h ?? 0), why(a)).toBeLessThan(40);
    }
    expect(seen).toBeGreaterThan(100);
  });

  /** The names of a layout's keys left and right of its display, from the top; the five-way key as `*`. */
  const columns = (l: CloseUpLayout) => {
    const all = [
      ...caps(l).map((k) => ({ name: wide.names[k.key] ?? "", ...shapeBox(k.shape) })),
      ...l.pads.map((d) => ({ name: "*", ...d })),
    ].sort((a, b) => a.y - b.y);
    const at = (own: (b: Box) => boolean) => all.filter(own).map((k) => k.name);
    return [
      at((b) => b.x + b.w <= l.display.x),
      at((b) => b.x >= l.display.x + l.display.w),
      at((b) => b.y >= l.display.y + l.display.h),
    ];
  };

  it.each([
    ["a browser's page", 806, 369, 679, 679],
    ["one with a line of tabs", 793, 336, 640, 640],
    ["another's, on the whole width of the glass", 814, 366, 687, 687],
    ["a smaller glass's", 734, 343, 607, 583],
    ["one with a button at its foot", 667, 331, 540, 516],
  ] as const)(
    "of a phone without one is between its keys on a low stage, each at its side and in its order: %s",
    (_, w, h, size, beside) => {
      const facts = factsOf(wide);
      const order = [["send", "end", "voice", "menu", "home", "*"], ["power", "app1", "app2", "back"], []];
      for (const more of [...tabs(w, h), {}]) {
        const l = closeUpLayout(wide, facts, held(w, h, { ...more, keysAt: "beside" }));
        // it stands beside the tab at the left where that leaves its keys too low a column
        if (more.corner != null) expect(Math.floor(l.display.w)).toBe(more.corner.x === 0 ? beside : size);
        expect(columns(l)).toEqual(order);
        // the layout's own key at the foot of the right side, under a key of the display's
        const last = Math.max(
          ...caps(l)
            .map((k) => shapeBox(k.shape))
            .filter((b) => b.x > l.display.x)
            .map((b) => b.y),
        );
        expect(l.swap?.y).toBeGreaterThan(last);
      }
      // a computer's window has them there where it is as low
      expect(columns(closeUpLayout(wide, facts, ask(w, h, { mouse: true, keysAt: "beside" })))).toEqual(order);
    },
  );

  it.each([
    [747, 369],
    [806, 369],
    [814, 366],
    [734, 343],
    [793, 336],
    [667, 331],
    [861, 430],
  ] as const)(
    "has a five-way key as wide as the keys over it, as high as two or as the least leave it: %i by %i",
    (w, h) => {
      const facts = factsOf(wide);
      for (const more of tabs(w, h)) {
        const l = closeUpLayout(wide, facts, held(w, h, { ...more, keysAt: "beside" }));
        const [pad = { x: 0, y: 0, w: 0, h: 0 }] = l.pads;
        const over = caps(l).filter((k) => ["menu", "home"].includes(wide.names[k.key] ?? ""));
        expect(over).toHaveLength(2);
        for (const k of over) {
          const b = shapeBox(k.shape);
          expect([b.x, b.w]).toEqual([pad.x, pad.w]);
          if (b.h > 44.5) expect(Math.abs(pad.h - 2 * b.h - 4)).toBeLessThan(0.7);
          else expect(pad.h).toBeLessThan(92.5);
        }
        expect(pad.w).toBeGreaterThanOrEqual(80);
        expect(pad.h).toBeGreaterThanOrEqual(62);
        for (const k of caps(l)) expect(shapeBox(k.shape).h).toBeGreaterThanOrEqual(44);
        // both columns begin and end together, but for the row the tab has at the right, and what it takes at the left
        const [top, foot] = [Math.min(...caps(l).map((k) => shapeBox(k.shape).y)), pad.y + pad.h];
        const last = [...caps(l).map((k) => shapeBox(k.shape)), ...turns(l).map(([, b]) => b)].filter(
          (b) => b.x > l.display.x,
        );
        const end = Math.max(...last.map((b) => b.y + b.h));
        if (more.corner?.x === 0 && pad.x < 24) expect(more.corner.y - foot).toBeCloseTo(0, 0);
        else expect(end).toBeCloseTo(foot, 1);
        // about the display's middle, or ending at the tab, a little over the display's foot
        const off = more.corner?.x === 0 ? 8.5 : h === 366 || h === 336 ? 7.1 : 1.5;
        expect(Math.abs(top + end - 2 * l.display.y - l.display.h)).toBeLessThan(off);
      }
    },
  );

  it("loses nothing to the tab where it lies along the glass's foot, in what the glass keeps free there", () => {
    for (const [face, facts] of [[lidded, board] as const, [wide, factsOf(wide)] as const])
      for (const [w, h] of LYING)
        for (const keysAt of face === wide ? (["beside", "below"] as const) : [null]) {
          const on = (more: Partial<CloseUpAsk>) =>
            closeUpLayout(face, facts, held(w, h, { foot: 21, keysAt, ...more }));
          const lies = { ends: [2, 2], corner: { x: 0, y: h - 21, w: 82, h: 21 } } satisfies Partial<CloseUpAsk>;
          const [laid, bare] = [on(lies), on({})];
          const where = `${face.title} ${String(w)} by ${String(h)} ${String(keysAt)}`;
          expect(laid.display, where).toEqual(bare.display);
          expect(laid.keys, where).toEqual(bare.keys);
          for (const b of [...caps(laid).map((k) => shapeBox(k.shape)), ...laid.pads, laid.display])
            expect(over(b, lies.corner), where).toBe(false);
        }
  });

  it("has all of the glass's height but for the line at its foot, which begins 13 points over its end", () => {
    const facts = factsOf(wide);
    // a browser's page that keeps the room of its camera at one side alone, and a page alone on the glass
    for (const [w, h] of [[861, 366] as const, [861, 430] as const])
      for (const more of tabs(w, h)) {
        const { display } = closeUpLayout(wide, facts, held(w, h, { ...more, keysAt: "beside" }));
        expect(display.y + display.h).toBeLessThanOrEqual(h - 13);
        expect(display.w).toBeGreaterThanOrEqual(h === 366 ? 700 : 725);
      }
  });

  it("leaves a finger on a narrow five-way key every arm and its middle, never the display", () => {
    const facts = factsOf(wide);
    for (const more of tabs(805, 368)) {
      const l = closeUpLayout(wide, facts, held(805, 368, { ...more, keysAt: "beside" }));
      const scene = closeUpScene(facts, l, 1, 3);
      // an iPhone's points a millimetre
      const reach = reachOf(6.04);
      const hits = new Map<string, [number, number, number, number]>();
      for (let y = 0; y < 368; y++)
        for (let x = 0; x < 160; x++) {
          const hit = touchHit(scene, x, y, reach);
          if (hit === null || !("key" in hit)) continue;
          const name = wide.names[hit.key] ?? "";
          const [x0, y0, x1, y1] = hits.get(name) ?? [x, y, x, y];
          hits.set(name, [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)]);
          expect(x < l.display.x || y < l.display.y || y >= l.display.y + l.display.h).toBe(true);
        }
      const size = (name: string) => {
        const [x0, y0, x1, y1] = hits.get(name) ?? [0, 0, 0, 0];
        return [x1 - x0 + 1, y1 - y0 + 1].sort((a, b) => a - b);
      };
      for (const arm of ["up", "down", "left", "right"]) {
        const [short = 0, long = 0] = size(arm);
        // the tab under it takes a point of it
        expect(short, arm).toBeGreaterThanOrEqual(more.corner?.x === 0 ? 23 : 24);
        expect(long, arm).toBeGreaterThanOrEqual(44);
      }
      const [across = 0, high = 0] = size("select");
      // 34 by 44, at whole points
      expect(across).toBeGreaterThanOrEqual(33);
      expect(high).toBeGreaterThanOrEqual(43);
      // beside the notch, past the stage's end, a finger has the key at its height
      const at = (y: number) => {
        const hit = touchHit(scene, -30, y, reach);
        return hit !== null && "key" in hit ? wide.names[hit.key] : null;
      };
      const middleOf = (name: string) => {
        const k = l.keys.find((o) => wide.names[o.key] === name);
        const b = k === undefined ? { y: 0, h: 0 } : shapeBox(k.shape);
        return b.y + b.h / 2;
      };
      const left = columns(l)[0]?.map((name) => (name === "*" ? "left" : name)) ?? [];
      expect(left.length).toBeGreaterThan(4);
      expect(left.at(-1)).toBe("left");
      for (const name of left) expect(at(middleOf(name))).toBe(name);
    }
  });

  it("keeps its keys out of the tab's corner and of what the glass keeps at its foot", () => {
    for (const [face, facts] of [[lidded, board] as const, [wide, factsOf(wide)] as const])
      for (const [w, h] of SIDEWAYS)
        for (const more of tabs(w, h)) {
          const l = closeUpLayout(face, facts, held(w, h, more));
          const foot = { x: 0, y: h - 21, w, h: 21 };
          const keys = [...caps(l).map((k) => shapeBox(k.shape)), ...l.pads, ...turns(l).map(([, b]) => b)];
          const { corner } = more;
          for (const b of [...keys, l.display])
            expect(corner !== null && corner !== undefined && over(b, corner), `${String(w)}x${String(h)}`).toBe(false);
          for (const b of keys) expect(over(b, foot), `${String(w)}x${String(h)} ${JSON.stringify(b)}`).toBe(false);
        }
  });

  it.each([
    // the page as it lies, and as it stands with its bar's tab over the display's end
    ["a browser on the whole width of the glass", [814, 366], [739, 430]],
    ["the same with the camera's room at one side alone", [861, 366], [739, 430]],
    ["a smaller glass", [734, 343], [659, 393]],
    ["a glass without a notch", [740, 312], [612, 360]],
    ["a browser that leaves its page nothing beside a notch", [806, 369], [751, 430]],
  ] as const)(
    "is as large on a page that lies as on one that stands, but for what a five-way key's middle needs: %s",
    (_, [w, h], [sw, sh]) => {
      for (const [face, facts] of [[lidded, board] as const, [wide, factsOf(wide)] as const]) {
        const stands = closeUpLayout(face, facts, held(sw, sh, { ends: [2, 44], keysAt: "beside" }));
        for (const more of tabs(w, h)) {
          const lies = closeUpLayout(face, facts, held(w, h, { ...more, keysAt: "beside" }));
          // or, where the tab is under that key on the smaller glass, for the column's place beside it
          const least = face !== wide ? 1 : more.corner?.x === 0 && h === 343 ? 0.935 : 0.975;
          expect(lies.display.w, face.title).toBeGreaterThanOrEqual(least * stands.display.w);
        }
      }
    },
  );

  it("has the tab's sign in line with the column of keys that ends at it, a finger's breadth about it free", () => {
    const facts = factsOf(wide);
    let [lined, both] = [0, 0];
    for (const [w, h] of SIDEWAYS)
      for (const more of tabs(w, h)) {
        const asked = held(w, h, { ...more, keysAt: "beside" });
        const l = closeUpLayout(wide, facts, asked);
        if (l.axis === null) continue;
        lined++;
        const at = more.corner?.x === 0 ? l.axis : w - l.axis;
        const tall = more.corner?.x === 0 ? h - 51 : 0;
        const boxes = [...caps(l).map((k) => shapeBox(k.shape)), ...l.pads, ...turns(l).map(([, b]) => b)];
        const column = boxes.filter((b) => b.x < at && b.x + b.w > at);
        expect(column.length, why(asked)).toBeGreaterThan(2);
        for (const b of column) expect(b.x + b.w / 2, why(asked)).toBeCloseTo(at, 0);
        const about = { x: at - 22, y: tall, w: 44, h: 51 };
        for (const b of [...boxes, l.display]) expect(over(b, about), why(asked)).toBe(false);
        // the bar beside it has its arrow in itself
        expect(closeUpLayout(wide, facts, barred(asked)).axis).toBeNull();
      }
    expect(lined).toBeGreaterThan(SIDEWAYS.length);
    // and stays there with the row under the display, over the layout's own key
    for (const [w, h] of SIDEWAYS) {
      const [at, below] = (["beside", "below"] as const).map((keysAt) =>
        closeUpLayout(wide, facts, held(w, h, { ...tabs(w, h)[0], keysAt })),
      );
      const own = below?.swap;
      if (at?.axis == null || own == null) continue;
      const where = `${String(w)} by ${String(h)}`;
      expect(below?.axis, where).toBeCloseTo(at.axis, 5);
      expect(w - at.axis, where).toBeGreaterThan(own.x);
      if (own.w < 60) expect(own.x + own.w / 2, where).toBeCloseTo(w - at.axis, 0);
      both++;
    }
    expect(both).toBeGreaterThan(SIDEWAYS.length / 2);
  });

  it("is across an upright page, in the middle of what the keys at its foot leave", () => {
    for (const [w, h] of STANDING)
      for (const [face, facts] of [[lidded, board] as const, [wide, factsOf(wide)] as const]) {
        const where = `${face.title} ${String(w)} by ${String(h)}`;
        const on = (more: Partial<CloseUpAsk> = {}, high: number = h) => {
          const l = closeUpLayout(face, facts, ask(w, high, { arrangement: "upright", dpr: 3, ...more }));
          const boxes = [...caps(l).map((k) => shapeBox(k.shape)), ...l.pads];
          return { l, top: Math.min(...boxes.map((k) => k.y)), foot: Math.max(...boxes.map((k) => k.y + k.h)) };
        };
        const { l, top, foot } = on();
        expect(l.display.x).toBe(2);
        expect(l.display.w).toBeCloseTo(w - 4, 0);
        expect(foot).toBeCloseTo(h - 2, 3);
        // as much free over it as under it; on a page that is low for the letters it is higher up
        const { y, h: tall } = l.display;
        const under = top - y - tall;
        expect(y, where).toBeGreaterThanOrEqual(2);
        expect(under, where).toBeGreaterThanOrEqual(y > 2 ? y - 0.7 : 3.5);
        if (h >= 750 || (face === wide && h > 600)) expect(Math.abs(under - y), where).toBeLessThan(0.7);
        // it stays where it is as the letters come, which are under it …
        const typed = on({ letters: true });
        expect(typed.l.display, where).toEqual(l.display);
        expect(typed.top - y - tall, where).toBeGreaterThan(3.5);
        // … and as the page's bar goes, which the keys follow down
        for (const more of [{}, { letters: true }]) {
          const alone = on({ ...more, away: 44 }, h + 44);
          expect(alone.foot).toBeCloseTo(h + 42, 3);
          if (h > 600) expect(Math.abs(alone.l.display.y - y), where).toBeLessThan(0.7);
        }
      }
  });

  it("fills a computer's full screen from side to side, or from top to its keys", () => {
    for (const [w, h] of LARGE) {
      const { display } = closeUpLayout(lidded, board, ask(w, h, { mouse: true, bare: true }));
      const high = h - 2 * 12 - 2 * 38 - 4;
      expect(display.w > w - 1 || display.h > high - 12, `${String(w)}x${String(h)} ${JSON.stringify(display)}`).toBe(
        true,
      );
    }
  });

  it("is drawn at a whole number of the screen's pixels where little is lost by it", () => {
    // 1334 across at 1366: twice its 640
    const { display } = closeUpLayout(lidded, board, ask(1366, 640, { mouse: true }));
    expect(display.w).toBe(1280);
  });

  it("has its words for keys where it says them, and the keys beside them under it on an upright page", () => {
    const sideways = closeUpLayout(lidded, board, ask(796, 390));
    const words = sideways.keys.filter((k) => board.words.includes(k.key));
    expect(words.map((k) => [k.key, k.look])).toEqual(board.words.map((k) => [k, "word"]));
    words.forEach((k, i) => {
      const b = shapeBox(k.shape);
      expect(b.w / sideways.display.w).toBeCloseTo(85 / 640, 6);
      expect(b.x + b.w).toBeCloseTo(sideways.display.x + sideways.display.w, 6);
      expect(b.y).toBeCloseTo(sideways.display.y + (i * sideways.display.h) / words.length, 6);
    });
    // drawn keys like the others, or with a copy of the display's word, at the same place
    const upright = (more: Partial<CloseUpAsk> = {}) =>
      closeUpLayout(lidded, board, ask(390, 664, { arrangement: "upright", ...more })).keys.filter((k) =>
        board.words.includes(k.key),
      );
    expect(upright().map((k) => [k.key, k.look, k.part])).toEqual(board.words.map((k) => [k, "cap", undefined]));
    const copies = upright({ copied: true });
    expect(copies.map((k) => [k.look, k.part?.y])).toEqual([0, 50, 100, 150].map((y) => ["copy", y]));
    expect(copies.every((k) => k.part?.x === 555 && k.part.w === 85)).toBe(true);
    expect(copies.map((k) => shapeBox(k.shape))).toEqual(upright().map((k) => shapeBox(k.shape)));
  });

  it("has a word pressed for its key where the layout has none of these keys, and nowhere else", () => {
    const own = (l: CloseUpLayout) => l.keys.filter((k) => board.words.includes(k.key)).map((k) => k.look);
    for (const a of asksOf(board)) {
      const looks = own(closeUpLayout(lidded, board, a));
      expect(looks, why(a)).toEqual(board.words.map(() => (a.arrangement === "upright" ? "cap" : "word")));
    }
    // of the whole phone the same: a picture with one of them has them all by its keys
    const [first = 0, ...others] = board.words;
    expect(wordKeys(board, new Set(board.programs))).toEqual(board.words);
    expect([wordKeys(board, new Set(board.words)), wordKeys(board, new Set([first]))]).toEqual([[], []]);
    expect(others).toHaveLength(3);
    expect(wordKeys(factsOf(wide), new Set())).toEqual([]);
  });

  it("has the key that changes its keys under the same finger in every set of them, at the lower left", () => {
    let there = 0;
    const missed: string[] = [];
    for (const a of asksOf(board).filter((o) => !o.letters && !o.mouse && o.w < 1000)) {
      const { swap } = closeUpLayout(lidded, board, a);
      if (swap === null) continue;
      there++;
      const l = closeUpLayout(lidded, board, { ...a, letters: true });
      const [b, at] = [l.swap ?? { x: 0, y: 0, w: 0, h: 0 }, why(a)];
      const [x, y] = [swap.x + swap.w / 2, swap.y + swap.h / 2];
      if (!contains({ rect: b }, x, y)) missed.push(`${at} ${JSON.stringify([swap, b])}`);
      for (const [own, set] of [
        [swap, closeUpLayout(lidded, board, a)],
        [b, l],
      ] as const)
        for (const k of caps(set)) {
          const o = shapeBox(k.shape);
          expect(o.x >= own.x - 0.5 && o.y + o.h <= own.y + own.h + 0.5, at).toBe(true);
        }
    }
    expect(missed.join("\n")).toBe("");
    expect(there).toBeGreaterThan(20);
  });
});

describe("a computer's keyboard under the display", () => {
  it("has its letters on one grid", () => {
    const facts = factsOf(lidded);
    const l = closeUpLayout(lidded, facts, ask(1440, 790, { mouse: true }));
    const x = (name: string) => {
      const k = l.keys.find((o) => lidded.names[o.key] === `kb-${name}`);
      return k === undefined ? null : shapeBox(k.shape).x;
    };
    // 1 over q over a over z, as the phone has them
    expect(["q", "a", "z"].map(x)).toEqual(["1", "1", "1"].map(x));
    expect(["w", "s", "x"].map(x)).toEqual(["2", "2", "2"].map(x));
  });
});

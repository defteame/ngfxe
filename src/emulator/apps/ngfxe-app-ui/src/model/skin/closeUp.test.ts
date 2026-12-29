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
  callKeys,
  closeUpFacts,
  closeUpLayout,
  closeUpScene,
  opensWide,
  type CloseUpAsk,
  type CloseUpFacts,
  type CloseUpLayout,
  type CloseUpPhoto,
} from "./closeUp";
import { contains, shapeBox, type Box } from "./scene";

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
  [764, 332],
  [796, 390],
  [884, 430],
] as const;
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
  letters: false,
  programs: false,
  photo: null,
  ends: [0, 0],
  mouse: false,
  bare: false,
  ...more,
});

/** The keys of a keyboard on a picture of it, laid on it by their places. */
const pictureOf = (facts: CloseUpFacts): CloseUpPhoto => ({
  wide: 2.6,
  keys: facts.cells.map(({ key, cell }) => {
    const [x, y, w, h] = [cell.start / 104, (cell.row - 1) / 6, cell.width / 104, cell.rows / 6];
    return {
      key,
      ring: [
        [x, y],
        [x + w, y],
        [x + w, y + h],
        [x, y + h],
      ] as const,
    };
  }),
});

/** Every stage, arrangement and set of keys a page may ask for. */
function asksOf(facts: CloseUpFacts): CloseUpAsk[] {
  const board = facts.cells.length > 0;
  const sets = board ? [{}, { letters: true }, { letters: true, programs: true }] : [{}];
  const photo = board ? pictureOf(facts) : null;
  return sets.flatMap((l) => [
    ...SIDEWAYS.flatMap(([w, h]) =>
      ([1, 2, 3] as const).flatMap((dpr) => [
        ask(w, h, { dpr, ...l }),
        // a glass with round corners, or a notch at one end
        ask(w, h, { dpr, ...l, ends: [44, 6] }),
        ...(photo === null ? [] : [ask(w, h, { dpr, arrangement: "photo", photo })]),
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
  `${String(a.w)}x${String(a.h)}@${String(a.dpr)} ${a.arrangement}${a.letters ? " letters" : ""}${a.programs ? " programs" : ""}${a.ends[0] > 0 ? " ends" : ""}${a.mouse ? " mouse" : ""}${a.bare ? " bare" : ""}`;

/** The part of two boxes they share, wide and high. */
const shared = (a: Box, b: Box): [number, number] => [
  Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x),
  Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y),
];
const over = (a: Box, b: Box) => shared(a, b).every((n) => n > 0.01);

/** A layout's keys that are boxes of their own: not a word's place on the display, nor the five-way key's parts. */
const caps = (l: CloseUpLayout) => l.keys.filter((k) => !["word", "arm", "centre"].includes(k.look));
/** The layout's own two keys, which are not the phone's. */
const turns = (l: CloseUpLayout) =>
  Object.entries({ swap: l.swap, programs: l.programs }).flatMap(([id, box]) =>
    box === null ? [] : [[id, box] as const],
  );
const discs = (l: CloseUpLayout): Box[] =>
  l.discs.map((d) => ({ x: d.cx - d.r, y: d.cy - d.r, w: 2 * d.r, h: 2 * d.r }));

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
    // the call's two first, and the one that ends the phone's run last
    expect(names(wide, callKeys(wide, f))).toEqual(["send", "end", "voice", "power"]);
    expect(names(wide, f.power)).toEqual(["power"]);
    expect(f.display.touch).toBe(true);
  });
});

describe("the arrangement a stage shows", () => {
  it("is the upright one where a narrow page stands, and never where it lies", () => {
    expect(arrangementOn("drawn", { w: 390, h: 664 })).toBe("upright");
    expect(arrangementOn("photo", { w: 390, h: 664 })).toBe("upright");
    expect(arrangementOn("upright", { w: 844, h: 390 })).toBe("drawn");
    expect(arrangementOn("photo", { w: 844, h: 390 })).toBe("photo");
    // a tablet that stands has the room of one that lies
    expect(arrangementOn("drawn", { w: 820, h: 1100 })).toBe("drawn");
  });
});

describe.each(PHONES)("the close up of %s", (_, face) => {
  const facts = factsOf(face);
  const all = asksOf(facts).map((a) => [why(a), a, closeUpLayout(face, facts, a)] as const);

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
        ...discs(l).map((d) => ["disc", d] as const),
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

  it("has keys a finger finds, and a mouse", () => {
    for (const [at, a, l] of all) {
      for (const k of caps(l)) {
        const b = shapeBox(k.shape);
        // an upright page of 320 pixels has the eight programs in a row beside the key that takes the letters away; a
        // picture's keys are as its keyboard has them
        const row = a.arrangement === "upright" && facts.programs.includes(k.key);
        const least = k.look === "photo" ? [12, 12] : a.mouse ? [18, 22] : [row ? 19 : 23, 24];
        expect(
          [b.w >= (least[0] ?? 0), b.h >= (least[1] ?? 0)],
          `${at} ${String(face.names[k.key])} ${JSON.stringify(b)}`,
        ).toEqual([true, true]);
      }
      for (const [id, box] of turns(l)) expect([box.w >= 40, box.h >= 26], `${at} ${id}`).toEqual([true, true]);
    }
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
    [615, 393, [611, 190], [37, 73]],
    [734, 322, [560, 175], [37, 46]],
  ] as const)(
    "of a phone with a keyboard is as large as leaves its two rows of keys to a finger: %i by %i",
    (w, h, size, rows) => {
      const l = closeUpLayout(lidded, board, held(w, h));
      expect([l.display.w, l.display.h].map(Math.floor)).toEqual(size);
      expect(heights(l)).toEqual(rows);
      // the letters need more of the stage than those rows
      const typed = closeUpLayout(lidded, board, held(w, h, { letters: true }));
      expect(typed.display.w).toBeLessThanOrEqual(l.display.w);
    },
  );

  it.each([
    [615, 393, [611, 305]],
    [734, 322, [472, 236]],
  ] as const)("of a phone without one leaves all its keys one line of one height: %i by %i", (w, h, size) => {
    const facts = factsOf(wide);
    const l = closeUpLayout(wide, facts, held(w, h));
    expect([l.display.w, l.display.h].map(Math.floor)).toEqual(size);
    expect(l.discs).toEqual([]);
    const boxes = caps(l).map((k) => ({ name: wide.names[k.key], look: k.look, ...shapeBox(k.shape) }));
    const [top, foot] = [Math.min(...boxes.map((k) => k.y)), Math.max(...boxes.map((k) => k.y + k.h))];
    expect(foot - top).toBeCloseTo(76, 3);
    expect(top - (l.display.y + l.display.h)).toBeCloseTo(6, 3);
    // as wide as the display, and never too narrow for the words on the keys
    const [left, right] = [Math.min(...boxes.map((k) => k.x)), Math.max(...boxes.map((k) => k.x + k.w))];
    expect(right - left).toBeCloseTo(Math.max(l.display.w, 611), 0);
  });

  it("has the keys of a phone without a keyboard in one order of equal columns on every stage that lies", () => {
    const facts = factsOf(wide);
    const order = (a: CloseUpAsk) => {
      const l = closeUpLayout(wide, facts, a);
      const all = l.keys.filter((k) => k.look !== "word").map((k) => ({ key: k.key, ...shapeBox(k.shape) }));
      expect(Math.max(...all.map((k) => k.w)) - Math.min(...all.map((k) => k.w)), why(a)).toBeLessThan(0.01);
      return all.sort((p, q) => (Math.abs(p.x - q.x) > 1 ? p.x - q.x : p.y - q.y)).map((k) => wide.names[k.key]);
    };
    const row = order(held(615, 393));
    expect(row).toEqual([
      ..."menu home app1 app2 back send end voice power".split(" "),
      ..."left up down right".split(" "),
      expect.any(String) as string,
    ]);
    for (const a of [held(734, 322), held(844, 390), ask(1440, 818, { mouse: true }), ask(900, 560)])
      expect(order(a), why(a)).toEqual(row);
  });

  it("is across an upright page, two points free round it, the keys at the page's foot", () => {
    for (const [w, h] of STANDING)
      for (const [face, facts] of [[lidded, board] as const, [wide, factsOf(wide)] as const]) {
        const l = closeUpLayout(face, facts, ask(w, h, { arrangement: "upright", dpr: 3 }));
        expect(l.display).toMatchObject({ x: 2, y: 2 });
        expect(l.display.w).toBeCloseTo(w - 4, 0);
        const feet = [...caps(l).map((k) => shapeBox(k.shape)), ...discs(l)].map((k) => k.y + k.h);
        expect(Math.max(...feet)).toBeCloseTo(h - 2, 3);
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

  it("has its words for keys where it says them, and again under it on an upright page", () => {
    const sideways = closeUpLayout(lidded, board, ask(796, 390));
    const words = sideways.keys.filter((k) => board.words.includes(k.key));
    expect(words.map((k) => [k.key, k.look])).toEqual(board.words.map((k) => [k, "word"]));
    words.forEach((k, i) => {
      const b = shapeBox(k.shape);
      expect(b.w / sideways.display.w).toBeCloseTo(85 / 640, 6);
      expect(b.x + b.w).toBeCloseTo(sideways.display.x + sideways.display.w, 6);
      expect(b.y).toBeCloseTo(sideways.display.y + (i * sideways.display.h) / words.length, 6);
    });
    const upright = closeUpLayout(lidded, board, ask(390, 664, { arrangement: "upright" }));
    const copies = upright.keys.filter((k) => k.look === "copy");
    expect(copies.map((k) => k.part?.y)).toEqual([0, 50, 100, 150]);
    expect(copies.every((k) => k.part?.x === 555 && k.part.w === 85)).toBe(true);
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

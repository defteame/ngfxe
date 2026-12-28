// SPDX-License-Identifier: MPL-2.0
// The drawn phone where its display lies wide between its keys or over a keyboard (`./drawnWide.ts`): each key once,
// clear of the others and of the display, pressed where it is drawn; the keyboard's rows and columns as its phone gives
// them; and the demo communicator (`../../core/mockDemos.ts`) through the Generic presenter, open so and closed a bar
// phone, each round its own display. Every phone drawn so (`@ngfxe/core/key-faces`) is held here, as the bar phones are
// in `./drawn.test.ts`.

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { communicatorOf } from "../../core/mockDemos";
import type { Face, KeyPlace } from "../../core/types";
import { inside, overlaps } from "../../test/shapes";
import { barFace } from "../../test/skins";
import { boundsOf, type DrawnLayout, type PlacedKey } from "./drawn";
import { isWide, wideLayout } from "./drawnWide";
import { genericLayout, genericPresenter } from "./genericPresenter";
import { keyInfo, keyPlaces, placeOrder } from "./keys";
import { contains } from "./scene";

const COVER =
  "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right select send end power hook charger headset simout".split(" ");
const face = communicatorOf(barFace(128, 128, [], COVER));
const [OPEN, CLOSED] = [0, 1];

const named = (of: Pick<Face, "names">, d: DrawnLayout, name: string) => {
  const k = d.keys.find((x) => of.names[x.key] === name);
  if (k === undefined) throw new Error(`no key ${name}`);
  return boundsOf(k.shape);
};

/** The keys of a phone whose front is one wide display, as the Nokia 7710's: the navigation key over two keys left of
 *  it, three right of it, three on the top edge, one on the right. */
const SEATS: Record<string, KeyPlace> = {
  menu: { on: "display", side: "left", slot: 0 },
  home: { on: "display", side: "left", slot: 1 },
  app1: { on: "display", side: "right", slot: 0 },
  app2: { on: "display", side: "right", slot: 1 },
  back: { on: "display", side: "right", slot: 2 },
  send: { on: "edge", side: "top", slot: 0 },
  end: { on: "edge", side: "top", slot: 1 },
  voice: { on: "edge", side: "top", slot: 2 },
  power: { on: "edge", side: "right", slot: 0 },
};
const front = { names: ["up", "right", "down", "left", "select", ...Object.keys(SEATS)] };
const placedFront: PlacedKey[] = keyPlaces({
  names: front.names,
  kinds: front.names.map(() => "press"),
  places: front.names.map((n) => SEATS[n] ?? null),
}).flatMap((place, key) => (place ? [{ key, place }] : []));

/** The phones drawn so: every one whose keys are all reached at once and are not a bar phone's. */
const WIDE = KEY_FACES.map((f): Face => ({ ...barFace(f.lcd_w, f.lcd_h), ...f })).filter((f) =>
  isWide(genericLayout(f, 0, 1, 1).keys),
);

describe("a phone worked with its display wide", () => {
  const cases = [1 / 3, 0.5, 1, 2, 3].flatMap((s) => [0, 1, 3].map((corner) => ({ s, corner })));

  const phones: [title: string, at: (s: number, corner: number) => DrawnLayout, count: number][] = [
    ["a communicator open", (s, corner) => genericLayout(face, OPEN, s, 1, corner), 75],
    ["one wide display", (s, corner) => wideLayout(placedFront, 640 * s, { w: 640 * s, h: 320 * s }, corner), 14],
    ...WIDE.map((f): (typeof phones)[number] => [
      `the ${f.title}`,
      (s, corner) => genericLayout(f, 0, s, 1, corner),
      f.names.filter((name, k) => f.kinds[k] === "press" && name !== "hook").length,
    ]),
  ];

  it.each(phones)("has each key once, clear of the others and the display, pressed where drawn: %s", (_, at, count) => {
    for (const { s, corner } of cases) {
      const d = at(s, corner);
      const why = `${String(s)} ${String(corner)}`;
      expect(new Set(d.keys.map((k) => k.key)).size, why).toBe(count);
      expect(overlaps(d.keys), why).toEqual([]);
      expect(inside(d.body, d.glass), why).toBe(true);
      expect(inside(d.glass, d.screen), why).toBe(true);
      for (const k of d.keys) {
        const b = boundsOf(k.shape);
        const name = `${JSON.stringify(k.place)} ${why}`;
        expect(inside(k.place.on === "edge" ? d.box : d.body, b), name).toBe(true);
        const clear =
          b.x + b.w <= d.glass.x ||
          b.x >= d.glass.x + d.glass.w ||
          b.y >= d.glass.y + d.glass.h ||
          b.y + b.h <= d.glass.y;
        expect(clear, name).toBe(true);
        // its middle presses it alone, an arm's where its arrow is
        const part = k.place.on === "nav" ? k.place.at : "centre";
        const [x, y] =
          part !== "centre" && d.nav
            ? [
                d.nav.cx + { up: 0, right: 0.7, down: 0, left: -0.7 }[part] * d.nav.r,
                d.nav.cy + { up: -0.7, right: 0, down: 0.7, left: 0 }[part] * d.nav.r,
              ]
            : [b.x + b.w / 2, b.y + b.h / 2];
        expect(
          d.keys.filter((o) => contains(o.shape, x, y)).map((o) => o.key),
          name,
        ).toEqual([k.key]);
      }
    }
  });

  it("has its keyboard's keys in their rows, a wide one over its columns and a high one over its rows", () => {
    const d = genericLayout(face, OPEN, 1, 1);
    const at = (name: string) => named(face, d, `kb-${name}`);
    const [q, w, a, enter, space, esc, desk] = ["q", "w", "a", "enter", "space", "esc", "desk"].map(at);
    const [up, down, left, right] = ["up", "down", "left", "right"].map((d) => at(`stick-${d}`));
    if (!q || !w || !a || !enter || !space || !esc || !desk) throw new Error("no keys");
    if (!up || !down || !left || !right) throw new Error("no joystick");
    expect([w.y, w.w, w.h]).toEqual([q.y, q.w, q.h]);
    expect(a.x).toBeCloseTo(q.x, 9);
    const [step, row] = [w.x - q.x, a.y - q.y];
    expect(enter.h).toBeCloseTo(q.h + row, 9);
    expect(space.w).toBeCloseTo(q.w + 2 * step, 9);
    // eight keys over thirteen columns, from the first column's left to the last one's right
    expect(desk.x).toBeCloseTo(esc.x, 9);
    const [own, back] = [at("myown"), at("backspace")];
    expect(own.x + own.w).toBeCloseTo(back.x + back.w, 9);
    // the stick, round, over two rows and two columns
    expect(right.x + right.w - left.x).toBeCloseTo(down.y + down.h - up.y, 9);
    expect(down.y + down.h - up.y).toBeCloseTo(enter.h, 9);
    // under the fold, and the display and the command buttons over it
    const fold = d.fold ?? 0;
    expect(fold).toBeGreaterThan(d.glass.y + d.glass.h);
    for (const k of d.keys) expect(boundsOf(k.shape).y > fold, face.names[k.key]).toBe(k.place.on === "keyboard");
  });

  it("has the keys beside its display in their order from the top, the navigation key over those left of it", () => {
    const d = wideLayout(placedFront, 640, { w: 640, h: 320 });
    const at = (n: string) => named(front, d, n);
    const [menu, home, back] = [at("menu"), at("home"), at("back")];
    expect(d.nav?.select).toBe(true);
    expect((d.nav?.cy ?? 0) + (d.nav?.r ?? 0)).toBeLessThan(menu.y);
    expect(menu.y).toBeLessThan(home.y);
    expect([at("app1").y < at("app2").y, at("app2").y < back.y]).toEqual([true, true]);
    expect(menu.x + menu.w).toBeLessThan(d.glass.x);
    expect(back.x).toBeGreaterThan(d.glass.x + d.glass.w);
    // the edges': the calls' and the voice key along the top, the power key on the right
    const [send, end, voice, power] = [at("send"), at("end"), at("voice"), at("power")];
    expect([send.x + send.w <= end.x, end.x + end.w <= voice.x]).toEqual([true, true]);
    expect(voice.x + voice.w).toBeLessThan(d.body.x + d.body.w - d.radius.top);
    expect(send.y + send.h).toBeCloseTo(d.body.y, 9);
    expect(power.x).toBeCloseTo(d.body.x + d.body.w, 9);
    // the list knows each of them, and one piece
    expect(front.names.filter((n) => keyInfo(n) === undefined)).toEqual([]);
    expect([d.fold, d.keypad, d.earpiece, d.mic]).toEqual([null, null, null, null]);
  });

  it("makes a disc of a stick whose directions have places", () => {
    const stick = (part: "up" | "right" | "down" | "left" | "centre"): KeyPlace => ({
      on: "keyboard",
      row: 0,
      start: 8,
      width: 16,
      rows: 2,
      part,
    });
    const keys = (["up", "right", "down", "left", "centre"] as const).map((p, key) => ({ key, place: stick(p) }));
    const letter: PlacedKey = { key: 5, place: { on: "keyboard", row: 0, start: 0, width: 8, rows: 1 } };
    const d = wideLayout([letter, ...keys], 640, { w: 640, h: 200 });
    expect(d.nav?.select).toBe(true);
    expect(overlaps(d.keys)).toEqual([]);
    expect(new Set([letter, ...keys].map((k) => placeOrder(k.place))).size).toBe(6);
  });

  it("draws a key of another place too, under the rest", () => {
    // a key past the phone's own
    const spare = face.names.length;
    const odd: PlacedKey = { key: spare, place: { on: "pad", row: 5, col: 0 } };
    const d = genericLayout(face, OPEN, 1, 1);
    const more = wideLayout([...d.keys.map(({ key, place }) => ({ key, place })), odd], 640, { w: 640, h: 200 });
    const b = boundsOf(more.keys.find((k) => k.key === spare)?.shape ?? { rect: more.box });
    expect(inside(more.body, b)).toBe(true);
    expect(b.y).toBeGreaterThan((more.keypad?.y ?? 0) + (more.keypad?.h ?? 0));
    expect(overlaps(more.keys)).toEqual([]);
  });
});

describe("a communicator on the Generic presenter", () => {
  const p = genericPresenter(face, null);
  const at = (pose: number, scale: number) => {
    const item = p.layout({ pose, views: p.shown(pose), scale, dpr: 1 }).items[0];
    if (!item) throw new Error("not laid out");
    return item;
  };

  it("is a bar phone closed, built round its cover's display, and another machine open", () => {
    const [open, closed] = [genericLayout(face, OPEN, 1, 1), genericLayout(face, CLOSED, 2, 1)];
    expect([isWide(open.keys), isWide(closed.keys)]).toEqual([true, false]);
    expect([open.screen.w, open.screen.h]).toEqual([640, 200]);
    expect([closed.screen.w, closed.screen.h]).toEqual([260, 260]);
    expect(closed.body.h).toBeGreaterThan(closed.body.w);
    expect(open.body.w).toBeGreaterThan(open.body.h);
    const names = (d: DrawnLayout) => d.keys.map((k) => face.names[k.key]);
    expect(names(closed)).toHaveLength(22);
    expect(names(closed).some((n) => n?.startsWith("kb-"))).toBe(false);
    expect(names(open).every((n) => n?.startsWith("kb-") === true || n?.startsWith("cba") === true)).toBe(true);
  });

  it("shows in each pose the display seen in it", () => {
    expect(p.shown(OPEN)).toEqual(["open-front"]);
    expect(at(OPEN, 1).screens.map((s) => s.display)).toEqual([0]);
    expect(at(CLOSED, 2).screens.map((s) => s.display)).toEqual([1]);
  });
});

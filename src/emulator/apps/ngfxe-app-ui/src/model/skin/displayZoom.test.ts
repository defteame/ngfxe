// SPDX-License-Identifier: MPL-2.0
// A close up's display larger and smaller than at Fit (`./displayZoom.ts`): the frame it grows in, where it lies there,
// and what stays in place as its size changes. That every phone's frame is clear of its keys is `./closeUp.test.ts`'s.

import { describe, expect, it } from "vitest";

import {
  displayIn,
  displayRoom,
  displaySeen,
  heldAt,
  middleAfter,
  middleHeld,
  middleOf,
  scrollTo,
  stillMiddle,
  within,
} from "./displayZoom";
import type { Box } from "./scene";

const box = (x: number, y: number, w: number, h: number): Box => ({ x, y, w, h });
const stage = { w: 400, h: 800, ends: [2, 2], foot: 0, corner: null, gap: 4 } as const;

describe("the frame of a display", () => {
  it("is all the room between its keys, the stage's edges and what is not its own", () => {
    const display = box(2, 300, 396, 124);
    const keys = [box(2, 600, 100, 80), box(200, 640, 100, 80)];
    // up to the stage's top, down to the higher of the keys
    expect(displayRoom(display, keys, stage)).toEqual(box(2, 2, 396, 594));
    expect(displayRoom(display, [], { ...stage, foot: 20 })).toEqual(box(2, 2, 396, 778));
    expect(displayRoom(display, keys, { ...stage, corner: box(380, 0, 20, 44) })).toEqual(box(2, 48, 396, 548));
    // a corner that is none
    expect(displayRoom(display, keys, { ...stage, corner: box(400, 0, 0, 44) })).toEqual(box(2, 2, 396, 594));
  });

  it("goes the way first that leaves it the larger, and never gives up the display's own place", () => {
    const display = box(150, 100, 100, 50);
    // a key above the left end of the room beside it: across first it would be under that key
    const keys = [box(0, 0, 100, 40)];
    expect(displayRoom(display, keys, stage)).toEqual(box(2, 44, 396, 754));
    // keys that touch it, and one beside it nearer than the gap
    expect(displayRoom(display, [box(250, 100, 50, 50), box(98, 0, 50, 800)], stage)).toEqual(box(150, 2, 100, 796));
  });
});

it.each([
  ["", { x: 0, y: 0 }],
  [", and its stage", { x: 0.13, y: -0.1 }],
] as const)("begins and ends at whole device pixels at every size but Fit, wherever its frame does%s", (_, from) => {
  const dpr = 2.625;
  const whole = (v: number) => Math.abs(v * dpr - Math.round(v * dpr)) < 1e-6;
  const display = box(5.1, 300.3, 1040 / dpr, 325 / dpr);
  const frame = displayRoom(display, [box(4, 601, 100, 80)], stage);
  expect(whole(frame.y + frame.h)).toBe(false);
  for (const times of [0.5, 0.9, 1.23, 2.7]) {
    const size = { w: Math.round(1040 * times) / dpr, h: Math.round(325 * times) / dpr };
    const on = displayIn(frame, display, size, 0, dpr, from);
    // the first look, somewhere else, and both ends
    for (const held of [
      middleOf(on),
      { u: 0.317, v: 0.4, x: 101.3, y: 77.7 },
      { u: 0, v: 0, x: 9, y: 9 },
      { u: 1, v: 1, x: 1, y: 1 },
    ]) {
      const { whole: at, seen } = displaySeen(on, scrollTo(on, held));
      const [x, y] = [from.x + at.x, from.y + at.y];
      expect([x, y, x + at.w, y + at.h].map(whole), `${String(times)}: ${JSON.stringify(at)}`).toEqual([
        true,
        true,
        true,
        true,
      ]);
      // all the frame shows it, but for a part of a pixel at its edges
      if (on.larger.x) expect(frame.w - seen.w).toBeLessThan(2 / dpr);
    }
  }
  // at Fit it is where it was
  const same = displayIn(frame, display, { w: display.w, h: display.h }, 0, dpr, from);
  expect(displaySeen(same, scrollTo(same, middleOf(same))).whole.x).toBeCloseTo(display.x, 9);
});

describe("a display in its frame", () => {
  const frame = box(10, 20, 300, 200);
  const fit = box(60, 90, 200, 100);

  it("lies about its place at Fit, inside the frame, as far as it is smaller", () => {
    const at = (w: number, h: number) => displayIn(frame, fit, { w, h }, 8, 1).at;
    expect(at(200, 100)).toEqual(box(50, 70, 200, 100));
    expect(at(100, 50)).toEqual(box(100, 95, 100, 50));
    // as large as this it would go past the frame's foot
    expect(at(280, 180)).toEqual(box(10, 20, 280, 180));
    const same = displayIn(frame, fit, { w: 200, h: 100 }, 8, 1);
    expect(displaySeen(same, scrollTo(same, middleOf(same)))).toEqual({ whole: fit, seen: fit });
    expect([same.content, same.larger]).toEqual([
      { w: 300, h: 200 },
      { x: false, y: false },
    ]);
  });

  it("is scrolled over as far as it is larger, first with its middle in the frame's", () => {
    const on = displayIn(frame, fit, { w: 400, h: 150 }, 0, 1);
    expect([on.larger, on.at]).toEqual([{ x: true, y: false }, box(0, 45, 400, 150)]);
    expect(scrollTo(on, middleOf(on))).toEqual({ x: 50, y: 0 });
    expect(displaySeen(on, { x: 50, y: 0 })).toEqual({ whole: box(-40, 65, 400, 150), seen: box(10, 65, 300, 150) });
  });

  it("gives a scroll bar its room, which may make it larger the other way as well", () => {
    const on = displayIn(frame, fit, { w: 400, h: 190 }, 8, 1);
    expect([on.view, on.larger, on.at.y]).toEqual([{ w: 300, h: 192 }, { x: true, y: false }, 2]);
    const both = displayIn(frame, fit, { w: 400, h: 196 }, 8, 1);
    expect([both.view, both.larger]).toEqual([
      { w: 292, h: 192 },
      { x: true, y: true },
    ]);
  });

  it("keeps in the frame's middle what was there, and between two fingers what they held", () => {
    const small = displayIn(frame, fit, { w: 400, h: 200 }, 0, 1);
    const large = displayIn(frame, fit, { w: 800, h: 400 }, 0, 1);
    const middle = middleHeld(small, { x: 100, y: 0 });
    expect(middle).toEqual({ u: 250 / 400, v: 0.5, x: 150, y: 100 });
    expect(scrollTo(large, middle)).toEqual({ x: 350, y: 100 });
    // the place 30 over from the frame's left, taken to 80 over
    const held = heldAt(small, { x: 100, y: 0 }, { x: 30, y: 40 });
    const to = scrollTo(large, { ...held, x: 80, y: 60 });
    expect(heldAt(large, to, { x: 80, y: 60 })).toMatchObject({ u: held.u, v: held.v });
    // as near as there is display
    expect(scrollTo(large, { u: 0, v: 1, x: 100, y: 0 })).toEqual({ x: 0, y: 200 });
  });

  it("keeps it there as the frame changes its own size, a bar gone and come back", () => {
    const [tall, low] = [420, 400].map((h) => displayIn(box(0, 0, 300, h), fit, { w: 400, h: 410 }, 0, 1));
    if (tall === undefined || low === undefined) throw new Error("no frame");
    const middle = middleHeld(tall, { x: 100, y: 0 });
    expect(scrollTo(low, stillMiddle(low, middle))).toEqual({ x: 100, y: 5 });
  });

  it("loses nothing of it to a browser that scrolls by whole pixels, and takes what a finger scrolled to", () => {
    const on = displayIn(frame, fit, { w: 400, h: 410 }, 0, 3);
    const held = { u: 0.5, v: 0.52, x: 150, y: 100 };
    const to = scrollTo(on, held);
    expect(to.y).toBeCloseTo(113 + 1 / 3);
    expect(middleAfter(on, { x: 50, y: 113 }, held)).toEqual(held);
    expect(middleAfter(on, { x: 50, y: 114.5 }, held)).toEqual(middleHeld(on, { x: 50, y: 114.5 }));
    expect(middleAfter(on, { x: 50, y: 113 }, null)).toEqual(middleHeld(on, { x: 50, y: 113 }));
    // a way that all of it is seen again, its own middle
    expect(middleAfter(displayIn(frame, fit, { w: 280, h: 410 }, 0, 3), { x: 0, y: 113 }, { ...held, u: 0.2 }).u).toBe(
      0.5,
    );
  });

  it("has no part in common with a box beside it", () => {
    expect(within(box(0, 0, 10, 10), box(10, 0, 5, 5))).toBeNull();
    expect(within(box(0, 0, 10, 10), box(8, 6, 50, 50))).toEqual(box(8, 6, 2, 4));
  });
});

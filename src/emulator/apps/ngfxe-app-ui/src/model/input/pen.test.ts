// SPDX-License-Identifier: MPL-2.0
// The pen on a display that takes touch: the pixel under it however the display lies, one pointer at a time, each move at
// once, a lift where it is; a finger's first small moves are not told, so a tap that wandered stays where it was.
// And a finger that aims first.

import { describe, expect, it, vi } from "vitest";

import type { FaceDisplay } from "../../core/types";
import { PHONE, type Scene, type SceneItem, type ScreenPlace } from "../skin/scene";
import { type Moment, PRESS_AFTER_MS } from "./aim";
import { Pen, penAt, type PenPlace, pixelAt, SECOND_MS, STILL } from "./pen";

const screen = (over: Partial<ScreenPlace> = {}): ScreenPlace => ({
  display: 0,
  box: { x: 100, y: 50, w: 320, h: 160 },
  centre: [260, 130],
  exact: null,
  rotate: 0,
  ...over,
});
const wide = { w: 640, h: 320 };

describe("the pixel under the pen", () => {
  const at = (s: ScreenPlace, size: { w: number; h: number }, x: number, y: number) => {
    const p = pixelAt(s, size, x, y);
    return [p.x, p.y];
  };

  it("is the display's own, the nearest where the pen is beside it", () => {
    const s = screen();
    expect(at(s, wide, 100, 50)).toEqual([0, 0]);
    expect(at(s, wide, 260, 130)).toEqual([320, 160]);
    expect(at(s, wide, 419.9, 209.9)).toEqual([639, 319]);
    expect(at(s, wide, -500, 130)).toEqual([0, 160]);
    expect(at(s, wide, 9000, 9000)).toEqual([639, 319]);
  });

  it("is that of the whole display where a part of it is seen, and none past that part", () => {
    // twice as large as its frame, scrolled to its right end
    const s = screen({ box: { x: 100, y: 50, w: 320, h: 160 }, whole: { x: -220, y: -30, w: 640, h: 320 } });
    expect(at(s, wide, 100, 50)).toEqual([320, 80]);
    expect(at(s, wide, 419.9, 130)).toEqual([639, 160]);
    expect(at(s, wide, 0, 0)).toEqual([320, 80]);
    expect(at(s, wide, 9000, 9000)).toEqual([639, 240]);
  });

  it("is read back from a display that lies turned", () => {
    // a display of 640 x 320 on its side in a box of 160 x 320: near its picture's top left corner, then its bottom right
    const box = { x: 0, y: 0, w: 160, h: 320 };
    const corners = (rotate: number, a: [number, number], b: [number, number]) => [
      at(screen({ box, rotate }), wide, ...a),
      at(screen({ box, rotate }), wide, ...b),
    ];
    const ends = [
      [0, 0],
      [639, 319],
    ];
    expect(corners(90, [159.9, 0], [0, 319.9])).toEqual(ends);
    expect(corners(270, [0, 319.9], [159.9, 0])).toEqual(ends);
    expect(corners(180, [159.9, 319.9], [0, 0])).toEqual(ends);
  });
});

describe("where a pointer meets a display that takes touch", () => {
  const item = (device: string, screens: ScreenPlace[]) => ({ device, screens }) as unknown as SceneItem;
  const scene: Pick<Scene, "items"> = {
    items: [
      item("other", [screen()]),
      item(PHONE, [screen(), screen({ display: 1, box: { x: 500, y: 50, w: 130, h: 130 } })]),
    ],
  };
  const displays: FaceDisplay[] = [
    { id: "main", ...wide, touch: true },
    { id: "cover", w: 130, h: 130 },
  ];

  it("is that display's pixel, and none beside it or on a display that takes none", () => {
    expect(penAt(scene, displays, 260, 130)).toEqual({ display: 0, x: 320, y: 160 });
    expect(penAt(scene, displays, 99, 130)).toBeNull();
    expect(penAt(scene, displays, 520, 60)).toBeNull();
    expect(penAt(scene, [{ id: "main", ...wide }], 260, 130)).toBeNull();
  });

  it("stays on the display the pen came down on", () => {
    expect(penAt(scene, displays, 520, 130, 0)).toEqual({ display: 0, x: 639, y: 160 });
    expect(penAt(scene, displays, 520, 60, 1)).toBeNull();
  });
});

describe("the pen", () => {
  const place = (x: number, y = 0): PenPlace => ({ display: 0, x, y });
  const at = (x: number, ms: number, y = 0): Moment => ({ x, y, ms });
  /** A pen, and the time over in which a second finger may come. */
  const made = () => {
    const told: [number, boolean][] = [];
    let due: (() => void) | null = null;
    const pen = new Pen(
      (at, down) => {
        told.push([at.x, down]);
      },
      {
        set: (f, ms) => {
          expect(ms).toBe(SECOND_MS);
          due = f;
          return 1;
        },
        clear: () => {
          due = null;
        },
      },
    );
    return { pen, told, alone: () => due?.() };
  };

  it("comes down and moves at once, says a place once, and lifts where it is", () => {
    const { pen, told } = made();
    expect(pen.display).toBeNull();
    pen.put(7, place(10));
    expect([pen.display, pen.is(7), pen.is(8)]).toEqual([0, true, false]);
    pen.move(place(11), at(11, 1));
    pen.move(place(11), at(11, 1));
    pen.move(place(12), at(12, 2));
    expect(told).toEqual([
      [10, true],
      [11, true],
      [12, true],
    ]);
    pen.up(place(12), at(12, 3));
    expect(told.slice(3)).toEqual([[12, false]]);
    expect([pen.display, pen.is(7)]).toEqual([null, false]);
    pen.lift();
    pen.move(place(30), at(30, 4));
    expect(told).toHaveLength(4);
  });

  it("is one pointer until it lifts; one whose lift was not seen lifts as it comes down again", () => {
    const { pen, told } = made();
    pen.put(1, place(10));
    pen.put(2, place(50));
    expect(told).toEqual([[10, true]]);
    pen.put(1, place(30));
    expect(told.slice(1)).toEqual([
      [10, false],
      [30, true],
    ]);
  });

  // a display shown at half its size: two of its pixels a CSS pixel
  const { px, ms } = STILL;

  it("a finger's tap that wandered lifts where it came down, however long it stayed", () => {
    const { pen, told } = made();
    for (const long of [ms / 2, 10 * ms]) {
      pen.put(1, place(100), at(50, 1000));
      pen.move(place(100 + px), at(50 + px / 2, 1000 + ms / 4));
      pen.up(place(100 + 2 * px), at(50 + px, 1000 + long));
      expect(told.splice(0)).toEqual([
        [100, true],
        [100, false],
      ]);
    }
  });

  it("a finger's stroke goes on to where the finger is, once it has left the first place or its time is over", () => {
    const { pen, told, alone } = made();
    const waits = () => {
      pen.put(1, place(100), at(50, 0));
      pen.move(place(104), at(52, 10));
      pen.move(place(108), at(54, 20));
      alone();
      expect(told.splice(0)).toEqual([[100, true]]);
    };
    waits();
    pen.move(place(114), at(50 + px + 1, 30));
    pen.move(place(112), at(56, 40));
    expect(told.splice(0)).toEqual([
      [114, true],
      [112, true],
    ]);
    pen.lift();
    expect(told.splice(0)).toEqual([[112, false]]);
    waits();
    pen.move(place(110), at(55, ms));
    expect(told.splice(0)).toEqual([[110, true]]);
    pen.lift();
    told.length = 0;
    // so short that it is over with its first move
    waits();
    pen.up(place(120), at(60, 30));
    expect(told.splice(0)).toEqual([
      [120, true],
      [120, false],
    ]);
  });

  it("a finger is down for the phone once no second one came, or as it goes on or lifts before; one of two never is", () => {
    const { pen, told, alone } = made();
    pen.put(1, place(100), at(50, 0));
    expect([told.length, pen.display, pen.byFinger]).toEqual([0, 0, true]);
    alone();
    alone();
    expect(told.splice(0)).toEqual([[100, true]]);
    pen.up(place(100), at(50, 300));
    expect(told.splice(0)).toEqual([[100, false]]);
    // on its way, then lifted by the second finger
    pen.put(1, place(100), at(50, 0));
    pen.move(place(130), at(65, 20));
    pen.lift();
    expect(told.splice(0)).toEqual([
      [100, true],
      [130, true],
      [130, false],
    ]);
    pen.put(1, place(100), at(50, 0));
    pen.up(place(100), at(50, 40));
    expect(told.splice(0)).toEqual([
      [100, true],
      [100, false],
    ]);
    // the second finger, before anything was told
    pen.put(1, place(100), at(50, 0));
    pen.lift();
    alone();
    expect([told, pen.display, pen.byFinger]).toEqual([[], null, false]);
    // the mouse is down at once
    pen.put(1, place(100));
    expect([told, pen.byFinger]).toEqual([[[100, true]], false]);
  });

  it("a finger taken away before its moves are told lifts where it came down", () => {
    const { pen, told, alone } = made();
    pen.put(1, place(100), at(50, 0));
    pen.move(place(104), at(52, 10));
    alone();
    pen.lift();
    pen.put(2, place(200), at(100, 20));
    alone();
    expect(told).toEqual([
      [100, true],
      [100, false],
      [200, true],
    ]);
  });

  describe("aiming", () => {
    const aiming = () => {
      const told: [number, boolean][] = [];
      let due: (() => void) | null = null;
      let set = 0;
      const pen = new Pen(
        (to, down) => {
          told.push([to.x, down]);
        },
        {
          set: (f, long) => {
            expect(long).toBe(PRESS_AFTER_MS);
            due = f;
            return ++set;
          },
          clear: () => {
            due = null;
          },
        },
      );
      const pressed = vi.fn();
      const tips: (string | null)[] = [];
      pen.onTip(() => {
        const tip = pen.tip();
        tips.push(tip && `${String(tip.at.x)}${tip.down ? " down" : ""}`);
      });
      pen.aim(3, place(100), at(50, 0), pressed);
      expect([pen.display, pen.is(3), told]).toEqual([0, true, []]);
      const rested = () => {
        due?.();
      };
      return { pen, told, tips, pressed, rested, waits: () => [set, due !== null] };
    };

    it("tells the phone nothing until the finger lifts: a tap where it was before it rolled off", () => {
      const { pen, told, tips, waits } = aiming();
      pen.move(place(160), at(80, 100));
      pen.move(place(200), at(100, 200));
      // the third wait: it left the place it rested on twice
      expect([told, waits()]).toEqual([[], [3, true]]);
      pen.move(place(204), at(102, 330));
      pen.up(place(208), at(104, 340));
      expect(told).toEqual([
        [200, true],
        [200, false],
      ]);
      expect(tips).toEqual(["100", "160", "200", "204", null]);
      expect([pen.display, waits()[1]]).toEqual([null, false]);
    });

    it("lifts at its last place while still on its way, and at its first in a quick tap", () => {
      const way = aiming();
      way.pen.move(place(160), at(80, 100));
      way.pen.up(place(200), at(100, 150));
      expect(way.told[0]).toEqual([200, true]);
      const tap = aiming();
      tap.pen.up(place(104), at(52, 60));
      expect(tap.told).toEqual([
        [100, true],
        [100, false],
      ]);
    });

    it("presses where the finger rests, and draws from there with no move held back", () => {
      const { pen, told, tips, pressed, rested } = aiming();
      pen.move(place(140), at(70, 50));
      pen.move(place(144), at(72, 300));
      rested();
      expect([told, pressed.mock.calls.length]).toEqual([[[144, true]], 1]);
      pen.move(place(146), at(73, 460));
      pen.up(place(150), at(75, 470));
      expect(told.slice(1)).toEqual([
        [146, true],
        [150, true],
        [150, false],
      ]);
      expect(tips).toEqual(["100", "140", "144", "144 down", "146 down", "150 down", null]);
    });

    it("touches nothing where the finger is taken away", () => {
      const { pen, told, tips, waits } = aiming();
      pen.lift();
      expect([told, tips, waits()[1], pen.is(3)]).toEqual([[], ["100", null], false, false]);
    });
  });
});

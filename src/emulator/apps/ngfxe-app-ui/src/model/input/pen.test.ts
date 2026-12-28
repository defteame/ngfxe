// SPDX-License-Identifier: MPL-2.0
// The pen on a display that takes touch: the pixel under it however the display lies, one pointer at a time, one move a
// frame, a lift where it is.

import { describe, expect, it } from "vitest";

import type { FaceDisplay } from "../../core/types";
import { PHONE, type Scene, type SceneItem, type ScreenPlace } from "../skin/scene";
import { Pen, penAt, type PenPlace, pixelAt } from "./pen";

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
  const made = () => {
    const told: [number, boolean][] = [];
    const asked = new Map<number, () => void>();
    let n = 0;
    const pen = new Pen(
      (at, down) => {
        told.push([at.x, down]);
      },
      {
        ask: (run) => {
          asked.set(++n, run);
          return n;
        },
        drop: (id) => {
          asked.delete(id);
        },
      },
    );
    const frame = () => {
      const now = [...asked.values()];
      asked.clear();
      for (const run of now) run();
    };
    return { pen, told, frame };
  };

  it("comes down at once, moves once a frame to the last place, and lifts where it is", () => {
    const { pen, told, frame } = made();
    expect(pen.display).toBeNull();
    pen.put(7, place(10));
    expect([pen.display, pen.is(7), pen.is(8)]).toEqual([0, true, false]);
    pen.move(place(11));
    pen.move(place(12));
    expect(told).toEqual([[10, true]]);
    frame();
    frame();
    expect(told).toEqual([
      [10, true],
      [12, true],
    ]);
    // lifted before the next frame: its last place goes with the lift, and no move after it
    pen.move(place(20));
    pen.lift();
    frame();
    expect(told.slice(2)).toEqual([[20, false]]);
    expect([pen.display, pen.is(7)]).toEqual([null, false]);
    pen.lift();
    pen.move(place(30));
    frame();
    expect(told).toHaveLength(3);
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
});

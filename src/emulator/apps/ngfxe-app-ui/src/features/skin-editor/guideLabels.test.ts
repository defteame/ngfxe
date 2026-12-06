// SPDX-License-Identifier: MPL-2.0
// A snap guide's label: at its line's middle where no mark is under it, else beside the line, above a level one first,
// the first place clear of every mark; the middle where none is. Several guides' labels never overlap.

import { describe, expect, it } from "vitest";

import { chipSpot, labelAt, labelBox, labelSize, labelsAt, type Box } from "./guideLabels";

describe("a guide's label", () => {
  it("stands at its line's middle where no mark lies under it", () => {
    expect(labelAt([100, 200], [140, 200], "5.6 px", [[300, 300]])).toEqual([120, 200]);
  });

  it("stands beside its line, above a level one first, where a mark lies at its middle", () => {
    const words = "5.6 px · 0.6 mm";
    const [, h] = labelSize(words);
    // a box's corner marks at the gap's two ends, just under the line's middle
    const at = labelAt([100, 200], [140, 200], words, [
      [118, 204],
      [122, 204],
    ]);
    expect(at[0]).toBe(120);
    expect(at[1]).toBeCloseTo(200 - (h + 4), 9);
    // marks above too: below it
    const below = labelAt([100, 200], [140, 200], words, [
      [120, 204],
      [120, 200 - (h + 4)],
    ]);
    expect(below[1]).toBeCloseTo(200 + (h + 4), 9);
  });

  it("steps aside by its own width beside an upright line", () => {
    const words = "12 px";
    const [w] = labelSize(words);
    const at = labelAt([50, 100], [50, 160], words, [[50, 130]]);
    expect(at[1]).toBe(130);
    expect(Math.abs(at[0] - 50)).toBeCloseTo(w + 4, 9);
  });

  it("stays whole inside the canvas, never cut by its edge", () => {
    const words = "5.6 px · 0.6 mm";
    const [w, h] = labelSize(words);
    // a guide along the canvas's right edge, near its top
    const at = labelAt([795, 2], [795, 40], words, [], [800, 600]);
    expect(at[0] + w / 2).toBeLessThanOrEqual(800 - 4);
    expect(at[1] - h / 2).toBeGreaterThanOrEqual(4);
  });

  it("keeps the middle where no place is clear", () => {
    const marks: [number, number][] = [];
    for (let y = 0; y <= 400; y += 10) marks.push([120, y]);
    expect(labelAt([100, 200], [140, 200], "1 px", marks)).toEqual([120, 200]);
  });
});

/** Whether two boxes overlap. */
const overlap = (a: Box, b: Box) =>
  Math.min(a[0] + a[2], b[0] + b[2]) > Math.max(a[0], b[0]) &&
  Math.min(a[1] + a[3], b[1] + b[3]) > Math.max(a[1], b[1]);

describe("several guides' labels", () => {
  it("never stand over each other: two gaps a few pixels apart get two places", () => {
    // two level gaps 6 px apart, as a key's two guides at 820
    const guides = [
      { from: [100, 200] as const, to: [160, 200] as const, words: "19.5 mm" },
      { from: [100, 206] as const, to: [150, 206] as const, words: "18.0 mm" },
    ];
    const [a, b] = labelsAt(guides, [], [], [800, 600]);
    expect(a).not.toBeNull();
    expect(b).not.toBeNull();
    if (a == null || b == null) return;
    expect(overlap(labelBox(a, guides[0]?.words ?? ""), labelBox(b, guides[1]?.words ?? ""))).toBe(false);
  });

  it("keep clear of a box (the loupe), and drop the shorter guide's label where no place is clear", () => {
    const words = "5 px";
    const [w, h] = labelSize(words);
    // the loupe over the first guide's middle and both sides of it
    const disc: Box = [100 - w, 200 - 3 * h, 2 * w + 60, 6 * h];
    const [at] = labelsAt([{ from: [80, 200], to: [120, 200], words }], [], [disc]);
    expect(at).toBeNull();
    // a long guide and a short one at the same spot, every other place taken: the long one's label stands
    const marks: [number, number][] = [];
    for (let y = 0; y <= 400; y += 10) if (Math.abs(y - 300) > 2) marks.push([300, y]);
    const [long, short] = labelsAt(
      [
        { from: [200, 300], to: [400, 300], words },
        { from: [290, 300], to: [310, 300], words },
      ],
      marks,
      [],
    );
    expect(long).toEqual([300, 300]);
    expect(short).toBeNull();
  });
});

describe("a chip's spot", () => {
  const room: Box = [60, 50, 700, 500];

  it("takes the first spot whole in the room, clear of the marks and the chips placed", () => {
    const [w, h] = labelSize("⇔");
    const first = chipSpot([{ at: [200, 200], place: "above-start" }], "⇔", [], [], room);
    expect(first?.box).toEqual([200, 200 - h, w, h]);
    // a mark at the first spot: the second
    const second = chipSpot(
      [
        { at: [200, 200], place: "above-start" },
        { at: [190, 200], place: "above-end" },
      ],
      "⇔",
      [[205, 195]],
      [],
      room,
    );
    expect(second?.place).toBe("above-end");
    expect(second?.box[0]).toBeCloseTo(190 - w, 9);
    // a chip already there: the second
    expect(
      chipSpot(
        [
          { at: [200, 200], place: "above-start" },
          { at: [200, 300], place: "below-start" },
        ],
        "⇔",
        [],
        [[195, 180, 40, 30]],
        room,
      )?.at,
    ).toEqual([200, 300]);
  });

  it("is left out where no spot is whole in the room (under a bar, past the canvas's edge)", () => {
    expect(chipSpot([{ at: [200, 40], place: "below-start" }], "Axis · set by hand · 0.00°", [], [], room)).toBeNull();
    expect(chipSpot([{ at: [750, 200], place: "below-start" }], "Axis · set by hand · 0.00°", [], [], room)).toBeNull();
  });
});

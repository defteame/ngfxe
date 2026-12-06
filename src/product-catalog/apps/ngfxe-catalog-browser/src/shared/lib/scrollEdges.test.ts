// SPDX-License-Identifier: MPL-2.0
// A box scrolled across: more before it once scrolled, more past it until its end, its scrollbars' room.

import { describe, expect, it } from "vitest";

import { edgesOf } from "./scrollEdges.ts";

const box = { scrollWidth: 1200, clientWidth: 800, clientHeight: 600, offsetWidth: 815, offsetHeight: 615 };

describe("a box's scroll edges", () => {
  it("say what is cut at each side, and the scrollbars' room", () => {
    expect(edgesOf({ ...box, scrollLeft: 0 })).toEqual({ start: false, end: true, bar: { right: 15, bottom: 15 } });
    expect(edgesOf({ ...box, scrollLeft: 200 })).toMatchObject({ start: true, end: true });
    expect(edgesOf({ ...box, scrollLeft: 400 })).toMatchObject({ start: true, end: false });
    // a table that fits: nothing cut
    expect(edgesOf({ ...box, scrollWidth: 800, scrollLeft: 0 })).toMatchObject({ start: false, end: false });
  });
});

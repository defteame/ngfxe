// SPDX-License-Identifier: MPL-2.0
// What floats on the stage, as measured: the largest kept of each, each side apart, per profile; nothing kept of what
// has no size.

import { afterEach, describe, expect, it } from "vitest";

import { floaterSize, forgetFloaters, keepAtLeast, noteFloater, STAGE_CLEAR, stageKeep } from "./occluders";

afterEach(() => {
  forgetFloaters();
});

describe("what floats, measured", () => {
  it("keeps the largest of each, each side apart, per density and pointer", () => {
    noteFloater("comfortable-coarse", "aside", { w: 200, h: 140 });
    noteFloater("comfortable-coarse", "aside", { w: 180, h: 150 });
    expect(floaterSize("comfortable-coarse", "aside")).toEqual({ w: 200, h: 150 });
    expect(floaterSize("compact-fine", "aside")).toBeNull();
    // drawn with no size (not laid out): nothing kept
    noteFloater("compact-fine", "handle", { w: 0, h: 0 });
    expect(floaterSize("compact-fine", "handle")).toBeNull();
  });
});

describe("what the phone keeps from the stage's edges", () => {
  it("keeps clear of the bars and the menu from 1024 px windows, of nothing else", () => {
    const beside = { top: STAGE_CLEAR, right: 0, bottom: STAGE_CLEAR, left: STAGE_CLEAR };
    const none = { top: 0, right: 0, bottom: 0, left: 0 };
    expect(stageKeep("desktop", "dock", false)).toEqual(beside);
    expect(stageKeep("tablet", "dock", false)).toEqual(beside);
    // the immersive view, a narrower window's rail or sheet, a phone's window: the edges alone
    expect(stageKeep("desktop", "dock", true)).toEqual(none);
    expect(stageKeep("tablet", "rail", false)).toEqual(none);
    expect(stageKeep("desktop", "sheet", false)).toEqual(none);
    expect(stageKeep("phone", "sheet", false)).toEqual(none);
    // at least so much from every edge, more where a bar or the menu stands
    expect(keepAtLeast(none, 8)).toEqual({ top: 8, right: 8, bottom: 8, left: 8 });
    expect(keepAtLeast(beside, 8)).toEqual({ ...beside, right: 8 });
  });
});

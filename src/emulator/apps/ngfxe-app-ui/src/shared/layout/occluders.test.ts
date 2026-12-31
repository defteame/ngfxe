// SPDX-License-Identifier: MPL-2.0
// What floats on the stage, as measured: the last of each kept, per profile; nothing kept of what has no size.

import { renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { deliver, Watcher, watchResizes } from "../../test/resize";
import {
  betweenClear,
  forgetTab,
  keepAtLeast,
  LEAST_CLEAR,
  noteTab,
  overStage,
  STAGE_CLEAR,
  stageKeep,
  tabSize,
  useMeasureTab,
} from "./occluders";

afterEach(() => {
  forgetTab();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

describe("the hidden bars' tab, measured", () => {
  it("keeps the last of it, per density, pointer and place", () => {
    noteTab("comfortable-coarse", { w: 44, h: 24 });
    // along the side: as slim the other way
    noteTab("comfortable-coarse", { w: 24, h: 44 });
    expect(tabSize("comfortable-coarse")).toEqual({ w: 24, h: 44 });
    // drawn with no size (not laid out): nothing kept
    noteTab("compact-fine", { w: 0, h: 0 });
    expect(tabSize("compact-fine")).toBeNull();
  });

  it("is measured again as its padding or the stage under it changes, whichever stage that is", () => {
    watchResizes();
    const placed = (parent: Element, name: string, box: () => DOMRect) => {
      const e = parent.appendChild(document.createElement("div"));
      e.setAttribute(name, "");
      e.getBoundingClientRect = box;
      return e;
    };
    const page = document.body.appendChild(document.createElement("div"));
    page.dataset.slot = "app-frame";
    let [head, wide] = [53, 700];
    const stage = placed(page, "data-stage-area", () => new DOMRect(0, 0, wide, 260));
    // its end is the safe area's, as padding: its content is as high all the while
    const tab = placed(page, "data-tab", () => new DOMRect(781, 0, 24, head + 37));
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
    renderHook(() => {
      useMeasureTab({ current: tab }, "p", true, overStage);
    });
    expect(tabSize("p")).toEqual({ w: 0, h: 90 });
    const [watch] = Watcher.all;
    // watched from the next frame: not within a delivery that it may be drawn in
    expect(watch?.els.size).toBe(0);
    for (const f of frames) f(0);
    expect([watch?.els.get(tab), watch?.els.has(stage)]).toEqual(["border-box", true]);
    wide = 805;
    deliver();
    expect(tabSize("p")).toEqual({ w: 24, h: 90 });
    head = 14;
    deliver();
    expect(tabSize("p")).toEqual({ w: 24, h: 51 });
    // shown another way the phone has another stage
    stage.remove();
    const next = placed(page, "data-stage-area", () => new DOMRect(0, 0, 793, 368));
    deliver();
    expect([watch?.els.has(stage), watch?.els.has(next), tabSize("p")]).toEqual([false, true, { w: 12, h: 51 }]);
  });
});

describe("what the phone keeps from the stage's edges", () => {
  it("keeps clear of the bars and the menu from 1024 px windows, of nothing else", () => {
    const beside = { top: STAGE_CLEAR, right: 0, bottom: STAGE_CLEAR, left: STAGE_CLEAR };
    const none = { top: 0, right: 0, bottom: 0, left: 0 };
    expect(stageKeep("desktop", "dock", false)).toEqual(beside);
    expect(stageKeep("tablet", "dock", false)).toEqual(beside);
    // full screen, a narrower window's rail or sheet, a phone's window: the edges alone
    expect(stageKeep("desktop", "dock", true)).toEqual(none);
    expect(stageKeep("tablet", "rail", false)).toEqual(none);
    expect(stageKeep("desktop", "sheet", false)).toEqual(none);
    expect(stageKeep("phone", "sheet", false)).toEqual(none);
    // at least so much from every edge, more where a bar or the menu stands
    expect(keepAtLeast(none, 8)).toEqual({ top: 8, right: 8, bottom: 8, left: 8 });
    expect(keepAtLeast(beside, 8)).toEqual({ ...beside, right: 8 });
  });

  it("keeps a phone sized to its stage clear by 24, by less on a low stage", () => {
    expect(betweenClear(820)).toBe(24);
    expect(betweenClear(600)).toBe(24);
    expect(betweenClear(350)).toBe(14);
    // never less, however low the stage
    expect(betweenClear(200)).toBe(LEAST_CLEAR);
  });
});

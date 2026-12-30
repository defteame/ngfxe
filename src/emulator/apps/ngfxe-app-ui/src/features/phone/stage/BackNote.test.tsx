// SPDX-License-Identifier: MPL-2.0
// That the page started a phone again by itself (./BackNote.tsx): said once, where the window's bar says news, or beside
// a phone whose bar is a rail, for as long as any news; the phone keeps its room, and the sound's note comes after it.

import { act, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HELD_SAID_MS } from "../../../model/status/heldWords";
import { CAME_BACK, CAME_BACK_SHORT } from "../../../model/status/status";
import { BAR_KEY, NOTICE_MS } from "../../../store/store";
import { SHOWN_AS_KEY } from "../../../store/ui";
import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { page } from "../../../test/page";
import { besidePhone } from "./BackNote";

const words = () => document.querySelector<HTMLElement>('[data-hint="back"]');
const sound = () => document.querySelector<HTMLElement>('[data-hint="sound"]');
const meters = () => document.querySelectorAll("[data-status-line] [data-toast-band] button").length;
const room = () => document.querySelector<HTMLElement>("[data-phone-room]")?.getAttribute("style");

const comesBack = (h: Harness, text = CAME_BACK) => {
  act(() => {
    h.store.getState().showNotice({ text, error: false });
  });
};
const later = (ms: number) => {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
};

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

describe("a phone that the page started again", () => {
  it("is said in a phone's bar, over its meters, and the phone keeps its room", async () => {
    page(430, 751, true);
    const h = await runningPhone("phone:everyday");
    const [had, stood] = [meters(), room()];
    expect(had).toBeGreaterThan(0);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    comesBack(h);
    expect(words()?.textContent).toBe(CAME_BACK_SHORT);
    expect(words()?.closest("[data-toast-band]")).not.toBeNull();
    expect(document.querySelectorAll('[data-hint="back"]')).toHaveLength(1);
    expect(meters()).toBe(had);
    expect(room()).toBe(stood);
    expect(document.querySelector("[data-toast]")).toBeNull();
    later(NOTICE_MS);
    expect(words()).toBeNull();
    expect(meters()).toBe(had);
    expect(room()).toBe(stood);
  });

  it.each([
    ["in the bar", 430, 751, true],
    ["beside the phone", 805, 368, false],
  ])("is said in the same place without a reason where the page did not close: %s", async (_, w, h, bar) => {
    page(w, h, true);
    comesBack(await runningPhone("phone:everyday"), CAME_BACK_SHORT);
    expect(words()?.textContent).toBe(CAME_BACK_SHORT);
    expect(words()?.closest("[data-status-line]") != null).toBe(bar);
    expect(document.querySelector("[data-toast]")).toBeNull();
  });

  it("is said on a phone shown by its screen and keys in the bar too", async () => {
    page(430, 751, true);
    const h = await runningPhone("phone:wide", {
      mock: { tickMs: 20, skins: "wide" },
      kept: { [SHOWN_AS_KEY]: JSON.stringify({ "phone:wide": { front: "large" } }) },
    });
    expect(document.querySelector("[data-close-up]")).not.toBeNull();
    comesBack(h);
    expect(words()?.closest("[data-status-line]")).not.toBeNull();
  });

  it("is said beside the phone where its bar stands along the side", async () => {
    page(805, 368, true);
    const h = await runningPhone("phone:everyday");
    const [had, stood] = [meters(), room()];
    comesBack(h);
    expect(words()).toHaveTextContent(CAME_BACK);
    expect(words()?.closest("[data-status-line]")).toBeNull();
    expect(meters()).toBe(had);
    expect(room()).toBe(stood);
  });

  it("is said in a computer's status bar, not over the stage", async () => {
    page(1440, 900);
    const h = await runningPhone("phone:everyday");
    const stood = room();
    comesBack(h);
    expect(words()).toBeNull();
    expect(document.querySelector("[data-hint-words]")).toHaveTextContent(CAME_BACK);
    expect(room()).toBe(stood);
  });

  it("is not said beside the phone where the bar at the side is hidden", async () => {
    page(805, 368, true);
    const h = await runningPhone("phone:everyday", { kept: { [BAR_KEY]: "collapsed" } });
    comesBack(h);
    expect(words()).toBeNull();
  });

  it("is not said beside the phone where it has the whole screen", async () => {
    page(1440, 900);
    const h = await runningPhone("phone:everyday");
    act(() => {
      h.store.getState().setImmersive(true);
    });
    comesBack(h);
    expect(words()).toBeNull();
  });

  it("goes before the sound's note, which has its whole time after it", async () => {
    page(430, 751, true);
    const h = await runningPhone("phone:everyday");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    comesBack(h);
    act(() => {
      h.store.setState({ soundHeld: true });
    });
    expect(screen.queryByText("Tap anywhere for sound")).toBeNull();
    later(NOTICE_MS);
    expect(words()).toBeNull();
    expect(sound()).not.toBeNull();
    later(HELD_SAID_MS - 1);
    expect(sound()).not.toBeNull();
    later(1);
    expect(sound()).toBeNull();
  });
});

describe("the room beside a phone", () => {
  /** A phone 200 wide with what stands beside it, in the middle of its room. */
  const scene = { w: 200 };

  it("is at its left at the stage's foot, as wide as there is room, as far from the phone as from the edge", () => {
    expect(besidePhone(scene, { width: 760, height: 368 }, 12, 0)).toEqual({ x: 12, y: 252, w: 220, h: 104 });
    // 220 free, less the 12 at either side
    expect(besidePhone(scene, { width: 640, height: 368 }, 12, 0)).toEqual({ x: 12, y: 252, w: 180, h: 104 });
    // above what else is said at the foot
    expect(besidePhone(scene, { width: 760, height: 368 }, 12, 40)?.y).toBe(212);
  });

  it("is none where the phone has the width, or the stage no height", () => {
    expect(besidePhone(scene, { width: 520, height: 368 }, 12, 0)).toBeNull();
    expect(besidePhone(scene, { width: 760, height: 110 }, 12, 0)).toBeNull();
  });
});

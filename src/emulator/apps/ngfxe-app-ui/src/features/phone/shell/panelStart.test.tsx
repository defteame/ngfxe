// SPDX-License-Identifier: MPL-2.0
// The menu's panel as a phone starts: every built-in skin's phone beside it, and what a person has said.

import { act } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";
import { largePhones } from "../../../test/largePhones";
import { page } from "../../../test/page";
import { SUITE } from "../../../test/windows";
import { stageKeep } from "../../../shared/layout/occluders";
import { panelIsFree } from "./panelStart";

const [PANEL, RAIL, BARS] = [400, 48, 80];

type Skin = Pick<(typeof SUITE)[number], "p" | "face" | "title">;

/** The skins whose phones are smaller beside the panel, in a window. */
const smaller = (skins: readonly Skin[], width: number, height: number) =>
  skins
    .filter(({ p, face }) => {
      const room = (menu: number) => ({ width: width - menu, height: height - BARS, dpr: 1 });
      const options = { skin: p.skin?.id ?? "generic", views: p.shown(0) };
      const phone = { face, photo: p.kind !== "generic", options } as unknown as Parameters<typeof panelIsFree>[0];
      return !panelIsFree(phone, { beside: room(PANEL), without: room(RAIL) }, stageKeep("desktop", "dock", false));
    })
    .map((s) => s.title);

describe("the menu's panel as a phone starts", () => {
  it("is free beside every phone that is one upright piece, not beside a wide one that fills the stage", () => {
    const bars = SUITE.filter((s) => s.face.poses.length < 2);
    const wide = largePhones();
    for (const [width, height] of [
      [1024, 768],
      [1280, 800],
      [1440, 900],
      [1920, 1080],
    ] as const) {
      expect(smaller(bars, width, height), `${String(width)}x${String(height)}`).toEqual([]);
      if (width <= 1440) expect(smaller(wide, width, height)).toEqual(wide.map((s) => s.title));
    }
  });

  describe("on a page", () => {
    const root = document.documentElement;
    beforeEach(() => {
      root.style.setProperty("--chrome-panel", "400px");
      root.style.setProperty("--chrome-panel-wide", "440px");
      root.style.setProperty("--chrome-rail", "48px");
      page(1440, 900);
    });
    afterEach(() => {
      root.removeAttribute("style");
      vi.restoreAllMocks();
      page(1024, 768);
      vi.restoreAllMocks();
    });

    it("is expanded for a usual phone, and nothing is kept of it", async () => {
      const h = await runningPhone();
      expect(h.store.getState().menu.panelOpen).toBe(true);
      expect(h.deps.stored.get("ngfxe.menu")).toBeUndefined();
    });

    it("is its rail for a phone that is larger without it, then as the person leaves it", async () => {
      const h = await runningPhone("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
      const open = () => h.store.getState().menu.panelOpen;
      expect(open()).toBe(false);
      expect(h.deps.stored.get("ngfxe.menu")).toBeUndefined();
      act(() => {
        h.store.getState().setPanel(true);
      });
      await act(async () => {
        await h.store.getState().powerOn("phone:communicator");
      });
      expect(open()).toBe(true);
    });
  });
});

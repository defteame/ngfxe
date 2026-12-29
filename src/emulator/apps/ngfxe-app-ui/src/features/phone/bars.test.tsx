// SPDX-License-Identifier: MPL-2.0
// The phone's bar can be had back from every state of a phone's page: hidden by its toggle or by the full screen, back
// for a while, the page turned to either side, another phone's menu open, the view made again. Every state is followed by
// every other in one walk, and in each the one control in the bar's corner brings the bar and takes it away.

import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { askFrame, keepFrame, UPRIGHT } from "@ngfxe/ui-kit/frame";
import type { MockOptions } from "../../core/mock";
import { runningPhone } from "../../test/app";
import type { Harness } from "../../test/harness";
import { page, turnPage } from "../../test/page";
import { PEEK_MS, setImmersiveFrom } from "./immersive";

/** The keeping of the page's frame, for its end. */
let unkept: (() => void) | null = null;

afterEach(() => {
  vi.useRealTimers();
  cleanup();
  unkept?.();
  unkept = null;
  askFrame(UPRIGHT);
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

const bar = () => {
  const el = document.querySelector<HTMLElement>("footer[data-status-line]");
  if (el === null) throw new Error("no bar");
  return el;
};
/** The bar stands where it is seen and pressed. */
const there = () => bar().closest("[inert]") === null && bar().dataset.stowed === undefined;
/** The controls in the bar's corner a press can reach. */
const corner = () =>
  [...document.querySelectorAll<HTMLElement>("[data-bars-handle], [data-bar-toggle]")].filter(
    (e) => e.closest("[inert]") === null,
  );
const press = () => {
  const [only, ...more] = corner();
  if (only === undefined || more.length > 0) throw new Error(`${String(more.length + 1)} controls in the corner`);
  fireEvent.click(only);
};

/** Each of `n` things followed by each other and by itself, once: a walk of `n * n` steps. */
function everyPair(n: number): number[] {
  const walk: number[] = [];
  const next = Array.from({ length: n }, () => 0);
  const go = (from: number) => {
    while ((next[from] ?? n) < n) {
      const to = next[from] ?? 0;
      next[from] = to + 1;
      go(to);
      walk.push(to);
    }
  };
  go(0);
  return walk.reverse();
}

describe("the phone's bar", () => {
  const STEPS: Record<string, (h: Harness) => void> = {
    press: () => {
      press();
    },
    upright: () => {
      turnPage(393, 700, 0);
    },
    "top left": () => {
      turnPage(852, 335, 90);
    },
    "top right": () => {
      turnPage(852, 335, 270);
    },
    "full screen": (h) => {
      const on = document.querySelector("[data-immersive]") !== null;
      setImmersiveFrom(h.store.getState(), !on);
    },
    wait: () => {
      vi.advanceTimersByTime(PEEK_MS + 50);
    },
    menu: (h) => {
      const s = h.store.getState();
      s.setMenu(!s.menu.panelOpen, "actions");
    },
  };

  it.each([
    ["phone:everyday", {}],
    ["phone:wide", { skins: "wide" }],
  ] satisfies [string, MockOptions][])(
    "comes back at one press and goes at the next, whatever came before: %s",
    async (key, mock) => {
      page(393, 700, true);
      turnPage(393, 700, 0);
      unkept = keepFrame();
      const h = await runningPhone(key, { mock: { tickMs: 20, ...mock } });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      const names = Object.keys(STEPS);
      let before = "the start";
      for (const n of everyPair(names.length)) {
        const step = names[n] ?? "";
        act(() => {
          STEPS[step]?.(h);
        });
        const at = `${step} after ${before}`;
        before = step;
        // a menu over the page has the keys to itself
        if (h.store.getState().menu.panelOpen) continue;
        const was = there();
        for (const due of [!was, was]) {
          press();
          expect([at, there(), corner().length]).toEqual([at, due, 1]);
        }
      }
      expect(names.length).toBe(7);
    },
  );

  it.each(["whole", "large"] as const)("comes back by a control that nothing but the page clips: %s", async (way) => {
    page(393, 700, true);
    turnPage(852, 335, 90);
    unkept = keepFrame();
    const h = await runningPhone("phone:wide", { mock: { skins: "wide" } });
    act(() => {
      h.store.getState().showAs(way);
      setImmersiveFrom(h.store.getState(), true);
    });
    await waitFor(() => {
      expect(document.querySelector("[data-close-up]") !== null).toBe(way === "large");
    });
    // it stands past the stage, in the safe area at the glass's edge
    const [handle] = corner();
    const clips = [];
    for (let e = handle?.parentElement; e && e.dataset.slot !== "app-frame"; e = e.parentElement)
      if (/(^|\s)overflow-(clip|hidden)/.test(e.className)) clips.push(e.className);
    expect(clips).toEqual([]);
    press();
    expect(there()).toBe(true);
  });

  it.each([
    ["left", 270],
    ["right", 90],
  ] as const)("sent away at the %s, leaves its control over the stage", async (side, angle) => {
    page(393, 700, true);
    turnPage(852, 335, angle);
    unkept = keepFrame();
    await runningPhone("phone:everyday");
    press();
    expect(there()).toBe(false);
    // the control reaches past the bar's room, and at the left the page has the stage after it
    const tab = corner()[0]?.closest<HTMLElement>("[data-bar-tab]");
    expect([tab?.dataset.at, tab?.className]).toEqual([side, expect.stringContaining("z-(--z-chrome)")]);
  });

  it("is sent away at once by its toggle in full screen, and the choice kept for it stays", async () => {
    page(393, 700, true);
    const h = await runningPhone("phone:everyday", {
      before: (b) => {
        b.store.getState().setImmersive(true);
      },
    });
    expect(there()).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Show bars" }));
    expect(there()).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Hide bar" }));
    expect([there(), h.store.getState().barCollapsed]).toEqual([false, false]);
    act(() => {
      setImmersiveFrom(h.store.getState(), false);
    });
    await waitFor(() => {
      expect(there()).toBe(true);
    });
  });

  it("stays for as long as the keyboard is in it, along the side of the page as under it", async () => {
    page(393, 700, true);
    turnPage(393, 700, 0);
    unkept = keepFrame();
    await runningPhone("phone:everyday", {
      before: (b) => {
        b.store.getState().setImmersive(true);
      },
    });
    for (const [width, height, angle] of [
      [393, 700, 0],
      [852, 335, 90],
    ] as const) {
      act(() => {
        turnPage(width, height, angle);
      });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      press();
      const view = screen.getByRole("button", { name: /^View/ });
      vi.spyOn(view, "matches").mockImplementation((s) => s === ":focus-visible");
      view.focus();
      act(() => {
        vi.advanceTimersByTime(PEEK_MS * 3);
      });
      expect(there()).toBe(true);
      view.blur();
      act(() => {
        vi.advanceTimersByTime(PEEK_MS * 2);
      });
      expect(there()).toBe(false);
      vi.useRealTimers();
    }
  });
});

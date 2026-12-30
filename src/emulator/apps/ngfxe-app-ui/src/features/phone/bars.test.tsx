// SPDX-License-Identifier: MPL-2.0
// The bars can be had back from every state of the page: hidden by their arrow or by a full screen, the page turned to
// either side, a menu open, the window made narrow. Every state is followed by every other in one walk, and in each there
// is one control, in the bars' corner, that brings them and takes them away; nothing else does, no clock either. And in
// every state the page says that a camera or a microphone of this device is in use.

import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { askFrame, keepFrame, UPRIGHT } from "@ngfxe/ui-kit/frame";
import type { MockOptions } from "../../core/mock";
import { runningPhone } from "../../test/app";
import type { Harness } from "../../test/harness";
import { fullScreenBrowser, page, turnPage } from "../../test/page";
import { setImmersiveFrom } from "./immersive";

/** What a test made of the page, for its end. */
const undo: (() => void)[] = [];

afterEach(() => {
  vi.useRealTimers();
  cleanup();
  for (const back of undo.splice(0)) back();
  askFrame(UPRIGHT);
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

/** A phone's window under a finger, held upright. */
function inHand(): void {
  page(393, 700, true);
  turnPage(393, 700, 0);
  undo.push(keepFrame());
}

const bar = () => {
  const el = document.querySelector<HTMLElement>("footer[data-status-line], [data-bars='bottom'] footer");
  if (el === null) throw new Error("no bar");
  return el;
};
/** The bar stands where it is seen and pressed. */
const there = () => bar().closest("[inert]") === null;
/** What can be pressed to have the bars or to send them away, by its words or its mark. */
const controls = () =>
  [...document.querySelectorAll<HTMLElement>("button")].filter(
    (e) =>
      e.closest("[inert]") === null &&
      (e.matches("[data-bar-toggle]") || /\bbars?\b/i.test(e.getAttribute("aria-label") ?? e.textContent)),
  );
const press = () => {
  const [only, ...more] = controls();
  if (only === undefined || more.length > 0) throw new Error(`${String(controls().length)} controls`);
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

type Steps = Record<string, (h: Harness) => void>;

/** Walks `steps` in every order of two; `each` looks at the page after each. */
function walk(h: Harness, steps: Steps, each: (at: string) => void): void {
  const names = Object.keys(steps);
  let before = "the start";
  for (const n of everyPair(names.length)) {
    const step = names[n] ?? "";
    act(() => {
      steps[step]?.(h);
    });
    const at = `${step} after ${before}`;
    before = step;
    // a menu over the page has the keys to itself
    if (h.store.getState().menu.sheetOpen) continue;
    each(at);
  }
}

const menu = (h: Harness) => {
  const s = h.store.getState();
  s.setMenu(!(s.menu.panelOpen || s.menu.sheetOpen), "actions");
};

/** What can come between on a phone's window. */
const STEPS: Steps = {
  press,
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
    setImmersiveFrom(h.store.getState(), document.fullscreenElement === null);
  },
  touch: () => {
    fireEvent.pointerUp(document.body, { pointerId: 1, pointerType: "touch" });
  },
  menu,
};

describe("the bar of a phone's window", () => {
  it.each([
    ["phone:everyday", {}],
    ["phone:wide", { skins: "wide" }],
  ] satisfies [string, MockOptions][])(
    "comes at one press of its arrow and goes at the next, whatever came before: %s",
    async (key, mock) => {
      inHand();
      undo.push(fullScreenBrowser().end);
      const h = await runningPhone(key, { mock: { tickMs: 20, ...mock } });
      let looked = 0;
      walk(h, STEPS, (at) => {
        looked++;
        const was = there();
        for (const due of [!was, was]) {
          press();
          expect([at, there(), controls().length]).toEqual([at, due, 1]);
        }
      });
      expect(looked).toBeGreaterThan(30);
    },
  );

  it.each([
    ["foot", 393, 700, 0],
    ["left", 852, 335, 270],
    ["right", 852, 335, 90],
  ] as const)(
    "has its arrow in the glass's corner, over the stage and the bar: %s",
    async (side, width, height, angle) => {
      inHand();
      turnPage(width, height, angle);
      await runningPhone("phone:everyday");
      const corner = () => document.querySelector<HTMLElement>("[data-bar-corner]");
      const at = corner();
      expect([there(), at?.dataset.at, at?.dataset.away]).toEqual([true, side, undefined]);
      // the page's own, in no part that clips it or takes it along
      expect(at?.parentElement?.dataset.slot).toBe("app-frame");
      press();
      expect([there(), corner() === at, at?.dataset.away]).toEqual([false, true, ""]);
    },
  );

  it("goes and comes by nothing else: no clock, no touch beside the phone", async () => {
    inHand();
    await runningPhone("phone:wide", { mock: { skins: "wide" } });
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    act(() => {
      turnPage(852, 335, 90);
    });
    const ground = document.querySelector("[data-stage-area]");
    if (ground === null) throw new Error("no stage");
    for (const due of [false, true]) {
      if (due) press();
      fireEvent.pointerDown(ground, { pointerId: 1, pointerType: "touch", clientX: 1, clientY: 1 });
      fireEvent.pointerUp(ground, { pointerId: 1, pointerType: "touch", clientX: 1, clientY: 1 });
      fireEvent.click(ground, { clientX: 1, clientY: 1 });
      act(() => {
        vi.advanceTimersByTime(60_000);
      });
      expect(there()).toBe(due);
    }
  });

  it("comes in the browser's full screen for as long as that lasts, and the choice kept for the page stays", async () => {
    inHand();
    const { end } = fullScreenBrowser();
    undo.push(end);
    const h = await runningPhone("phone:everyday");
    const full = (on: boolean) => {
      act(() => {
        setImmersiveFrom(h.store.getState(), on);
      });
    };
    full(true);
    expect(there()).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Show bar" }));
    expect(there()).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Hide bar" }));
    expect([there(), h.store.getState().barCollapsed]).toEqual([false, false]);
    full(false);
    await waitFor(() => {
      expect(there()).toBe(true);
    });
    // each full screen begins without it
    full(true);
    press();
    full(false);
    full(true);
    expect(there()).toBe(false);
  });
});

describe("the bars of a larger window", () => {
  it("are had back in full screen by the same arrow, whatever came before, and have no arrow outside it", async () => {
    page(1440, 900);
    const h = await runningPhone("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    const top = () => document.querySelector("[data-bars='top']")?.hasAttribute("inert") === false;
    const steps: Steps = {
      press: () => {
        if (controls().length > 0) press();
      },
      "full screen": () => {
        setImmersiveFrom(h.store.getState(), !h.store.getState().immersive);
      },
      Escape: () => {
        fireEvent.keyDown(window, { key: "Escape" });
      },
      lid: () => {
        h.store.getState().setPose(h.store.getState().phone?.pose === 1 ? 0 : 1);
      },
      narrow: () => {
        turnPage(900, 700, 0);
      },
      wide: () => {
        turnPage(1440, 900, 0);
      },
      menu,
    };
    walk(h, steps, (at) => {
      const { immersive } = h.store.getState();
      expect([at, controls().length]).toEqual([at, immersive ? 1 : 0]);
      if (!immersive) {
        expect([at, there(), top()]).toEqual([at, true, true]);
        return;
      }
      const was = there();
      for (const due of [!was, was]) {
        press();
        expect([at, there(), top(), controls().length]).toEqual([at, due, due, 1]);
      }
    });
  });
});

describe("a camera or a microphone of this device in use", () => {
  /** The phone has these now (a demo phone held still says no status of its own meanwhile). */
  const use = (h: Harness, camera: string | null, mic: string | null) => {
    act(() => {
      const { phone } = h.store.getState();
      if (phone === null) throw new Error("no phone");
      const status = { ...phone.status, live_camera: camera, live_mic: mic };
      h.store.setState({ phone: { ...phone, status } });
    });
  };
  /** What says so on the page, none of it on a bar that is away. */
  const said = () =>
    [...document.querySelectorAll<HTMLElement>("[data-live-lamp], [data-live], [data-live-sign]")]
      .filter((e) => e.closest("[inert]") === null)
      .map((e) => e.dataset.liveLamp ?? e.dataset.liveSign ?? e.textContent);
  const arrow = () => controls()[0]?.getAttribute("aria-label");

  it("is said in one place in every state of a phone's window", async () => {
    inHand();
    undo.push(fullScreenBrowser().end);
    const h = await runningPhone("phone:wide", { mock: { still: true, skins: "wide" } });
    use(h, "Camera", null);
    walk(h, STEPS, (at) => {
      expect([at, said(), arrow()]).toEqual([at, ["camera"], there() ? "Hide bar" : "Show bar, camera in use"]);
    });
  });

  it("is said on the arrow in a larger window's full screen, and there while it is in use alone", async () => {
    page(1440, 900);
    const h = await runningPhone("phone:wide", { mock: { still: true, skins: "wide" } });
    act(() => {
      setImmersiveFrom(h.store.getState(), true);
    });
    const chevron = () => document.querySelectorAll("[data-bar-sign] path[d^='M0 .5']:not([data-bar-rim])").length;
    expect([said(), arrow(), chevron()]).toEqual([[], "Show bar", 1]);
    use(h, null, "Microphone");
    expect([said(), arrow(), chevron()]).toEqual([["microphone"], "Show bar, microphone in use", 0]);
    use(h, "Camera", "Microphone");
    expect([said(), arrow()]).toEqual([["camera and microphone"], "Show bar, camera and microphone in use"]);
    press();
    expect([said(), arrow(), chevron()]).toEqual([["LIVE camera and microphone"], "Hide bar", 1]);
    press();
    use(h, null, null);
    expect([said(), arrow(), chevron()]).toEqual([[], "Show bar", 1]);
  });
});

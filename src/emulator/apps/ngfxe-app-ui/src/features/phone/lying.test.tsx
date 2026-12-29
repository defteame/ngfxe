// SPDX-License-Identifier: MPL-2.0
// Full screen by itself (`./immersive.ts`): a phone held on its side has the whole of a phone's screen as the page lies
// on its side with it, and what it had before as the page stands; who leaves it is not put back into it before the next
// turn. Every other phone and every other window is as it was. The browser's own full screen follows at the first touch.

import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { askFrame, frameNow, keepFrame, pageTurned, UPRIGHT } from "@ngfxe/ui-kit/frame";
import type { MockOptions } from "../../core/mock";
import { IMMERSIVE_KEY } from "../../store/ui";
import { runningPhone } from "../../test/app";
import type { Harness } from "../../test/harness";
import { page, turnPage } from "../../test/page";
import { turnRound } from "./closeup/turnActs";
import { setImmersiveFrom } from "./immersive";

let unkept: (() => void) | null = null;

afterEach(() => {
  cleanup();
  unkept?.();
  unkept = null;
  askFrame(UPRIGHT);
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
  for (const own of ["fullscreenEnabled", "fullscreenElement", "exitFullscreen"]) Reflect.deleteProperty(document, own);
  Reflect.deleteProperty(document.documentElement, "requestFullscreen");
});

const full = () => document.querySelector("[data-immersive]") !== null;
const [stand, left, right] = [
  [393, 700, 0],
  [852, 335, 90],
  [852, 335, 270],
] as const;
const turn = (to: readonly [number, number, 0 | 90 | 270]) => {
  act(() => {
    turnPage(...to);
  });
  return full();
};
const say = (h: Harness, on: boolean) => {
  act(() => {
    setImmersiveFrom(h.store.getState(), on);
  });
  return full();
};

/** A phone running in a phone's browser, held upright. */
const inHand = async (key: string, mock: MockOptions = {}, kept: Record<string, string> = {}) => {
  page(393, 700, true);
  turnPage(...stand);
  unkept = keepFrame();
  return runningPhone(key, { mock: { tickMs: 20, ...mock }, kept });
};
const wide = (kept: Record<string, string> = {}) => inHand("phone:wide", { skins: "wide" }, kept);

describe("a phone held on its side, with the page on its side", () => {
  it("has the whole screen by itself, to either side, and what it had as the page stands", async () => {
    const h = await wide();
    expect(full()).toBe(false);
    expect([turn(left), turn(stand), turn(right), turn(left), turn(stand)]).toEqual([true, false, true, true, false]);
    // nothing of it is the person's setting
    expect([h.store.getState().immersive, h.deps.prefs.get(IMMERSIVE_KEY)]).toEqual([null, null]);
  });

  it.each([
    ["on", true],
    ["off", false],
  ])("goes back to the person's setting, %s, as the page stands", async (kept, on) => {
    const h = await wide({ [IMMERSIVE_KEY]: kept });
    expect([full(), turn(left), say(h, false), turn(stand), turn(left)]).toEqual([on, true, false, on, true]);
    expect(h.deps.stored.get(IMMERSIVE_KEY)).toBe(kept);
  });

  it("is left by the person until the page has stood again, and back at their word", async () => {
    const h = await wide();
    turn(left);
    expect([say(h, false), turn(right), turn(left)]).toEqual([false, false, false]);
    expect([turn(stand), turn(left)]).toEqual([false, true]);
    expect([say(h, false), say(h, true), turn(stand)]).toEqual([false, true, false]);
  });

  it("has it as its lid opens, and not while it is closed", async () => {
    const h = await inHand("phone:communicator", { skins: "communicator" });
    expect(turn(left)).toBe(false);
    const pose = async (to: number, on: boolean) => {
      act(() => {
        h.store.getState().setPose(to);
      });
      await waitFor(() => {
        expect(full()).toBe(on);
      });
    };
    await pose(1, true);
    await pose(0, false);
    await pose(1, true);
    expect(turn(stand)).toBe(false);
  });

  it("has it where the page turned itself, and keeps it while a field stands the page up", async () => {
    const h = await wide();
    act(() => {
      turnRound(h.store.getState());
    });
    expect([pageTurned(), full()]).toEqual([true, true]);
    act(() => {
      h.store.getState().openDialog("sms");
    });
    const field = (await screen.findByRole("dialog")).querySelector<HTMLElement>("textarea, input");
    if (field === null) throw new Error("no field");
    act(() => {
      field.focus();
    });
    expect([pageTurned(), frameNow().raised, full()]).toEqual([false, true, true]);
    act(() => {
      h.store.getState().closeDialog();
    });
    await waitFor(() => {
      expect([pageTurned(), frameNow().raised, full()]).toEqual([true, undefined, true]);
    });
  });

  it("is over with the phone: another one starts as it always does", async () => {
    const h = await wide();
    turn(left);
    act(() => {
      h.store.getState().closePhone();
    });
    await waitFor(() => {
      expect(h.store.getState().lyingImmersive).toBeNull();
    });
  });
});

describe("every other phone and window", () => {
  it("is as it was: a phone held upright, turned to either side", async () => {
    await inHand("phone:everyday");
    expect([turn(left), turn(right), turn(stand)]).toEqual([false, false, false]);
  });

  it("is as it was: a computer's window, wide or as narrow as a phone's", async () => {
    page(1440, 900);
    await runningPhone("phone:wide", { mock: { tickMs: 20, skins: "wide" } });
    expect(full()).toBe(false);
    act(() => {
      turnPage(600, 420, 0);
    });
    expect(full()).toBe(false);
  });
});

describe("the browser's own full screen", () => {
  /** A browser that has one, as Android's: given inside a press alone. */
  const browser = (gives = true) => {
    let on: Element | null = null;
    const say = () => document.dispatchEvent(new Event("fullscreenchange"));
    const request = vi.fn(() => {
      if (!gives) return Promise.reject(new TypeError("not now"));
      on = document.documentElement;
      say();
      return Promise.resolve();
    });
    const exit = vi.fn(() => {
      on = null;
      say();
      return Promise.resolve();
    });
    Object.defineProperty(document, "fullscreenEnabled", { value: true, configurable: true });
    Object.defineProperty(document, "fullscreenElement", { get: () => on, configurable: true });
    Object.defineProperty(document, "exitFullscreen", { value: exit, configurable: true });
    Object.defineProperty(document.documentElement, "requestFullscreen", { value: request, configurable: true });
    return { request, exit, swipedAway: exit };
  };
  const touch = () => {
    fireEvent.pointerUp(document.body, { pointerId: 1, pointerType: "touch" });
  };
  const calls = (b: ReturnType<typeof browser>) => [b.request.mock.calls.length, b.exit.mock.calls.length];

  it("comes at the first touch after the turn, once, and goes as the page stands", async () => {
    const b = browser();
    await wide();
    touch();
    turn(left);
    expect(calls(b)).toEqual([0, 0]);
    touch();
    touch();
    expect(calls(b)).toEqual([1, 0]);
    expect(turn(stand)).toBe(false);
    expect(calls(b)).toEqual([1, 1]);
    // stood up before any touch: nothing is asked of the browser
    turn(left);
    turn(stand);
    touch();
    expect(calls(b)).toEqual([1, 1]);
  });

  it("swiped away is left by the person: the bars are back, and stay until the next turn", async () => {
    const b = browser();
    await wide();
    turn(left);
    touch();
    act(() => {
      void b.swipedAway();
    });
    expect(full()).toBe(false);
    touch();
    expect(b.request).toHaveBeenCalledOnce();
    expect([turn(stand), turn(right)]).toEqual([false, true]);
  });

  it("refused leaves the page's own, without a word and without asking again", async () => {
    const b = browser(false);
    const h = await wide();
    turn(left);
    touch();
    await act(() => Promise.resolve());
    touch();
    expect([full(), b.request.mock.calls.length, h.store.getState().notice]).toEqual([true, 1, null]);
  });

  it("is not asked for on a phone held upright", async () => {
    const b = browser();
    await inHand("phone:everyday");
    turn(left);
    touch();
    expect(calls(b)).toEqual([0, 0]);
  });
});

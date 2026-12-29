// SPDX-License-Identifier: MPL-2.0
// Full screen by itself (`./immersive.ts`): a phone held on its side has the whole of a phone's screen as the page lies
// on its side with it, the bar hidden anew at every turn, and what it had before as the page stands. Every other phone
// and every other window is as it was. The browser's own full screen follows at the first touch.

import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { askFrame, frameNow, keepFrame, pageTurned, UPRIGHT } from "@ngfxe/ui-kit/frame";
import type { MockOptions } from "../../core/mock";
import { BAR_KEY, IMMERSIVE_KEY } from "../../store/ui";
import { runningPhone } from "../../test/app";
import { fullScreenBrowser, page, turnPage } from "../../test/page";
import { turnRound } from "./closeup/turnActs";

let unkept: (() => void) | null = null;
let ended: (() => void) | null = null;

afterEach(() => {
  cleanup();
  unkept?.();
  unkept = null;
  askFrame(UPRIGHT);
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
  ended?.();
  ended = null;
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
/** The bar as the page's root says it: hidden (`on`) or shown (`barred`) beside a phone with the whole screen. */
const bar = () => document.querySelector<HTMLElement>("[data-immersive]")?.dataset.immersive;
const press = () => {
  fireEvent.click(screen.getByRole("button", { name: /^(Show|Hide) bar$/ }));
  return bar();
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
    expect([h.store.getState().immersive, h.deps.prefs.get(IMMERSIVE_KEY)]).toEqual([false, null]);
  });

  it("has the bar for as long as the device lies so, and hidden anew at its next turn", async () => {
    await wide();
    turn(left);
    expect([bar(), press(), press(), press()]).toEqual(["on", "barred", "on", "barred"]);
    turn(right);
    expect([bar(), press()]).toEqual(["on", "barred"]);
    turn(stand);
    turn(right);
    expect(bar()).toBe("on");
  });

  it.each([
    ["shown", true],
    ["collapsed", false],
  ])("leaves the bar of the page that stands as it was kept: %s", async (kept, shown) => {
    const h = await wide({ [BAR_KEY]: kept });
    const stands = () => document.querySelector("[data-status-line]")?.closest("[inert]") === null;
    const was = stands();
    turn(left);
    press();
    turn(stand);
    expect([was, stands(), h.deps.stored.get(BAR_KEY)]).toEqual([shown, shown, kept]);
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
    expect([pageTurned(), bar(), press()]).toEqual([true, "on", "barred"]);
    act(() => {
      h.store.getState().openDialog("sms");
    });
    const field = (await screen.findByRole("dialog")).querySelector<HTMLElement>("textarea, input");
    if (field === null) throw new Error("no field");
    act(() => {
      field.focus();
    });
    expect([pageTurned(), frameNow().raised, bar()]).toEqual([false, true, "barred"]);
    act(() => {
      h.store.getState().closeDialog();
    });
    await waitFor(() => {
      expect([pageTurned(), frameNow().raised, bar()]).toEqual([true, undefined, "barred"]);
    });
  });

  it("is over with the phone: another one starts as it always does", async () => {
    const h = await wide();
    turn(left);
    act(() => {
      h.store.getState().closePhone();
    });
    await waitFor(() => {
      expect(h.store.getState().lying).toBeNull();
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
  const browser = (gives = true) => {
    const b = fullScreenBrowser(gives);
    ended = b.end;
    return b;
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

  it("swiped away is not asked for again before the next turn, and the bar is as it was", async () => {
    const b = browser();
    await wide();
    turn(left);
    touch();
    for (const due of ["on", "barred"]) {
      if (due === "barred") press();
      act(() => {
        void b.exit();
      });
      touch();
      expect([bar(), b.request.mock.calls.length]).toEqual([due, 1]);
    }
    turn(right);
    touch();
    expect(calls(b)[0]).toBe(2);
  });

  it("comes with the bar where the first touch is its arrow's", async () => {
    const b = browser();
    await wide();
    turn(left);
    touch();
    expect([press(), b.request.mock.calls.length]).toEqual(["barred", 1]);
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

// SPDX-License-Identifier: MPL-2.0
// The immersive view: on by default in an installed app on a phone; switched on from a menu, with real full screen
// where the browser has it; the bars away over a stage that keeps its room, back for a while at the handle or a tap on
// the ground, never at a tap a key takes.

import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { overlayRef } from "@ngfxe/ui-kit/overlay";

import { installStore } from "../../store/install";
import { type Harness, setWindowWidth } from "../../test/harness";
import { barLift, isImmersive, PEEK_MS, setImmersiveFrom } from "./immersive";
import { runningPhone } from "../../test/app";

afterEach(() => {
  setWindowWidth(1024, { resize: false });
  vi.useRealTimers();
  installStore.setState({ installed: false, touch: false });
});

/** A phone running in a window `width` wide, the immersive view set to `on` (null: the device's default). */
function phone(width: number, on: boolean | null): Promise<Harness> {
  setWindowWidth(width, { resize: false });
  return runningPhone("dies/ab12-0100/r3/final.nor", {
    before: (h) => {
      if (on !== null) h.store.getState().setImmersive(on);
    },
  });
}

const view = () => document.querySelector<HTMLElement>("[data-immersive]");
const top = () => document.querySelector<HTMLElement>("[data-bars='top']");

describe("the immersive view", () => {
  it("is as it is while a phone lies on its side with the page, else as set, else on in an installed app on a phone", () => {
    const app = { installed: true, touch: true, phoneWindow: true };
    const page = { ...app, installed: false };
    for (const [lyingImmersive, immersive, at, on] of [
      [null, null, app, true],
      [null, null, page, false],
      [null, null, { ...app, touch: false }, false],
      [null, null, { ...app, phoneWindow: false }, false],
      [null, true, page, true],
      [null, false, app, false],
      [true, null, page, true],
      [true, false, page, true],
      [false, null, app, false],
      [false, true, page, false],
    ] as const)
      expect([lyingImmersive, immersive, at, isImmersive({ lyingImmersive, immersive }, at)]).toEqual([
        lyingImmersive,
        immersive,
        at,
        on,
      ]);
  });

  it("asks for real full screen where the browser has it, and leaves it with it", () => {
    const set = vi.fn();
    const requestFullscreen = vi.fn(() => Promise.resolve());
    const exitFullscreen = vi.fn(() => Promise.resolve());
    const doc = {
      fullscreenEnabled: true,
      fullscreenElement: null as Element | null,
      documentElement: { requestFullscreen },
      exitFullscreen,
    };
    setImmersiveFrom({ setImmersive: set }, true, doc as unknown as Document);
    expect(set).toHaveBeenLastCalledWith(true);
    expect(requestFullscreen).toHaveBeenCalledOnce();
    doc.fullscreenElement = document.body;
    setImmersiveFrom({ setImmersive: set }, false, doc as unknown as Document);
    expect(set).toHaveBeenLastCalledWith(false);
    expect(exitFullscreen).toHaveBeenCalledOnce();
    // a browser without it (an iPhone's): the view alone
    const none = { ...doc, fullscreenEnabled: false, fullscreenElement: null };
    setImmersiveFrom({ setImmersive: set }, true, none as unknown as Document);
    expect(requestFullscreen).toHaveBeenCalledOnce();
  });

  it("asks for the keys that a browser keeps, for a phone with a Ctrl key alone", async () => {
    const requestFullscreen = vi.fn((_: unknown) => Promise.resolve());
    const lock = vi.fn(() => Promise.resolve());
    const unlock = vi.fn();
    const doc = {
      fullscreenEnabled: true,
      fullscreenElement: null as Element | null,
      documentElement: { requestFullscreen },
      exitFullscreen: () => Promise.resolve(),
      defaultView: { navigator: { keyboard: { lock, unlock } } },
    };
    const turn = async (on: boolean, ctrl?: number) => {
      const typing = { shift: [], third: 0, third_apart_ms: 0, keys: [], ...(ctrl !== undefined && { ctrl }) };
      setImmersiveFrom({ setImmersive: vi.fn(), phone: { face: { typing } } }, on, doc as unknown as Document);
      await Promise.resolve();
      doc.fullscreenElement = on ? document.body : null;
    };
    await turn(true);
    expect([requestFullscreen.mock.lastCall, lock.mock.calls]).toEqual([[undefined], []]);
    await turn(false);
    await turn(true, 1);
    expect(requestFullscreen).toHaveBeenLastCalledWith({ keyboardLock: "browser" });
    expect(lock).toHaveBeenCalledExactlyOnceWith(["Escape", "KeyN", "KeyT", "KeyW"]);
    unlock.mockClear();
    await turn(false, 1);
    expect(unlock).toHaveBeenCalledOnce();
  });

  it("is off on a desktop's window unless turned on, and kept in this browser", async () => {
    const h = await phone(1440, null);
    expect(view()).toBeNull();
    expect(top()?.className).toContain("contents");
    act(() => {
      h.store.getState().setImmersive(true);
    });
    expect(view()?.dataset.immersive).toBe("on");
    expect(h.deps.prefs.get("ngfxe.immersive")).toBe("on");
  });

  it("leaves the phone alone on a computer, says how to leave, and gives the menu back as it was", async () => {
    const h = await phone(1440, null);
    const alone = () => screen.getByRole("complementary", { name: "Menu" }).closest(".hidden") !== null;
    const open = () => h.store.getState().menu.panelOpen;
    const kept = h.deps.prefs.get("ngfxe.menu");
    const way = () => screen.queryByRole("button", { name: /^Leave full screen/ });
    expect([open(), alone()]).toEqual([true, false]);
    expect(way()).toBeNull();
    act(() => {
      h.store.getState().setImmersive(true);
    });
    expect(open()).toBe(false);
    await waitFor(() => {
      expect(alone()).toBe(true);
    });
    expect(way()).toBeInTheDocument();
    // the mouse at the top edge: the bars back, and nothing over them
    fireEvent.pointerMove(document.body, { pointerType: "mouse", clientX: 700, clientY: 2 });
    expect(view()?.dataset.immersive).toBe("peek");
    expect(way()).toBeNull();
    act(() => {
      h.store.getState().setImmersive(false);
    });
    act(() => {
      h.store.getState().setImmersive(true);
    });
    fireEvent.click(await screen.findByRole("button", { name: /^Leave full screen/ }));
    expect(view()).toBeNull();
    expect(way()).toBeNull();
    expect([open(), alone()]).toEqual([true, false]);
    // folded by the page, not by a person: nothing of it is kept
    expect(h.deps.prefs.get("ngfxe.menu")).toBe(kept);
    // opened there by a person, and closed: closed it stays
    act(() => {
      h.store.getState().setImmersive(true);
    });
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    expect(alone()).toBe(false);
    act(() => {
      h.store.getState().setMenu(false);
    });
    act(() => {
      h.store.getState().setImmersive(false);
    });
    expect(open()).toBe(false);
  });

  it("takes the bars away, brings them back at the handle for a while, then away again", async () => {
    const h = await phone(390, true);
    expect(h.store.getState().immersive).toBe(true);
    expect(view()?.dataset.immersive).toBe("on");
    expect(top()?.className).toContain("-translate-y-full");
    expect(top()).toHaveAttribute("inert");
    // the stage keeps clear of the safe areas at the top and the bottom itself (the notch, the home indicator)
    const stage = document.querySelector("[data-stage-area]")?.parentElement;
    expect(stage?.className).toContain("pt-(--safe-top)");
    expect(stage?.className).toContain("pb-(--safe-bottom)");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    fireEvent.click(screen.getByRole("button", { name: "Show bars" }));
    expect(view()?.dataset.immersive).toBe("peek");
    expect(top()).not.toHaveAttribute("inert");
    act(() => {
      vi.advanceTimersByTime(PEEK_MS + 10);
    });
    expect(view()?.dataset.immersive).toBe("on");
  });

  it("stands the menu between the bars while they are back, so they hide none of its heads; the whole height while away", async () => {
    // the top bar 48 px high, the status bar 32
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.dataset.bars === "top" ? 48 : this.dataset.bars === "bottom" ? 32 : 0;
    });
    const h = await phone(1280, true);
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    const menu = () => document.querySelector<HTMLElement>("aside[aria-label='Menu']");
    expect([menu()?.style.paddingTop, menu()?.style.paddingBottom]).toEqual(["0px", "0px"]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    fireEvent.click(screen.getByRole("button", { name: "Show bars" }));
    expect(view()?.dataset.immersive).toBe("peek");
    expect([menu()?.style.paddingTop, menu()?.style.paddingBottom]).toEqual(["48px", "32px"]);
    act(() => {
      vi.advanceTimersByTime(PEEK_MS + 10);
    });
    expect([menu()?.style.paddingTop, menu()?.style.paddingBottom]).toEqual(["0px", "0px"]);
  });

  it("raises the corners' controls above the status bar while it is back, by as far as it reaches into the stage", async () => {
    // the bar's height less the safe area at the screen's foot, which the stage keeps clear of already
    expect(barLift(44, 0)).toBe(44);
    expect(barLift(78, 34)).toBe(44);
    expect(barLift(20.5, 0)).toBe(21);
    expect(barLift(20, 34)).toBe(0);
    // the status bar 44 px high (this page has no safe areas): the corners where they stand while it is away, 44 px
    // higher while it is back — in one motion with it — and down again as it goes
    const tall = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (
      this: HTMLElement,
    ) {
      return this.dataset.bars === "bottom" ? 44 : 0;
    });
    try {
      await phone(390, true);
      const corners = () =>
        [...document.querySelectorAll<HTMLElement>("[data-stage-corner]")].map((c) => c.style.translate);
      expect(corners()).toEqual([""]);
      for (const c of document.querySelectorAll<HTMLElement>("[data-stage-corner]"))
        expect(c.className).toContain("transition-[translate]");
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      fireEvent.click(screen.getByRole("button", { name: "Show bars" }));
      expect(view()?.dataset.immersive).toBe("peek");
      expect(corners()).toEqual(["0 -44px"]);
      act(() => {
        vi.advanceTimersByTime(PEEK_MS + 10);
      });
      expect(view()?.dataset.immersive).toBe("on");
      expect(corners()).toEqual([""]);
    } finally {
      tall.mockRestore();
    }
  });

  it("is left at Escape, but for an Escape the phone takes or an open menu's", async () => {
    const h = await phone(390, true);
    // taken already (the phone's key map binds it): kept
    const taken = new KeyboardEvent("keydown", { key: "Escape", cancelable: true, bubbles: true });
    taken.preventDefault();
    window.dispatchEvent(taken);
    expect(h.store.getState().immersive).toBe(true);
    // a menu open (the kit's overlays open): its own
    const menu = document.createElement("div");
    document.body.append(menu);
    const closed = overlayRef("menu")(menu);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(h.store.getState().immersive).toBe(true);
    if (typeof closed === "function") closed();
    menu.remove();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(h.store.getState().immersive).toBe(false);
    expect(view()).toBeNull();
  });

  it("brings the bars back at a tap on the stage's ground, not at a tap a key takes", async () => {
    await phone(390, true);
    const ground = document.querySelector<HTMLElement>("[data-phone-scroll]");
    if (!ground) throw new Error("no stage");
    // on a key (the stage's hit test finds one): the key's, the bars stay away
    const key = document.querySelector<HTMLElement>("[data-key='5']");
    if (key) {
      fireEvent.click(key);
      expect(view()?.dataset.immersive).toBe("on");
    }
    // the ground beside the phone
    fireEvent.click(ground, { clientX: 1, clientY: 1 });
    expect(view()?.dataset.immersive).toBe("peek");
  });
});

// SPDX-License-Identifier: MPL-2.0
// Full screen: switched on from a menu, with the browser's own where it has one; on a phone's window that alone, and not
// offered where there is none; the bars away and back in their rows at their arrow (`./bars.test.tsx` walks it).

import { act, createEvent, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { overlayRef } from "@ngfxe/ui-kit/overlay";

import { installStore } from "../../store/install";
import { type Harness, setWindowWidth } from "../../test/harness";
import { fullNow, fullOffered, HOLD_MS, setImmersiveFrom } from "./immersive";
import { runningPhone } from "../../test/app";
import { page } from "../../test/page";

afterEach(() => {
  setWindowWidth(1024, { resize: false });
  vi.useRealTimers();
  installStore.setState({ installed: false, touch: false });
});

/** A phone running in a window `width` wide, full screen set to `on`. */
function phone(width: number, on: boolean): Promise<Harness> {
  setWindowWidth(width, { resize: false });
  return runningPhone("dies/ab12-0100/r3/final.nor", {
    before: (h) => {
      h.store.getState().setImmersive(on);
    },
  });
}

const view = () => document.querySelector<HTMLElement>("[data-immersive]");
const top = () => document.querySelector<HTMLElement>("[data-bars='top']");

describe("full screen", () => {
  it("is the page's own on a larger window, the browser's own alone on a phone's, and only where that has one", () => {
    const doc = (enabled: boolean, on: boolean) =>
      ({ fullscreenEnabled: enabled, fullscreenElement: on ? document.body : null }) as unknown as Document;
    for (const on of [false, true])
      for (const own of [false, true]) {
        expect(fullNow({ immersive: on }, false, doc(true, own))).toBe(on);
        expect(fullNow({ immersive: on }, true, doc(true, own))).toBe(own);
      }
    // an iPhone's browser has none; an installed page has no bars of a browser's to hide
    expect([true, false].map((phoneWindow) => fullOffered(phoneWindow, doc(false, false)))).toEqual([false, true]);
    expect(fullOffered(true, doc(true, false))).toBe(true);
    installStore.setState({ installed: true });
    expect([true, false].map((phoneWindow) => fullOffered(phoneWindow, doc(true, false)))).toEqual([false, true]);
  });

  it.each([
    ["an iPhone's browser", false, false, false],
    ["Android's browser", true, false, true],
    ["an installed page", true, true, false],
  ])("is in a phone's View where it does something: %s", async (_, enabled, installed, offered) => {
    Object.defineProperty(document, "fullscreenEnabled", { value: enabled, configurable: true });
    try {
      page(390, 844, true);
      setWindowWidth(390, { resize: false });
      await runningPhone("dies/ab12-0100/r3/final.nor");
      installStore.setState({ installed });
      const open = document.querySelector("[data-phone-controls] [data-stage-view]");
      if (open === null) throw new Error("no View");
      fireEvent.click(open);
      const view = await screen.findByRole("dialog");
      expect(within(view).queryByRole("switch", { name: "Full screen" }) !== null).toBe(offered);
    } finally {
      Reflect.deleteProperty(document, "fullscreenEnabled");
      vi.restoreAllMocks();
    }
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

  it("is on from the start in the Android app, on a phone's window too, and takes Android's own bars with it", async () => {
    const said: string[] = [];
    vi.stubGlobal("ngfxeShell", {
      postMessage: (word: string) => {
        if (word.startsWith("!bars")) said.push(word);
      },
    });
    try {
      setWindowWidth(390, { resize: false });
      installStore.setState({ installed: true });
      const h = await runningPhone("dies/ab12-0100/r3/final.nor");
      const s = () => h.store.getState();
      expect([s().immersive, fullNow(s(), true), fullOffered(true)]).toEqual([true, true, true]);
      expect(said).toEqual(["!bars away"]);
      act(() => {
        s().setImmersive(false);
      });
      expect([h.deps.prefs.get("ngfxe.immersive"), said.at(-1)]).toEqual(["off", "!bars there"]);
      // a phone on its side has the whole screen, whatever was said of it upright
      act(() => {
        s().setLying("left");
      });
      expect(said.at(-1)).toBe("!bars away");
      act(() => {
        s().setLying(null);
      });
      expect(said.at(-1)).toBe("!bars there");
      act(() => {
        s().setImmersive(true);
      });
      expect(said.at(-1)).toBe("!bars away");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("is off on a desktop's window unless turned on, and kept in this browser", async () => {
    const h = await phone(1440, false);
    expect(view()).toBeNull();
    expect(top()?.className).not.toContain("absolute");
    act(() => {
      h.store.getState().setImmersive(true);
    });
    expect(view()?.dataset.immersive).toBe("on");
    expect(h.deps.prefs.get("ngfxe.immersive")).toBe("on");
  });

  it("leaves the phone alone on a computer, says how to leave, and gives the menu back as it was", async () => {
    const h = await phone(1440, false);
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
    // the bars back, and nothing over them; with them the menu's rail, which opens the panel and counts what was held
    fireEvent.click(screen.getByRole("button", { name: "Show bar" }));
    expect(view()?.dataset.immersive).toBe("barred");
    expect(way()).toBeNull();
    expect([open(), alone()]).toEqual([false, false]);
    fireEvent.click(screen.getByRole("button", { name: "Hide bar" }));
    expect(alone()).toBe(true);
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

  it.each([1440, 820])("has the menu's rail go and come with the bars in a window %i wide", async (width) => {
    const h = await phone(width, true);
    const rail = () => {
      const at = document.querySelector<HTMLElement>('[data-menu="rail"]');
      if (at === null) throw new Error("no rail");
      return at;
    };
    expect(rail().closest(".hidden")).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show bar" }));
    expect(rail().closest(".hidden")).toBeNull();
    // and a section of the menu opens from it
    const section = rail().querySelector('[data-section="config"]');
    if (section === null) throw new Error("no Configuration");
    fireEvent.click(section);
    const { panelOpen, sheetOpen } = h.store.getState().menu;
    expect(panelOpen || sheetOpen).toBe(true);
    expect(view()?.dataset.immersive).toBe("barred");
  });

  it("takes the bars off the window and brings them back in their rows, where they cover nothing of the phone", async () => {
    await phone(1024, true);
    const [root, stage] = [view(), document.querySelector("[data-stage-area]")?.parentElement];
    expect([root?.dataset.immersive, root?.dataset.barsAway]).toEqual(["on", ""]);
    expect(top()?.className).toContain("-translate-y-full");
    expect(top()).toHaveAttribute("inert");
    // the stage keeps clear of the safe areas at the top and the bottom itself (the notch, the home indicator)
    expect(stage?.className).toContain("pt-(--safe-top)");
    expect(stage?.className).toContain("pb-(--safe-bottom)");
    fireEvent.click(screen.getByRole("button", { name: "Show bar" }));
    expect([root?.dataset.immersive, root?.dataset.barsAway]).toEqual(["barred", undefined]);
    expect(top()?.className).not.toContain("absolute");
    expect(top()).not.toHaveAttribute("inert");
  });

  it("is left at Escape, but for an Escape the phone takes or an open menu's", async () => {
    const h = await phone(1024, true);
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

  describe("of a phone with an Esc of its own", () => {
    /** The computer's Escape at `at` ms. */
    const escape = (at: number, down = true, repeat = false) => {
      const on = document.activeElement ?? document.body;
      const e = createEvent[down ? "keyDown" : "keyUp"](on, { code: "Escape", key: "Escape", repeat });
      Object.defineProperty(e, "timeStamp", { value: at });
      fireEvent(on, e);
    };
    async function open() {
      setWindowWidth(1440, { resize: false });
      const h = await runningPhone("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
      act(() => {
        h.store.getState().setPose(1);
      });
      act(() => {
        h.store.getState().setImmersive(true);
      });
      const held = () => {
        const p = h.store.getState().phone;
        return p?.status.keys_down.map((k) => p.face.names[k]);
      };
      return { held, on: () => h.store.getState().immersive };
    }
    afterEach(() => {
      Reflect.deleteProperty(document, "fullscreenElement");
      Reflect.deleteProperty(globalThis, "__TAURI_INTERNALS__");
    });

    it("gives the phone the Escape that a browser's full screen gives the page", async () => {
      Object.defineProperty(document, "fullscreenElement", { configurable: true, value: document.documentElement });
      const { held, on } = await open();
      escape(0);
      expect([held(), on()]).toEqual([["kb-esc"], true]);
      // the browser leaves by a held one itself
      escape(5000, true, true);
      expect(on()).toBe(true);
      escape(5010, false);
      expect(held()).toEqual([]);
    });

    it("is left at once in a browser without a full screen", async () => {
      const { held, on } = await open();
      escape(0);
      expect([held(), on()]).toEqual([[], false]);
    });

    it("gives it the phone in the desktop app, and is left there by one held", async () => {
      Object.defineProperty(globalThis, "__TAURI_INTERNALS__", { configurable: true, value: {} });
      const { held, on } = await open();
      expect(screen.getByRole("button", { name: /^Leave full screen/ })).toHaveTextContent("Hold Esc");
      for (const at of [0, 4000]) {
        escape(at);
        escape(at + HOLD_MS - 1, true, true);
        expect([held(), on()]).toEqual([["kb-esc"], true]);
        escape(at + HOLD_MS + 10, false);
      }
      escape(9000);
      escape(9000 + HOLD_MS, true, true);
      expect(on()).toBe(false);
      escape(9000 + HOLD_MS + 10, false);
      expect(held()).toEqual([]);
    });
  });
});

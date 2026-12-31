// SPDX-License-Identifier: MPL-2.0
// A phone held sideways, close up (`./CloseUp.tsx`), on the demo communicator and the demo phone of one wide display:
// how it is chosen and kept, what its keys send, the page's own controls beside them, and how the page lies while a
// form is open over it. Where everything stands is `../../../model/skin/closeUp.test.ts`'s.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { askFrame, keepFrame, laidNow, pageTurned, UPRIGHT } from "@ngfxe/ui-kit/frame";
import { invalidateTokens } from "@ngfxe/ui-kit/tokens";
import { runningPhone } from "../../../test/app";
import { shownScene } from "../stage/SceneView";
import type { Harness } from "../../../test/harness";
import { emptyStatus } from "../../../model/status/status";
import { isShownDown } from "../PhoneUi";
import { turnRound } from "./turnActs";
import { BAR_KEY, COMMAND_WORDS_KEY, KEYS_AT_KEY, SHOWN_AS_KEY, UPRIGHT_KEY } from "../../../store/ui";
import { page, resized, turnPage } from "../../../test/page";
import { forgetTab, noteTab } from "../../../shared/layout/occluders";
import { markLines } from "../../../model/skin/marks";
import { phoneState } from "../shell/phoneState";

const LID = "phone:communicator";
const FRONT = "phone:wide";
/** The communicator's display large, as a page keeps it for the pose held sideways. */
const LARGE = { [SHOWN_AS_KEY]: JSON.stringify({ [LID]: { open: "large" } }) };
/** The communicator whole, for either way of holding a phone's screen. */
const WHOLE = { [SHOWN_AS_KEY]: JSON.stringify({ [LID]: { open: "whole", "open/sideways": "whole" } }) };

/** The phone `key` running, held sideways: the communicator opened first. */
const running = async (key: string, kept: Record<string, string> = {}) => {
  const h = await runningPhone(key, { mock: { tickMs: 20, skins: key === LID ? "communicator" : "wide" }, kept });
  if (key === LID) await pose(h, 1);
  return h;
};
/** The lid moved, and the phone there in its new position. */
const pose = async (h: Harness, to: number) => {
  act(() => {
    h.store.getState().setPose(to);
  });
  await waitFor(() => {
    expect(document.querySelector("[data-pose-fade]")).toBeNull();
  });
};

const shown = () => document.querySelector("[data-close-up]")?.getAttribute("data-close-up") ?? null;
const key = (name: string): HTMLElement => {
  const all = document.querySelectorAll<HTMLElement>(`[data-phone-keys] [data-key="${name}"]`);
  const el = [...all].find((k) => k.getAttribute("role") === "button");
  if (el === undefined) throw new Error(`no key ${name}`);
  return el;
};
/** The one element there for `selector`. */
const one = (selector: string): HTMLElement => {
  const el = document.querySelector<HTMLElement>(selector);
  if (el === null) throw new Error(`no ${selector}`);
  return el;
};
/** The bar's controls, and the layout's own key that changes the letters for the others. */
const view = () => one("[data-phone-controls] [data-stage-view]");
const lid = () => one("[data-phone-controls] [data-pose-switch]");
const swap = () => one("[data-swap=letters], [data-swap=arrows]");

/** The hidden bar's arrow as measured at a place of the page, whatever the density and the pointer. */
const tabDrawn = (at: "left" | "right" | "foot", w: number, h: number) => {
  for (const density of ["comfortable", "compact"])
    for (const pointer of ["coarse", "fine"]) noteTab(`${density}-${pointer}-${at}`, { w, h });
};

/** What the core is told of its keys, by their names. */
function sent(h: Harness) {
  const press = vi.spyOn(h.core, "pressKey");
  const { names } = h.store.getState().phone?.face ?? { names: [] };
  return () => {
    const said = press.mock.calls.map(([k, down]) => `${down ? "+" : "-"}${String(names[k])}`);
    press.mockClear();
    return said;
  };
}
/** A click of the mouse on a key, that takes no time however long the page draws between its two ends: a key held longer
 *  than a tap is not kept (`../../../model/input/latch.ts`). */
const click = (name: string) => {
  const clock = vi.spyOn(performance, "now").mockReturnValue(performance.now());
  fireEvent.pointerDown(key(name), { button: 0, buttons: 1, pointerId: 1, pointerType: "mouse" });
  fireEvent.pointerUp(key(name), { button: 0, buttons: 0, pointerId: 1, pointerType: "mouse" });
  clock.mockRestore();
};

/** A click on the display, between the words at its edge. */
const pressDisplay = () => {
  const lcd = one("[data-phone-keys] [data-lcd]");
  vi.spyOn(lcd, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 10, 640, 200));
  const at = { clientX: 200, clientY: 100, pointerId: 1, button: 0, pointerType: "mouse" };
  fireEvent.pointerDown(lcd, at);
  fireEvent.pointerUp(lcd, at);
  fireEvent.click(lcd, at);
};

let unkept: (() => void) | null = null;
beforeEach(() => {
  askFrame(UPRIGHT);
});
afterEach(() => {
  unkept?.();
  unkept = null;
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

describe("a phone held sideways on a computer", () => {
  it("is whole or its display large, the first rows of the bar's View menu, and kept", async () => {
    page(1440, 900);
    const h = await running(LID);
    const user = userEvent.setup();
    const choose = async (name: string) => {
      await user.click(one("[data-status-bar-end] [data-stage-view]"));
      const rows = await screen.findAllByRole("menuitemradio");
      expect(rows.slice(0, 2).map((r) => r.textContent)).toEqual(["Screen and keys", "Whole phone"]);
      await user.click(screen.getByRole("menuitemradio", { name }));
    };
    await choose("Screen and keys");
    expect(shown()).toBe("drawn");
    expect(JSON.parse(h.deps.stored.get(SHOWN_AS_KEY) ?? "{}")).toEqual({ [LID]: { open: "large" } });
    // the size is the display's then, by the same control where it was
    expect(screen.getByRole("button", { name: /^Size: Fit/ })).toBeEnabled();
    await choose("Whole phone");
    expect(shown()).toBeNull();
    expect(screen.getByRole("button", { name: /^Size: / })).toBeEnabled();
  });

  it("leaves the keyboard with the button that changed the view by it, and has it after a click", async () => {
    page(1440, 900);
    await running(LID, LARGE);
    const user = userEvent.setup();
    const lid = () => one("[data-pose-switch]");
    act(() => {
      lid().focus();
    });
    await user.keyboard("{Enter}");
    expect(shown()).toBeNull();
    expect(lid()).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(shown()).toBe("drawn");
    expect(lid()).toHaveFocus();
    await user.click(lid());
    expect(document.querySelector("[data-phone-keys]")).toHaveFocus();
  });

  it("has it grey while it is closed, and says what opens it", async () => {
    page(1440, 900);
    const h = await running(LID, LARGE);
    expect(shown()).toBe("drawn");
    act(() => {
      h.store.getState().setPose(0);
    });
    expect([shown(), h.store.getState().shownNow]).toEqual([null, null]);
    await userEvent.setup().click(one("[data-status-bar-end] [data-stage-view]"));
    const rows = await screen.findAllByRole("menuitemradio");
    expect(rows.slice(0, 2).map((r) => r.textContent)).toEqual(["Screen and keysOpen lid first", "Whole phone"]);
    expect(rows[0]).toHaveAttribute("aria-disabled", "true");
    expect(rows[1]).toHaveAttribute("aria-checked", "true");
  });

  it.each([1440, 430])("tells who presses Tab twice in a row what leaves the phone, once (%d wide)", async (width) => {
    page(width, 900);
    // the page's own listener gives the phone its Tab first
    const took = (e: KeyboardEvent) => {
      if (e.code === "Tab") e.preventDefault();
    };
    window.addEventListener("keydown", took, true);
    try {
      const h = await running(LID);
      act(() => {
        h.store.setState({ notice: null });
      });
      const after = (...codes: string[]) => {
        for (const code of codes) fireEvent.keyDown(document.body, { code });
        return h.store.getState().notice?.text;
      };
      expect(after("Tab", "KeyA", "Tab", "KeyB")).toBeUndefined();
      expect(after("Tab", "ShiftLeft", "Tab")).toBe("Tab goes to the phone. F6 leaves it.");
      expect(after("F6")).toBeUndefined();
      (document.activeElement as HTMLElement | null)?.blur();
      expect(after("Tab", "Tab", "Tab")).toBeUndefined();
    } finally {
      window.removeEventListener("keydown", took, true);
    }
  });

  describe("at F6", () => {
    const place = () => {
      const at = document.activeElement;
      if (at?.matches("[data-phone-keys] [data-key]") === true) return "a key";
      return at?.closest("[data-bars]")?.getAttribute("data-bars") ?? "the phone";
    };
    const f6 = (shiftKey = false) => {
      fireEvent.keyDown(document.body, { code: "F6", shiftKey });
      return place();
    };
    const leave = () => (document.activeElement as HTMLElement | null)?.blur();

    it.each([
      ["over the stage, in a wide window", 1440, {}, "top"],
      ["over the stage, its display large", 1440, LARGE, "top"],
      ["at its foot, in a narrow one", 430, {}, "bottom"],
      ["at its foot, put away to its toggle", 430, { [BAR_KEY]: "collapsed" }, "bottom"],
    ])("gives the keyboard to the app's bar %s, and has it back at the next", async (_, width, kept, bar) => {
      page(width, 900);
      await running(LID, kept);
      leave();
      expect(place()).toBe("the phone");
      expect(f6()).toBe(bar);
      expect(document.activeElement?.closest("[inert]")).toBeNull();
      expect(f6()).toBe("the phone");
    });

    it("with Shift gives it to the phone's keys on the page, and has it back at the next", async () => {
      page(430, 900);
      await running(LID);
      leave();
      expect([f6(true), f6(true)]).toEqual(["a key", "the phone"]);
      // from a key as from the phone, without Shift, to the bar; and from the bar to a key
      expect([f6(true), f6(), f6(true)]).toEqual(["a key", "bottom", "a key"]);
    });

    it("goes once however long it is held, and is never the browser's", async () => {
      page(1440, 900);
      await running(LID);
      leave();
      expect(f6()).toBe("top");
      // `fireEvent` gives false for a press that was kept from the browser
      expect(fireEvent.keyDown(document.body, { code: "F6", repeat: true })).toBe(false);
      expect(place()).toBe("top");
    });
  });

  it("is what it always was for a phone held upright", async () => {
    page(1440, 900);
    const h = await runningPhone("phone:everyday");
    expect([shown(), h.store.getState().shownNow]).toEqual([null, null]);
  });
});

describe("the keys of a close up", () => {
  const large = () => running(LID, LARGE);

  it("press the phone's, Shift kept by a click for the next one", async () => {
    page(1440, 900);
    const said = sent(await large());
    click("kb-a");
    expect(said()).toEqual(["+kb-a", "-kb-a"]);
    click("kb-lshift");
    expect(said()).toEqual(["+kb-lshift"]);
    expect(key("kb-lshift")).toHaveAttribute("data-down");
    expect(key("kb-lshift")).toHaveAttribute("aria-pressed", "true");
    click("kb-b");
    expect(said()).toEqual(["+kb-b", "-kb-b", "-kb-lshift"]);
    expect(key("kb-lshift")).not.toHaveAttribute("data-down");
  });

  it("let go of a kept one as the view is left", async () => {
    page(1440, 900);
    const h = await large();
    const said = sent(h);
    click("kb-ctrl");
    act(() => {
      h.store.getState().showAs("whole");
    });
    expect(said()).toEqual(["+kb-ctrl", "-kb-ctrl"]);
  });

  it("are pressed by Enter while they have the keyboard, once however long it is held", async () => {
    page(1440, 900);
    const said = sent(await large());
    key("kb-q").focus();
    fireEvent.keyDown(key("kb-q"), { key: "Enter", code: "Enter" });
    fireEvent.keyDown(key("kb-q"), { key: "Enter", code: "Enter", repeat: true });
    await waitFor(() => {
      expect(said().at(-1)).toBe("-kb-q");
    });
    expect(said()).toEqual([]);
  });

  it("say what they are: a word's key once, a program by its print and its name", async () => {
    page(1440, 900);
    await large();
    const board = within(screen.getByRole("application", { name: /^the phone/i }));
    expect(board.getAllByRole("button", { name: /command button 1/i })).toHaveLength(1);
    expect(key("kb-esc")).toHaveAccessibleName(/esc/i);
  });
});

describe("the display's words for the command keys", () => {
  /** The places of the communicator's second command button. */
  const places = () =>
    [...document.querySelectorAll<HTMLElement>('[data-phone-keys] [data-key="cba2"]')].map((k) => [
      k.dataset.look ?? "key",
      k.hasAttribute("data-down"),
    ]);
  /** A press of the display at each of its four words, of 200 lines 85 columns from its right edge. */
  const pressWords = (pointerType: "mouse" | "touch") => {
    const lcd = one("[data-phone-keys] [data-lcd]");
    const { x, y, w, h } = shownScene()?.scene.items[0]?.screens[0]?.box ?? { x: 0, y: 0, w: 0, h: 0 };
    expect(w).toBeGreaterThan(0);
    vi.spyOn(lcd, "getBoundingClientRect").mockReturnValue(new DOMRect(x, y, w, h));
    for (const [i, line] of [25, 75, 125, 175].entries()) {
      const place = { clientX: x + (600 / 640) * w, clientY: y + (line / 200) * h };
      const at = { ...place, pointerId: 20 + i, button: 0, pointerType };
      fireEvent.pointerDown(lcd, at);
      fireEvent.pointerUp(lcd, at);
    }
  };
  /** The phone says it has the button down, or no more. */
  const says = async (h: Harness, down: boolean) => {
    const at = h.store.getState().phone?.face.names.indexOf("cba2") ?? -1;
    act(() => {
      h.core.pressKey(at, down);
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.status.keys_down.includes(at)).toBe(down);
    });
  };

  it.each([
    ["at a computer", 1440, 900, false, "mouse"],
    ["by a finger", 852, 393, true, "touch"],
  ] as const)("press nothing on the whole phone, whose picture has the keys: %s", async (_, w, h, finger, by) => {
    page(w, h, finger);
    const run = await running(LID, WHOLE);
    expect(places()).toEqual([["key", false]]);
    const said = sent(run);
    pressWords(by);
    expect(said()).toEqual([]);
    click("cba2");
    expect(said()).toEqual(["+cba2", "-cba2"]);
    // the computer's own key lights the button
    await says(run, true);
    expect(places()).toEqual([["key", true]]);
    await says(run, false);
  });

  it.each([
    ["at a computer", 1440, 900, false],
    ["on a page on its side", 844, 390, true],
  ])("are the keys where the display is large and has none beside it: %s", async (_, w, h, finger) => {
    page(w, h, finger);
    const run = await running(LID, LARGE);
    expect(places()).toEqual([["word", false]]);
    const said = sent(run);
    for (const n of ["cba1", "cba2", "cba3", "cba4"]) click(n);
    expect(said()).toEqual(["cba1", "cba2", "cba3", "cba4"].flatMap((n) => [`+${n}`, `-${n}`]));
    await says(run, true);
    expect(places()).toEqual([["word", true]]);
    await says(run, false);
  });
});

describe("the size of a display between its keys", () => {
  const boxOf = (el: HTMLElement) =>
    ["left", "top", "width", "height"].map((k) => parseFloat(el.style.getPropertyValue(k)));
  const frame = () => boxOf(one("[data-phone-scroll]"));
  const display = () => boxOf(one("[data-scene-host]"));
  const others = () =>
    [...document.querySelectorAll<HTMLElement>("[data-phone-keys] [data-look]:not([data-look=word])")].map((k) =>
      k.getAttribute("style"),
    );
  const size = (h: Harness, c: "zoom-in" | "zoom-out" | "zoom-fit") => {
    act(() => {
      h.store.getState().runCommand(c);
    });
  };
  const wide = `ngfxe.size.${LID}.wide`;

  it("is changed by itself, between half of Fit and four times it, its words with it and every key where it was", async () => {
    page(1440, 900);
    const h = await running(LID, LARGE);
    const [fit, room, keys] = [display(), frame(), others()];
    const word = () => boxOf(key("cba4"));
    const at = word();
    expect(keys.length).toBeGreaterThan(50);
    size(h, "zoom-in");
    const larger = display();
    expect(larger[2]).toBeGreaterThan(fit[2] ?? 0);
    expect((larger[2] ?? 0) % 640).toBe(0);
    const k = (larger[2] ?? 0) / (fit[2] ?? 1);
    expect(word()[0]).toBeCloseTo((at[0] ?? 0) * k, 3);
    for (let i = 0; i < 9; i++) size(h, "zoom-in");
    expect((display()[2] ?? 0) / (fit[2] ?? 1)).toBeGreaterThan(3);
    for (let i = 0; i < 9; i++) size(h, "zoom-out");
    const least = (display()[2] ?? 0) / (fit[2] ?? 1);
    expect(least).toBeGreaterThan(0.3);
    expect(least).toBeLessThan(0.7);
    // about the middle it has at Fit
    const middle = ([x = 0, , w = 0]: number[]) => x + w / 2;
    expect(middle(display())).toBeCloseTo(middle(fit), 3);
    expect([frame(), others()]).toEqual([room, keys]);
    size(h, "zoom-fit");
    expect([display(), word()]).toEqual([fit, at]);
  });

  it("is kept for these keys beside the whole phone's, and Fit until one is chosen, whatever the options say", async () => {
    page(1440, 900);
    const h = await running(LID, LARGE);
    const now = () => h.store.getState().phone?.size;
    act(() => {
      h.store.getState().showAs("whole");
    });
    act(() => {
      h.store.getState().setScale(1);
    });
    const whole = now();
    act(() => {
      h.store.getState().showAs("large");
    });
    expect(now()).toBe("fit");
    size(h, "zoom-in");
    const own = now();
    expect(own).toMatchObject({ above: true });
    expect(h.deps.stored.get(wide)).toMatch(/^open=1 close-up-drawn=\d\+$/);
    for (const [as, want] of [
      ["whole", whole],
      ["large", own],
    ] as const) {
      act(() => {
        h.store.getState().showAs(as);
      });
      expect(now(), as).toEqual(want);
    }
  });

  it("is what two fingers change: neither is a press of the word it lies on", async () => {
    page(844, 390, true);
    const run = await running(LID, LARGE);
    const said = sent(run);
    const el = key("cba1");
    // where the word is on the stage
    const [x = 0, y = 0] = [one("[data-phone-scroll]"), one("[data-scene-host]"), el]
      .map(boxOf)
      .reduce(([a = 0, b = 0], [c = 0, d = 0]) => [a + c, b + d], [5, 5]);
    const at = { clientX: x, clientY: y, button: 0, pointerType: "touch", isPrimary: true };
    fireEvent.pointerDown(el, { ...at, pointerId: 31 });
    // lit at once, pressed as it lifts
    expect([said(), el.hasAttribute("data-down")]).toEqual([[], true]);
    fireEvent.pointerUp(el, { ...at, pointerId: 31 });
    expect(said()).toEqual(["+cba1", "-cba1"]);
    fireEvent.pointerDown(el, { ...at, pointerId: 32 });
    fireEvent.pointerDown(el, { ...at, pointerId: 33, isPrimary: false, clientY: y + 20 });
    fireEvent.pointerUp(el, { ...at, pointerId: 33, isPrimary: false });
    fireEvent.pointerUp(el, { ...at, pointerId: 32 });
    expect(said()).toEqual([]);
  });
});

describe("a key that stands at two places of the page", () => {
  it("is down only where a pointer pressed it, and at both for a key of the computer's", () => {
    const status = { ...emptyStatus(), keys_down: [7] };
    const ui = { held: new Set<number>(), rocked: new Set<number>(), pressedAt: new Map([[7, "edge"]]) };
    expect([isShownDown(ui, status, 7), isShownDown(ui, status, 7, "edge")]).toEqual([false, true]);
    const none = { ...ui, pressedAt: new Map<number, string>() };
    expect([isShownDown(none, status, 7), isShownDown(none, status, 7, "edge")]).toEqual([true, true]);
  });
});

describe("a press of a display that takes no touch", () => {
  it.each(["whole", "large"])("does nothing, however often: %s", async (as) => {
    page(1440, 900);
    const h = await running(LID, { [SHOWN_AS_KEY]: JSON.stringify({ [LID]: { open: as } }) });
    const command = vi.spyOn(h.core, "command");
    const keys = sent(h);
    const phone = one("[data-phone-keys]");
    phone.focus();
    const drawn = () => one("[data-stage-area]").outerHTML;
    const before = drawn();
    for (let press = 0; press < 3; press++) {
      pressDisplay();
      expect(drawn()).toBe(before);
    }
    expect(keys()).toEqual([]);
    expect(command).not.toHaveBeenCalled();
  });
});

describe("a phone held sideways in a phone's window", () => {
  it("has the page's bar beside it, the same as beside the whole phone, and its letters behind a key of its own", async () => {
    page(844, 390, true);
    const h = await running(LID, LARGE);
    const user = userEvent.setup();
    expect(shown()).toBe("drawn");
    const bar = one("[data-status-line]");
    const said = () => [...bar.querySelectorAll("button")].map((b) => b.textContent);
    const large = said();
    expect(large.slice(-3)).toEqual(["Lid", "View", "App"]);
    expect(document.querySelector('[data-key="kb-q"]')).toBeNull();
    // the one that puts keys below the display is of a phone without letters
    expect(document.querySelector("[data-keys-at]")).toBeNull();
    await user.click(swap());
    expect(key("kb-q")).toBeInTheDocument();
    await user.click(swap());
    expect(document.querySelector('[data-key="kb-q"]')).toBeNull();
    act(() => {
      h.store.getState().showAs("whole");
    });
    expect(shown()).toBeNull();
    expect(one("[data-status-line]")).toBe(bar);
    expect(said()).toEqual(large);
  });

  it("keeps each key at its side of the display as the bar comes beside it", async () => {
    // a stage with room for the keys at the display's sides, and with the bar's off it more for a line of them under it
    page(630, 320, true);
    document.documentElement.style.setProperty("--spacing-control", "44px");
    invalidateTokens();
    await running(FRONT, { [KEYS_AT_KEY]: JSON.stringify({ [FRONT]: { "front/sideways": "beside" } }) });
    const user = userEvent.setup();
    /** Where the keys lie by the display's middle, and how wide the display is. */
    const lies = () => {
      const at = (el: HTMLElement) => [parseFloat(el.style.left), parseFloat(el.style.width)] as const;
      const [x, w] = at(one("[data-phone-scroll]"));
      const side = (el: HTMLElement) => (at(el)[0] >= x + w ? "right" : at(el)[0] + at(el)[1] <= x ? "left" : "under");
      return [["send", "home", "power", "back"].map((k) => side(key(k))), w] as const;
    };
    const [bare, wide] = lies();
    expect(bare).toEqual(["left", "left", "right", "right"]);
    await user.click(screen.getByRole("button", { name: "Show bar" }));
    const [beside, narrow] = lies();
    expect(narrow).toBeLessThan(wide);
    expect(beside).toEqual(bare);
    document.documentElement.style.removeProperty("--spacing-control");
    invalidateTokens();
  });

  it("has the keys of a phone without a keyboard beside its display or below it, by a key of the page's own", async () => {
    page(806, 369, true);
    const h = await running(FRONT);
    const user = userEvent.setup();
    const told = sent(h);
    const at = (el: HTMLElement) => parseFloat(el.style.top);
    const own = () => one("[data-close-up] [data-own]");
    const wide = () => shownScene()?.scene.items[0]?.screens[0]?.box.w ?? 0;
    const row = () => new Set(["menu", "send", "power", "back"].map((k) => at(key(k)))).size === 1;
    // on this page the display is larger between them
    expect(row()).toBe(false);
    const between = wide();
    expect(own()).toHaveAccessibleName("Keys below screen");
    const places = document.querySelectorAll("[data-close-up] [data-key]").length;
    await user.click(own());
    expect(row()).toBe(true);
    expect(wide()).toBeLessThan(between);
    expect(document.querySelectorAll("[data-close-up] [data-key]")).toHaveLength(places);
    // it stays under the same thumb, and is no key of the phone's
    expect(own()).toHaveAccessibleName("Keys beside screen");
    expect(own().closest("[data-key]")).toBeNull();
    expect(told()).toEqual([]);
    expect(JSON.parse(h.deps.stored.get(KEYS_AT_KEY) ?? "{}")).toEqual({ [FRONT]: { "front/sideways": "below" } });
    await user.click(own());
    expect(row()).toBe(false);
    expect(wide()).toBe(between);
  });

  it("keeps the place where its own key was pressed for a second press, until the finger or the mouse is gone", async () => {
    page(806, 369, true);
    const told = sent(await running(FRONT));
    const taken = vi.spyOn(Element.prototype, "setPointerCapture");
    const own = () => one("[data-close-up] [data-own]");
    const still = () => own().querySelector("[data-still-own]");
    const box = (el: HTMLElement) =>
      ["left", "top", "width", "height"].map((k) => parseFloat(el.style.getPropertyValue(k)));
    const [x = 0, y = 0, ...size] = box(own());
    vi.useFakeTimers();
    try {
      // a finger has left the glass before the key hears of the press
      const tap = () => {
        const at = still() ?? own();
        fireEvent.pointerEnter(own(), { pointerType: "touch" });
        fireEvent.pointerLeave(own(), { pointerType: "touch" });
        fireEvent.click(at);
      };
      tap();
      expect(own()).toHaveAccessibleName("Keys beside screen");
      // the place that was pressed, whatever of the phone's lies there now
      const [left = 0, top = 0, ...held] = box(still() as HTMLElement);
      const [nx = 0, ny = 0] = box(own());
      expect([nx + left, ny + top, ...held]).toEqual([x, y, ...size]);
      // nor has it a finger or a mouse that comes down there, on a key of its own or beside one, or on the display
      const glass = shownScene()?.scene.items[0]?.screens[0]?.box ?? { x: 0, y: 0, w: 0, h: 0 };
      const [keyX = 0, keyY = 0, keyW = 0, keyH = 0] = box(key("back"));
      for (const [clientX, clientY] of [
        [keyX + keyW / 2, keyY + keyH / 2],
        [keyX + 9, keyY - 1],
        [glass.x + glass.w / 2, glass.y + glass.h / 2],
      ])
        for (const pointerType of ["touch", "mouse"])
          fireEvent.pointerDown(still() as HTMLElement, { clientX, clientY, button: 0, pointerId: 5, pointerType });
      expect([told(), taken.mock.calls]).toEqual([[], []]);
      act(() => {
        vi.advanceTimersByTime(400);
      });
      tap();
      expect(own()).toHaveAccessibleName("Keys below screen");
      act(() => {
        vi.advanceTimersByTime(499);
      });
      expect(still()).not.toBeNull();
      act(() => {
        vi.advanceTimersByTime(1);
      });
      expect(still()).toBeNull();
      // a mouse stays on it
      fireEvent.pointerEnter(own(), { pointerType: "mouse" });
      fireEvent.click(own());
      act(() => {
        vi.advanceTimersByTime(5000);
      });
      expect(still()).not.toBeNull();
      fireEvent.pointerLeave(own(), { pointerType: "mouse" });
      act(() => {
        vi.advanceTimersByTime(500);
      });
      expect(still()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps the keys where they were put, on a page of this lie, whatever they are larger with", async () => {
    page(806, 369, true);
    const h = await running(FRONT, { [KEYS_AT_KEY]: JSON.stringify({ [FRONT]: { "front/sideways": "below" } }) });
    const own = () => one("[data-close-up] [data-own]");
    expect(own()).toHaveAccessibleName("Keys beside screen");
    act(() => {
      h.store.getState().showAs("whole");
    });
    expect(document.querySelector("[data-own]")).toBeNull();
    act(() => {
      h.store.getState().showAs("large");
    });
    expect(own()).toHaveAccessibleName("Keys beside screen");
  });

  it("has no such key on a page that stands", async () => {
    page(390, 760, true);
    const h = await running(FRONT);
    act(() => {
      h.store.getState().showAs("large");
    });
    expect(shown()).toBe("upright");
    expect(document.querySelector("[data-keys-at]")).toBeNull();
  });

  it("puts the programs in the digits' place for one press, the letters where they are", async () => {
    page(844, 390, true);
    const h = await running(LID, LARGE);
    const user = userEvent.setup();
    await user.click(swap());
    expect(key("kb-1")).toBeInTheDocument();
    await user.click(one("[data-swap=programs]"));
    expect(one("[data-swap=numbers]")).toHaveAccessibleName("Numbers and signs");
    expect(document.querySelector('[data-phone-keys] [data-key="kb-1"]')).toBeNull();
    const said = sent(h);
    click("kb-desk");
    expect(said()).toEqual(["+kb-desk", "-kb-desk"]);
    await waitFor(() => {
      expect(key("kb-1")).toBeInTheDocument();
    });
    expect(key("kb-q")).toBeInTheDocument();
  });

  it("has keys of its own that are none of the phone's, by a sign, a word and all that is behind it", async () => {
    page(844, 390, true);
    await running(LID, LARGE);
    const own = () => [...document.querySelectorAll<HTMLElement>("[data-own]")];
    /** Each of them by its word and its name; every one with the keyboard's sign, and none in the phone's keys. */
    const said = () => {
      for (const k of own()) {
        expect(k.querySelector("[data-own-sign] svg")).not.toBeNull();
        expect(k).not.toHaveAttribute("data-look");
        expect(k.closest("[data-phone-keys]")).toBeNull();
      }
      return own().map((k) => [k.textContent, k.getAttribute("aria-label")]);
    };
    const arrows = ["Arrows", "Arrows and programs"];
    expect(said()).toEqual([["ABC 123", "ABC 123, letters and numbers"]]);
    fireEvent.click(swap());
    expect(said()).toEqual([arrows, ["Programs", "Programs"]]);
    fireEvent.click(one("[data-swap=programs]"));
    expect(said()).toEqual([arrows, ["Numbers", "Numbers and signs"]]);
    // no other control of the page's is among the keys
    expect(document.querySelectorAll("[data-close-up] [data-swap]")).toHaveLength(own().length);
  });

  it("leaves the programs there while nothing is pressed, and takes them away at another key or their own", async () => {
    page(844, 390, true);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    try {
      await running(LID, LARGE);
      fireEvent.click(swap());
      const programs = () => one("[data-swap=programs], [data-swap=numbers]");
      const there = () => document.querySelector('[data-phone-keys] [data-key="kb-1"]') === null;
      fireEvent.click(programs());
      await act(() => vi.advanceTimersByTimeAsync(20_000));
      expect(there()).toBe(true);
      click("kb-q");
      await waitFor(() => {
        expect(there()).toBe(false);
      });
      fireEvent.click(programs());
      expect(there()).toBe(true);
      fireEvent.click(programs());
      expect(there()).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("offers its ways in the View sheet, the upright one only where a page stands", async () => {
    page(844, 390, true);
    const h = await running(LID);
    const user = userEvent.setup();
    await user.click(view());
    const ways = await screen.findByRole("radiogroup", { name: "Shown as" });
    expect(
      within(ways)
        .getAllByRole("radio")
        .map((b) => b.textContent),
    ).toEqual(["Screen and keys", "Whole phone", "UprightUpright window only"]);
    expect(within(ways).getByRole("radio", { name: /^Upright/ })).toBeDisabled();
    await user.click(within(ways).getByRole("radio", { name: "Whole phone" }));
    expect(shown()).toBeNull();
    expect(h.store.getState().shownAs).toEqual({ [LID]: { "open/sideways": "whole" } });
  });

  it("closes to the phone it is then, held upright", async () => {
    page(844, 390, true);
    const h = await running(LID);
    const user = userEvent.setup();
    await user.click(lid());
    expect(h.store.getState().phone?.pose).toBe(0);
    await waitFor(() => {
      expect(shown()).toBeNull();
    });
  });
});

describe("a display that takes touch", () => {
  it("takes a click too, or Chrome gives a finger beside the page's bar to the button there", async () => {
    page(844, 390, true);
    await running(FRONT, { [SHOWN_AS_KEY]: JSON.stringify({ [FRONT]: { front: "large" } }) });
    expect(one("[data-close-up] [data-lcd]").parentElement?.onclick).toBeTruthy();
  });
});

describe("a phone's own signs on its keys", () => {
  const front = { [SHOWN_AS_KEY]: JSON.stringify({ [FRONT]: { front: "large" } }) };
  const sign = (name: string) => key(name).querySelector("path")?.getAttribute("d");

  it("stand for their words, and each key keeps its name", async () => {
    page(844, 390, true);
    await running(FRONT, front);
    expect(sign("menu")).toBe(markLines("bars"));
    expect(key("menu").textContent).toBe("");
    expect(key("menu")).toHaveAccessibleName(/menu/i);
    expect(sign("home")).toBe(markLines("programs"));
    expect(key("home").textContent).toBe("");
    expect(key("home")).toHaveAccessibleName(/desk/i);
  });

  it("have their names beside them wherever a phone's page puts the keys", async () => {
    page(844, 390, true);
    const { store } = await running(FRONT, {
      [KEYS_AT_KEY]: JSON.stringify({ [FRONT]: { "front/sideways": "beside" } }),
    });
    const printed = () => ["app1", "app2"].map((name) => key(name).textContent);
    expect(printed()).toEqual(["Zoom", "Switchview"]);
    act(() => {
      store.getState().putKeys("below");
    });
    expect(printed()).toEqual(["Zoom", "Switchview"]);
    expect(key("app1")).toHaveAccessibleName(/zoom/i);
  });

  it.each([
    [844, 390, true, 1],
    [1440, 900, false, 0],
  ])("have the glass beside a notch in a page on its side alone: %i by %i", async (w, h, finger, there) => {
    page(w, h, finger);
    await running(FRONT, front);
    expect(shown()).toBe("drawn");
    expect(document.querySelectorAll("[data-beside-stage]")).toHaveLength(there);
    expect(document.querySelector("[data-beside-stage] [data-key]")).toBeNull();
  });
});

describe("a phone that is off while its processors run on", () => {
  it("says so in the strip at its foot, with a button that brings it back", async () => {
    page(844, 390, true);
    const h = await running(FRONT, { [SHOWN_AS_KEY]: JSON.stringify({ [FRONT]: { front: "large" } }) });
    expect(shown()).toBe("drawn");
    h.store.getState().pressPower();
    // its list, once the key was held; OK is the choice there
    await new Promise((done) => setTimeout(done, 1700));
    click("select");
    const said = await screen.findByText("The phone is off");
    expect(said.closest("[data-note-strip]")).not.toBeNull();
    const { phone: p, pulse } = h.store.getState();
    expect(p === null ? null : phoneState(p, pulse.guest_ms)).toBe("Off");
    await userEvent.setup().click(screen.getByRole("button", { name: "Switch it on" }));
    await waitFor(
      () => {
        expect(screen.queryByText("The phone is off")).toBeNull();
      },
      { timeout: 4000 },
    );
  });
});

describe("a phone's screen that is turned", () => {
  /** The device held another way: its window's size, and nothing else of it. */
  const hold = async (width: number, height: number) => {
    await act(async () => {
      resized(width, height);
      await Promise.resolve();
    });
  };
  const onItsSide = () => hold(844, 390);
  const upright = () => hold(390, 760);
  const now = (h: Harness) => [shown() !== null, h.store.getState().shownNow];

  it.each([
    [LID, true],
    [FRONT, false],
  ])("starts with the keys drawn on its side, upright as before: %s", async (phone, drawnUpright) => {
    page(844, 390, true);
    const h = await running(phone);
    expect(now(h)).toEqual([true, "large"]);
    await upright();
    expect(now(h)).toEqual([drawnUpright, drawnUpright ? "large" : "whole"]);
    await onItsSide();
    expect(now(h)).toEqual([true, "large"]);
    expect(h.deps.stored.get(SHOWN_AS_KEY) ?? "{}").toBe("{}");
  });

  it("keeps a choice for the way it was held, the other as it was", async () => {
    page(390, 760, true);
    const h = await running(FRONT);
    act(() => {
      h.store.getState().showAs("large");
    });
    await onItsSide();
    act(() => {
      h.store.getState().showAs("whole");
    });
    expect(now(h)).toEqual([false, "whole"]);
    await upright();
    expect(now(h)).toEqual([true, "large"]);
    await onItsSide();
    expect(now(h)).toEqual([false, "whole"]);
    expect(JSON.parse(h.deps.stored.get(SHOWN_AS_KEY) ?? "{}")).toEqual({
      [FRONT]: { front: "large", "front/sideways": "whole" },
    });
  });

  it("has a choice kept before the two were apart for the upright one alone", async () => {
    page(844, 390, true);
    const h = await running(FRONT, { [SHOWN_AS_KEY]: JSON.stringify({ [FRONT]: { front: "whole" } }) });
    expect(now(h)).toEqual([true, "large"]);
    await upright();
    expect(now(h)).toEqual([false, "whole"]);
  });

  it("has no smaller display on its side than upright", async () => {
    page(390, 760, true);
    const h = await running(FRONT);
    const area = () => {
      const box = shownScene()?.scene.items[0]?.screens[0]?.box ?? { w: 0, h: 0 };
      return box.w * box.h;
    };
    const stood = area();
    expect(stood).toBeGreaterThan(0);
    await onItsSide();
    expect(now(h)).toEqual([true, "large"]);
    expect(area()).toBeGreaterThanOrEqual(stood);
  });

  it("lets go of a key that is down as it turns", async () => {
    page(844, 390, true);
    const h = await running(FRONT);
    const said = sent(h);
    const { left, top, width, height } = key("menu").style;
    const [clientX, clientY] = [parseFloat(left) + parseFloat(width) / 2, parseFloat(top) + parseFloat(height) / 2];
    fireEvent.pointerDown(key("menu"), {
      button: 0,
      buttons: 1,
      pointerId: 7,
      pointerType: "touch",
      clientX,
      clientY,
    });
    expect(said()).toEqual(["+menu"]);
    await upright();
    expect(said()).toEqual(["-menu"]);
  });
});

describe("the arrow of the hidden bar beside a phone held sideways", () => {
  /** What the glass keeps for itself at the page's right end and at its foot. */
  const glass = (right: number, bottom: number) => {
    const real = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((e) =>
      (e as HTMLElement).style.cssText.includes("--safe-right")
        ? Object.assign(document.createElement("i").style, { padding: `0 ${String(right)}px ${String(bottom)}px 0` })
        : real(e),
    );
  };
  /** The stage as the page has it laid out, from its top down to what the glass keeps for itself. */
  const laidOut = (width: number, height: number) => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return this.hasAttribute("data-stage-area") ? new DOMRect(0, 0, width, height) : new DOMRect();
    });
  };
  /** As much of the tab as is drawn over the stage. */
  const drawn = (w: number) => {
    tabDrawn("left", w, 51);
    tabDrawn("right", w, 51);
  };

  it.each([
    ["nothing", 0, 0],
    ["the home indicator's place", 0, 21],
    ["that and the glass's round corner", 12, 21],
  ])("is in line with the keys under it, whatever the glass keeps for itself: %s", async (_, right, bottom) => {
    glass(right, bottom);
    page(806 + right, 369, true);
    turnPage(806 + right, 369, 90);
    drawn(24 - right);
    await running(FRONT, LARGE);
    const corner = one("[data-bar-corner][data-away]");
    const own = one("[data-keys-at]").style;
    const middle = parseFloat(own.left) + parseFloat(own.width) / 2;
    expect(corner).toHaveAttribute("data-wide");
    // from the page's end, past the stage's
    expect(parseFloat(corner.style.getPropertyValue("--axis"))).toBeCloseTo(806 + right - middle, 1);
  });

  it.each([
    ["is as large with the page turned either way", 21, 270, true],
    ["is beside it on a glass that keeps nothing at its foot", 0, 270, false],
    ["has it at its other end turned the other way", 21, 90, false],
  ] as const)(
    "lies along the page's foot under a phone that is larger so: one that %s",
    async (_, foot, angle, lies) => {
      glass(0, foot);
      page(734, 343, true);
      turnPage(734, 343, angle);
      laidOut(734, 343 - foot);
      drawn(24);
      const h = await running(FRONT, LARGE);
      const corner = one("[data-bar-corner][data-away]");
      const across = () => shownScene()?.scene.items[0]?.screens[0]?.box.w ?? 0;
      expect(corner.hasAttribute("data-lies")).toBe(lies);
      expect(corner.hasAttribute("data-wide")).toBe(angle === 90);
      expect(Math.floor(across())).toBe(angle === 270 && !lies ? 583 : 607);
      if (!lies) return;
      // the bar and its arrow at the page's side, and what the phone's keys had there is the arrow's a while longer
      act(() => {
        h.store.getState().sayBars(true, false);
      });
      expect(corner.hasAttribute("data-lies")).toBe(false);
      const toggle = one("[data-bar-toggle]");
      expect(toggle.querySelector("[data-still-own]")).toBeNull();
      fireEvent.click(toggle);
      expect(corner.hasAttribute("data-lies")).toBe(true);
      expect(toggle.querySelector("[data-still-own]")).not.toBeNull();
    },
  );
});

describe("a phone held sideways in a window that stands", () => {
  /** How the phone lies, and whether the page itself is turned with it. */
  const lies = () => [laidNow().turn, pageTurned()];
  const standing = async (phone: string) => {
    page(390, 760, true);
    unkept = keepFrame();
    return running(phone);
  };

  it("lies on its side once it is open, the page as it stood", async () => {
    page(390, 760, true);
    unkept = keepFrame();
    const h = await runningPhone(LID, { mock: { tickMs: 20, skins: "communicator" } });
    expect(h.store.getState().phone?.status.pose).toBe(0);
    expect([lies(), document.querySelector("[data-laid]")]).toEqual([[0, false], null]);
    await pose(h, 1);
    expect(lies()).toEqual([90, false]);
    // its top to the page's left, and nothing of the page's own in what is turned
    expect(one("[data-laid]")).toHaveAttribute("data-laid", "right");
    expect(one("[data-laid]")).toContainElement(document.querySelector<HTMLElement>("[data-phone-keys]"));
    expect(one("[data-laid]")).not.toContainElement(one("[data-phone-controls]"));
  });

  it("has its places from the first as with the bar hidden, and none moves by what its arrow is elsewhere", async () => {
    const root = document.documentElement.style;
    root.setProperty("--spacing-target", "44px");
    root.setProperty("--spacing", "4px");
    invalidateTokens();
    forgetTab();
    // the page's height, which the tab takes from, is what limits the display here
    page(430, 739, true);
    unkept = keepFrame();
    const h = await running(FRONT);
    act(() => {
      h.store.getState().showAs("large");
    });
    const places = () =>
      [one("[data-phone-scroll]"), key("home"), key("menu")].map(({ style: s }) => [s.left, s.top, s.width, s.height]);
    const seen = (...as: Parameters<typeof tabDrawn>) => {
      act(() => {
        tabDrawn(...as);
      });
      return places();
    };
    const first = places();
    // drawn at a side of the page turned, then at the foot of this one, as wide and as deep as the theme has it
    expect(seen("right", 24, 51)).toEqual(first);
    expect(seen("foot", 44, 24)).toEqual(first);
    // another size there counts
    expect(seen("foot", 60, 24)).not.toEqual(first);
    root.removeProperty("--spacing-target");
    root.removeProperty("--spacing");
    invalidateTokens();
    forgetTab();
  });

  it("lies in a page that a person turns round: with it, the other way, and upright again as it lay", async () => {
    const h = await standing(FRONT);
    const turn = () => {
      act(() => {
        turnRound(h.store.getState());
      });
      return [...lies(), h.store.getState().pageTurn.side];
    };
    expect(lies()).toEqual([90, false]);
    // nothing of the phone moves on the glass as the page takes the turn over from it
    expect(turn()).toEqual([0, true, 90]);
    expect(turn()).toEqual([0, true, -90]);
    expect(turn()).toEqual([90, false, 90]);
  });

  it.each([LID, FRONT])("stands for who wants it upright, kept for the phone: %s", async (phone) => {
    const h = await standing(phone);
    expect(lies()).toEqual([90, false]);
    act(() => {
      h.store.getState().setUpright(true);
    });
    expect(lies()).toEqual([0, false]);
    // the large display is what an upright phone starts with, whatever one that lies does
    expect([shown(), h.store.getState().shownNow]).toEqual(["upright", "large"]);
    expect(JSON.parse(h.deps.stored.get(UPRIGHT_KEY) ?? "{}")).toEqual({ [phone]: true });
    // what the page shows is another choice, and stays the person's as the phone lies again
    act(() => {
      h.store.getState().showAs("whole");
    });
    expect([shown(), ...lies()]).toEqual([null, 0, false]);
    act(() => {
      h.store.getState().setUpright(false);
    });
    expect([shown(), ...lies()]).toEqual([null, 90, false]);
    expect(JSON.parse(h.deps.stored.get(UPRIGHT_KEY) ?? "{}")).toEqual({});
  });

  it("has names of its own on the command keys, whatever the display shows, or its words for who wants them", async () => {
    const h = await standing(LID);
    act(() => {
      h.store.getState().setUpright(true);
    });
    expect(shown()).toBe("upright");
    const command = () => [1, 2, 3, 4].map((n) => key(`cba${String(n)}`));
    const words = () => command().map((k) => [k.textContent, k.querySelector("canvas") !== null]);
    const named = [1, 2, 3, 4].map((n) => [`Command ${String(n)}`, false]);
    expect(words()).toEqual(named);
    // and these alone press them: no place on the display does
    expect(document.querySelector('[data-phone-keys] [data-look="word"]')).toBeNull();
    expect(command().map((k) => k.getAttribute("aria-label"))).toEqual(
      [1, 2, 3, 4].map((n) => `Command button ${String(n)}`),
    );
    act(() => {
      h.store.getState().setCommandWords(true);
    });
    expect(words()).toEqual(named.map(() => ["", true]));
    expect(JSON.parse(h.deps.stored.get(COMMAND_WORDS_KEY) ?? "{}")).toEqual({ [LID]: true });
    act(() => {
      h.store.getState().setCommandWords(false);
    });
    expect(words()).toEqual(named);
    expect(JSON.parse(h.deps.stored.get(COMMAND_WORDS_KEY) ?? "{}")).toEqual({});
  });

  it("stands with its page from a form's first field on until the form is gone, whatever has the keyboard", async () => {
    const h = await standing(LID);
    act(() => {
      turnRound(h.store.getState());
      h.store.getState().openDialog("sms");
    });
    const form = await screen.findByRole("dialog");
    // no field has the keyboard before it is tapped: the page keeps lying
    expect(pageTurned()).toBe(true);
    const field = form.querySelector<HTMLElement>("textarea, input");
    if (field === null) throw new Error("no field");
    act(() => {
      field.focus();
    });
    expect(pageTurned()).toBe(false);
    act(() => {
      within(form).getAllByRole("button")[0]?.focus();
    });
    expect(pageTurned()).toBe(false);
    act(() => {
      h.store.getState().closeDialog();
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(pageTurned()).toBe(true);
    });
  });

  it("leaves the page standing once it is gone", async () => {
    const h = await standing(FRONT);
    act(() => {
      turnRound(h.store.getState());
    });
    expect(pageTurned()).toBe(true);
    act(() => {
      h.store.getState().closePhone();
    });
    await waitFor(() => {
      expect(lies()).toEqual([0, false]);
    });
  });
});

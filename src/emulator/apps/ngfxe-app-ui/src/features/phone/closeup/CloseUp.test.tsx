// SPDX-License-Identifier: MPL-2.0
// A phone held sideways, close up (`./CloseUp.tsx`), on the demo communicator and the demo phone of one wide display:
// how it is chosen and kept, what its keys send, the page's own controls beside them, and how the page lies while a
// form is open over it. Where everything stands is `../../../model/skin/closeUp.test.ts`'s.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { askFrame, keepFrame, pageTurned, UPRIGHT } from "@ngfxe/ui-kit/frame";
import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { CLOSE_UP_KEY, TURN_KEY } from "../../../store/ui";

const LID = "phone:communicator";
const FRONT = "phone:wide";

/** The test page's window, and whether its pointer is a finger alone. */
function page(width: number, height: number, finger = false): void {
  const answers: Record<string, boolean> = finger
    ? { "(hover: hover)": false, "(pointer: coarse)": true, "(any-pointer: fine)": false }
    : {};
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
    const list = real(q);
    const small = window.innerWidth < 640 || (finger && window.innerHeight < 500);
    const answer = q.startsWith("(max-width: 639.98px)") ? small : answers[q];
    Object.defineProperty(list, "matches", { get: () => answer ?? real(q).matches });
    return list;
  });
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({ width, height });
}

const running = (key: string, kept: Record<string, string> = {}) =>
  runningPhone(key, { mock: { tickMs: 20, skins: key === LID ? "communicator" : "wide" }, kept });

const shown = () => document.querySelector("[data-close-up]")?.getAttribute("data-close-up") ?? null;
const key = (name: string): HTMLElement => {
  const all = document.querySelectorAll<HTMLElement>(`[data-phone-keys] [data-key="${name}"]`);
  const el = [...all].find((k) => k.getAttribute("role") === "button");
  if (el === undefined) throw new Error(`no key ${name}`);
  return el;
};
const tool = (id: string): HTMLElement => {
  const el = document.querySelector<HTMLElement>(`[data-tool="${id}"]`);
  if (el === null) throw new Error(`no control ${id}`);
  return el;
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
/** A click of the mouse on a key. */
const click = (name: string) => {
  fireEvent.pointerDown(key(name), { button: 0, buttons: 1, pointerId: 1, pointerType: "mouse" });
  fireEvent.pointerUp(key(name), { button: 0, buttons: 0, pointerId: 1, pointerType: "mouse" });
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
  it("is whole or its display large, chosen in the bar and in the View menu, and kept", async () => {
    page(1440, 900);
    const h = await running(LID);
    const user = userEvent.setup();
    const bar = document.querySelector<HTMLElement>("[data-shown-as]");
    if (bar === null) throw new Error("no switch");
    await user.click(within(bar).getByRole("radio", { name: /large/i }));
    expect(shown()).toBe("drawn");
    expect(JSON.parse(h.deps.stored.get(CLOSE_UP_KEY) ?? "{}")).toEqual({ [LID]: "drawn" });
    // the size is the page's then: its control stands where it was, off
    expect(screen.getByRole("button", { name: "Size: Fit" })).toBeDisabled();
    await user.click(within(bar).getByRole("radio", { name: /whole/i }));
    expect(shown()).toBeNull();
    expect(screen.getByRole("button", { name: /^Size: / })).toBeEnabled();
  });

  it("leaves the keyboard with the button that changed the view by it, and has it after a click", async () => {
    page(1440, 900);
    await running(LID, { [CLOSE_UP_KEY]: `{"${LID}":"drawn"}` });
    const user = userEvent.setup();
    const lid = () => {
      const button = document.querySelector<HTMLElement>("[data-pose-switch]");
      if (button === null) throw new Error("no button for the lid");
      return button;
    };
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

  it("has no choice of it closed, nor for a phone of another kind", async () => {
    page(1440, 900);
    const h = await running(LID, { [CLOSE_UP_KEY]: `{"${LID}":"drawn"}` });
    expect(shown()).toBe("drawn");
    act(() => {
      h.store.getState().setPose(1);
    });
    expect(shown()).toBeNull();
    expect(document.querySelector("[data-shown-as]")).toBeNull();
  });

  it("is what it always was for a phone held upright", async () => {
    page(1440, 900);
    const h = await runningPhone("phone:everyday");
    expect([shown(), document.querySelector("[data-shown-as]"), h.store.getState().arrangementShown]).toEqual([
      null,
      null,
      null,
    ]);
  });
});

describe("the keys of a close up", () => {
  const large = () => running(LID, { [CLOSE_UP_KEY]: `{"${LID}":"drawn"}` });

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
      h.store.getState().setArrangement(LID, "whole");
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

describe("a phone held sideways in a phone's window", () => {
  it("has the page's controls among its keys and no bar, the letters behind one of them", async () => {
    page(844, 390, true);
    await running(LID);
    const user = userEvent.setup();
    expect(shown()).toBe("drawn");
    expect(document.querySelector("[data-status-line]")).toBeNull();
    expect(["view", "lid", "app", "letters"].map((id) => tool(id).textContent)).toEqual([
      "View",
      "Close lid",
      "App",
      "Letters",
    ]);
    expect(document.querySelector('[data-key="kb-q"]')).toBeNull();
    await user.click(tool("letters"));
    expect(tool("letters")).toHaveTextContent("Keys");
    expect(key("kb-q")).toBeInTheDocument();
  });

  it("offers its ways in the View sheet, the upright one only where a page stands", async () => {
    page(844, 390, true);
    const h = await running(LID);
    const user = userEvent.setup();
    await user.click(tool("view"));
    const ways = await screen.findByRole("radiogroup", { name: "Shown as" });
    expect(
      within(ways)
        .getAllByRole("radio")
        .map((b) => b.textContent),
    ).toEqual(["Large keys", "Whole phone"]);
    await user.click(within(ways).getByRole("radio", { name: "Whole phone" }));
    expect(shown()).toBeNull();
    expect(h.store.getState().arrangements).toEqual({ [LID]: "whole" });
    // the whole phone has them in a column beside it
    expect(document.querySelector("[data-rail]")).not.toBeNull();
    expect(["view", "lid", "app"].map((id) => tool(id).textContent)).toEqual(["View", "Close lid", "App"]);
  });

  it("closes to the phone it is then, held upright", async () => {
    page(844, 390, true);
    const h = await running(LID);
    const user = userEvent.setup();
    await user.click(tool("lid"));
    expect(h.store.getState().phone?.pose).toBe(1);
    expect(shown()).toBeNull();
  });
});

describe("the page under a phone held sideways, in a window that stands", () => {
  const standing = async (phone: string, kept: Record<string, string> = {}) => {
    page(390, 760, true);
    unkept = keepFrame();
    return running(phone, { [TURN_KEY]: "1", ...kept });
  };

  it.each([LID, FRONT])("lies turned, and stands for who wants it upright: %s", async (phone) => {
    const h = await standing(phone);
    expect(pageTurned()).toBe(true);
    act(() => {
      h.store.getState().setArrangement(phone, "upright");
    });
    expect(pageTurned()).toBe(false);
    expect(shown()).toBe("upright");
    act(() => {
      h.store.getState().setArrangement(phone, "drawn");
    });
    expect(pageTurned()).toBe(true);
  });

  it("stands from a form's first field on until the form is gone, whatever has the keyboard", async () => {
    const h = await standing(LID);
    act(() => {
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

  it("stands again once the phone is gone", async () => {
    const h = await standing(FRONT);
    expect(pageTurned()).toBe(true);
    act(() => {
      h.store.getState().closePhone();
    });
    await waitFor(() => {
      expect(pageTurned()).toBe(false);
    });
  });
});

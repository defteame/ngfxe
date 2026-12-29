// SPDX-License-Identifier: MPL-2.0
// The computer's names on the demo phones while the Keyboard section is open, and the status bar's line for who first
// reaches a phone's keyboard on a computer.

import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { runningPhone } from "../../../test/app";
import { type Harness, setWindowWidth } from "../../../test/harness";

const names = () => [...document.querySelectorAll<HTMLElement>("[data-key-label]")];
const said = (): Record<string, string> =>
  Object.fromEntries(names().map((n) => [n.dataset.keyLabel ?? "", n.textContent] as const));
const hint = () => document.querySelector("[data-hint]")?.textContent ?? "";

async function communicator(): Promise<Harness> {
  setWindowWidth(1440, { resize: false });
  return runningPhone("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
}
/** The page's own state changed, as its menus and buttons change it. */
const change = (h: Harness, to: (s: ReturnType<Harness["store"]["getState"]>) => void) => {
  act(() => {
    to(h.store.getState());
  });
};

afterEach(() => {
  setWindowWidth(1024, { resize: false });
});

describe("the computer's names on the phone", () => {
  it("are there while the Keyboard section is open, for the keys reached in the phone's position", async () => {
    const h = await communicator();
    expect(names()).toEqual([]);
    change(h, (s) => {
      s.setMenu(true, "keyboard");
    });
    // closed: a telephone's keys
    await waitFor(() => {
      expect(said()).toMatchObject({ lsk: "F1", rsk: "F2" });
    });
    expect(Object.keys(said()).filter((k) => k.startsWith("cba"))).toEqual([]);
    change(h, (s) => {
      s.setPose(1);
    });
    await waitFor(() => {
      expect(said()).toMatchObject({ cba1: "F1", cba4: "F4", "kb-func": "Right Alt", "kb-menu": "F10" });
    });
    expect(said()).not.toHaveProperty("lsk");
    // no "A" on the A, none on Caps; the list is a screen reader's
    expect(said()).not.toHaveProperty("kb-a");
    expect(said()).not.toHaveProperty("kb-caps");
    expect(document.querySelector("[data-key-names]")).toHaveAttribute("aria-hidden", "true");
    // another section, and the menu closed: all gone
    change(h, (s) => {
      s.setMenu(true, "actions");
    });
    expect(names()).toEqual([]);
    change(h, (s) => {
      s.setMenu(true, "keyboard");
    });
    expect(names().length).toBeGreaterThan(0);
    change(h, (s) => {
      s.setMenu(false);
    });
    expect(names()).toEqual([]);
  });
});

describe("the line for a phone's keyboard on a computer", () => {
  const LINE = "Type on your keyboard. F1 to F4 are the buttons beside the display.";

  it("stands in the status bar from the first opening until a key is typed, once in a browser", async () => {
    const h = await communicator();
    expect(hint()).not.toContain("Type on your keyboard");
    change(h, (s) => {
      s.setPose(1);
    });
    await waitFor(() => {
      expect(hint()).toContain(LINE);
    });
    // the key under the pointer goes before it
    const desk = screen.getByRole("button", { name: "Desk key" });
    fireEvent.pointerEnter(desk);
    expect(hint()).toMatch(/^Desk/);
    fireEvent.pointerLeave(desk);
    expect(hint()).toContain(LINE);
    fireEvent.keyDown(screen.getByRole("application", { name: /the phone/i }), { code: "KeyA", key: "a" });
    await waitFor(() => {
      expect(hint()).not.toContain("Type on your keyboard");
    });
    expect(h.store.getState().used.typed).toBe(true);
    change(h, (s) => {
      s.setPose(0);
    });
    change(h, (s) => {
      s.setPose(1);
    });
    expect(hint()).not.toContain("Type on your keyboard");
  });

  it("leads to all the keys", async () => {
    const h = await communicator();
    change(h, (s) => {
      s.setPose(1);
    });
    await userEvent.setup().click(await screen.findByRole("button", { name: "All keys" }));
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "keyboard" });
    expect(hint()).not.toContain("Type on your keyboard");
  });
});

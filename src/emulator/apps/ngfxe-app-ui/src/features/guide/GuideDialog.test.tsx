// SPDX-License-Identifier: MPL-2.0
// The quick guide where it is asked for: Home's bar's Guide, a running phone's bar and its Help menu, the palette. Its
// parts under their heads, its links out in a new tab, the focus on its text's top as it opens and back to whoever
// opened it as it closes (Escape, ×), else to the running phone; in the desktop app, its own words of where the phones
// are kept.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { App } from "../../app/App";
import { GUIDE_URL, PHONES_URL } from "../../model/guide/quickGuide";
import { renderIn, started } from "../../test/harness";
import { runningPhone } from "../../test/app";

afterEach(() => {
  delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
});

/** The guide's dialog, once open. */
const guide = () => screen.findByRole("dialog", { name: "Quick guide" });

describe("the quick guide", () => {
  it("opens from Home's bar: its parts under their heads, its links out, the focus on its title and back", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    const user = userEvent.setup();
    const button = within(screen.getByRole("banner")).getByRole("button", { name: "Quick guide" });
    await user.click(button);
    const dialog = await guide();
    expect(h.store.getState().dialog).toBe("guide");
    expect(dialog).toHaveAccessibleDescription("What ngfxe is and how to use it.");
    // the focus on its text's top, named as the guide, so it reads from there
    const text = within(dialog).getByRole("document", { name: "Quick guide" });
    await waitFor(() => {
      expect(document.activeElement).toBe(text);
    });
    expect(within(dialog).getByRole("heading", { level: 2, name: "Quick guide" })).toBeInTheDocument();
    // its parts, each a region named by its head
    expect(
      within(dialog)
        .getAllByRole("heading", { level: 3 })
        .map((x) => x.textContent),
    ).toEqual([
      "What ngfxe is",
      "What you need",
      "Starting a phone",
      "The DSP",
      "Calls, messages and the internet",
      "Java apps",
      "Keeping your work",
      "Keys",
      "More",
    ]);
    const needs = within(dialog).getByRole("region", { name: "What you need" });
    expect(needs).toHaveTextContent("opens but never runs or installs");
    // the demo's phones, from its table
    expect(needs).toHaveTextContent("The phones it runs: Demo Phone and Photo Phone.");
    expect(within(dialog).getByRole("region", { name: "Keeping your work" })).toHaveTextContent(
      "Your phones are kept in this browser",
    );
    expect(within(dialog).getByRole("region", { name: "Keys" })).toHaveTextContent("Keyboard map (Alt+Shift+K)");
    // the guide and the phones' page, in a new tab
    const more = within(dialog).getByRole("region", { name: "More" });
    for (const [name, href] of [
      ["The guide", GUIDE_URL],
      ["The phones' page", PHONES_URL],
    ] as const) {
      const link = within(more).getByRole("link", { name });
      expect(link).toHaveAttribute("href", href);
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noreferrer");
    }
    // Escape closes it, the keyboard back on Guide
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().dialog).toBeNull();
    await waitFor(() => {
      expect(document.activeElement).toBe(button);
    });
  });

  it("opens from a running phone's Help menu, first in it, and gives the keyboard back to the phone", async () => {
    const h = await runningPhone();
    const user = userEvent.setup();
    const help = screen.getByRole("menuitem", { name: "Help" });
    await user.click(help);
    const menu = await screen.findByRole("menu", { name: "Help" });
    const [first] = within(menu).getAllByRole("menuitem");
    if (first === undefined) throw new Error("an empty Help menu");
    expect(first).toHaveAccessibleName("Quick guide");
    await user.click(first);
    const dialog = await guide();
    await waitFor(() => {
      expect(document.activeElement).toBe(within(dialog).getByRole("document", { name: "Quick guide" }));
    });
    // the menu, left by the mouse on its way out, takes the keyboard once more: back to the text
    act(() => {
      help.focus();
    });
    expect(document.activeElement).toBe(within(dialog).getByRole("document", { name: "Quick guide" }));
    // its ×
    const [x] = within(dialog).getAllByRole("button", { name: "Close" }).reverse();
    if (x === undefined) throw new Error("no Close");
    await user.click(x);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().dialog).toBeNull();
    await waitFor(() => {
      expect(document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    });
    // the menu opened and its row chosen by the keyboard: back to its title
    act(() => {
      help.focus();
    });
    await user.keyboard("{Enter}");
    await screen.findByRole("menu", { name: "Help" });
    await user.keyboard("{Home}{Enter}");
    await guide();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(help);
    });
  });

  it("opens from a running phone's bar too, and from the palette, after which the keyboard goes back to the phone", async () => {
    const h = await runningPhone();
    const user = userEvent.setup();
    await user.click(within(screen.getByRole("banner")).getByRole("button", { name: "Quick guide" }));
    await guide();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    });
    // the palette's: its row gone with it, so the phone
    act(() => {
      h.store.getState().setPalette(true);
    });
    await user.click(await screen.findByRole("option", { name: "Quick guide" }));
    await guide();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    });
  });

  it("opens from Home's palette, under Help", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    act(() => {
      h.store.getState().setPalette(true);
    });
    const user = userEvent.setup();
    const option = await screen.findByRole("option", { name: "Quick guide" });
    expect(option.closest("[cmdk-group]")).toHaveAttribute("data-value", "Help");
    await user.click(option);
    expect(await guide()).toBeInTheDocument();
  });

  it("says in the desktop app that the phones are kept on this computer", async () => {
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Start new" });
    act(() => {
      h.store.getState().openDialog("guide");
    });
    const keep = within(await guide()).getByRole("region", { name: "Keeping your work" });
    expect(keep).toHaveTextContent("Your phones are kept on this computer, in ngfxe's data folder.");
    expect(keep).not.toHaveTextContent("browser");
  });
});

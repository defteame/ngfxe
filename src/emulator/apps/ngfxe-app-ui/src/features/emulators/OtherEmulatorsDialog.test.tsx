// SPDX-License-Identifier: MPL-2.0
// *Try other projects* where it is asked for: Home's bar, a running phone's bar and its Help menu, the Settings menu
// where a bar has no room, the palette. Its dialog, the kit's small one: a card for each emulator, its name and whose
// it is, what it runs, and its site (the card's main button) and its source (a link's look), each a new tab named whole
// for a screen reader (the system's browser from the desktop app); the focus inside as it opens and kept there, and
// back to whoever opened it as it closes, else to the running phone.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { DCT3_EMULATOR, DCT3_SOURCE } from "@ngfxe/brand/project";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";
import { App } from "../../app/App";
import { runningPhone } from "../../test/app";
import { renderIn, started } from "../../test/harness";
import { ThemeMenu } from "../theme";
import { OtherEmulatorsDialog } from "./OtherEmulatorsDialog";

afterEach(() => {
  delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
});

/** The dialog, once open. */
const dialog = () => screen.findByRole("dialog", { name: "Other projects" });

/** Waits for the dialog to be gone. */
const closed = () =>
  waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });

/** Home, with its list shown. */
async function home() {
  const h = await started();
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Start new" });
  return h;
}

describe("Try other projects", () => {
  it("opens from Home's bar: a card for the DCT-3 emulator, its site and its source each a button to a new tab, named whole", async () => {
    const h = await home();
    const user = userEvent.setup();
    const button = within(screen.getByRole("banner")).getByRole("button", { name: "Try other projects" });
    await user.click(button);
    const d = await dialog();
    expect(h.store.getState().dialog).toBe("emulators");
    expect(d).toHaveAccessibleDescription("By the amazing community");
    // the kit's small dialog
    expect(d).toHaveClass("max-w-md");
    // opened by a pointer: the dialog itself takes the focus, no ring on a link a click never asked for
    await waitFor(() => {
      expect(d.contains(document.activeElement)).toBe(true);
    });
    // one card, in a list, named by its heading: the name, whose it is, then what it runs
    const cards = within(d).getAllByRole("listitem");
    expect(cards).toHaveLength(1);
    const card = within(d).getByRole("article", { name: "DCT-3 emulator" });
    expect(card).toHaveAttribute("data-slot", "card");
    const name = within(card).getByRole("heading", { level: 3, name: "DCT-3 emulator" });
    expect(name.nextElementSibling).toHaveTextContent(/^by djr-747$/);
    expect(name.nextElementSibling).toHaveClass("text-note", "whitespace-nowrap", "text-muted-foreground");
    expect(card).toHaveTextContent("Nokia's DCT-3 phones, in your browser");
    // the site, the main button (outline), and the source, a link drawn back by its padding (where it stands under
    // the site, its words line up with the card's): each its words alone, no arrow, a new tab, its whole name holding
    // its words and saying whose it is and how it opens
    const site = within(card).getByRole("link", {
      name: "Open retro-phone.com, the DCT-3 emulator's site (opens in a new tab)",
    });
    expect(site).toHaveTextContent(/^Open retro-phone\.com$/);
    expect(site).toHaveAttribute("href", DCT3_EMULATOR);
    expect(site).toHaveAttribute("data-variant", "outline");
    const source = within(card).getByRole("link", { name: "DCT-3 emulator's source on GitHub (opens in a new tab)" });
    expect(source).toHaveTextContent(/^Source on GitHub$/);
    expect(source).toHaveAttribute("href", DCT3_SOURCE);
    // the source a link's look (its underline), so it reads as one to press with no arrow and no hover on a phone
    expect(source).toHaveAttribute("data-variant", "link");
    expect(source).toHaveClass("underline", "-ml-3");
    // the two side by side where they fit, a step apart less the pull; else the source 8 px under the site, its foot
    // drawn back by its own room under its words
    expect(source.parentElement).toHaveClass("flex-wrap", "items-start", "gap-x-5", "gap-y-2");
    expect(source).toHaveClass("-mb-[calc((var(--spacing-control-sm)-var(--text-body--line-height))/2)]");
    for (const link of [site, source]) {
      expect(link).toHaveAttribute("data-size", "sm");
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noreferrer");
      expect(link.querySelector("svg")).toBeNull();
    }
    expect(within(d).getAllByRole("link")).toHaveLength(2);
    // Escape closes it, the keyboard back on the button
    await user.keyboard("{Escape}");
    await closed();
    expect(h.store.getState().dialog).toBeNull();
    await waitFor(() => {
      expect(document.activeElement).toBe(button);
    });
  });

  it("opens by the keyboard with the focus inside, on its Close; Tab goes through its links and stays inside, and the keyboard goes back", async () => {
    await home();
    const user = userEvent.setup();
    const button = within(screen.getByRole("banner")).getByRole("button", { name: "Try other projects" });
    act(() => {
      button.focus();
    });
    await user.keyboard("{Enter}");
    const d = await dialog();
    // the kit's dialog under the keyboard: its first control that is no link (Radix's rule), its Close
    await waitFor(() => {
      expect(d.contains(document.activeElement)).toBe(true);
    });
    expect(document.activeElement).toHaveAccessibleName("Close");
    // Tab reaches the site, then the source, never leaving the dialog
    const site = within(d).getByRole("link", { name: /^Open retro-phone\.com/ });
    const source = within(d).getByRole("link", { name: /^DCT-3 emulator's source on GitHub/ });
    const reached: Element[] = [];
    for (let i = 0; i < 6; i++) {
      await user.tab();
      if (document.activeElement !== null) reached.push(document.activeElement);
      expect(d.contains(document.activeElement)).toBe(true);
    }
    const at = reached.indexOf(site);
    expect(at).toBeGreaterThanOrEqual(0);
    expect(reached[at + 1]).toBe(source);
    await user.keyboard("{Escape}");
    await closed();
    await waitFor(() => {
      expect(document.activeElement).toBe(button);
    });
  });

  it("opens from the Settings menu where a bar has no room, and gives the keyboard back to the menu's button", async () => {
    const h = await started();
    renderIn(
      h,
      <ThemeProvider>
        <TooltipProvider>
          <ThemeMenu links={{ guide: false, credits: false, site: null, source: false, emulators: true }} />
          <OtherEmulatorsDialog />
        </TooltipProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    const settings = screen.getByRole("button", { name: "Settings" });
    await user.click(settings);
    const menu = await screen.findByRole("menu");
    await user.click(within(menu).getByRole("menuitem", { name: "Try other projects" }));
    const d = await dialog();
    expect(within(d).getAllByRole("link")).toHaveLength(2);
    await user.keyboard("{Escape}");
    await closed();
    await waitFor(() => {
      expect(document.activeElement).toBe(settings);
    });
  });

  it("opens from a running phone's bar and its Help menu, and from the palette (the phone gets the keyboard back from both)", async () => {
    const h = await runningPhone();
    const user = userEvent.setup();
    const button = within(screen.getByRole("banner")).getByRole("button", { name: "Try other projects" });
    // its long words go first on a running phone's bar, the link whole (under a 108 rem bar: its Help menu has it), so
    // the phone's name keeps its room and its place at the window's centre; Privacy never by width
    expect(button).toHaveClass("@max-[108rem]:hidden");
    expect(within(screen.getByRole("banner")).getByRole("button", { name: "Privacy" }).className).not.toMatch(/hidden/);
    await user.click(button);
    await dialog();
    await user.keyboard("{Escape}");
    await closed();
    await waitFor(() => {
      expect(document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    });
    button.focus();
    await user.keyboard("{Enter}");
    await dialog();
    await user.keyboard("{Escape}");
    await closed();
    await waitFor(() => {
      expect(document.activeElement).toBe(button);
    });
    // Help: the last item, after the roadmap
    const help = screen.getByRole("menuitem", { name: "Help" });
    await user.click(help);
    const menu = await screen.findByRole("menu", { name: "Help" });
    const last = within(menu).getAllByRole("menuitem").at(-1);
    expect(last).toHaveAccessibleName("Try other projects");
    if (last === undefined) throw new Error("an empty Help menu");
    await user.click(last);
    const d = await dialog();
    const [x] = within(d).getAllByRole("button", { name: "Close" }).reverse();
    if (x === undefined) throw new Error("no Close");
    await user.click(x);
    await closed();
    await waitFor(() => {
      expect(document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    });
    // the palette's: its row gone with it, so the phone
    act(() => {
      h.store.getState().setPalette(true);
    });
    const option = await screen.findByRole("option", { name: "Try other projects" });
    expect(option.closest("[cmdk-group]")).toHaveAttribute("data-value", "Help");
    await user.click(option);
    await dialog();
    await user.keyboard("{Escape}");
    await closed();
    await waitFor(() => {
      expect(document.activeElement?.matches("[data-phone-keys]")).toBe(true);
    });
  });

  it("opens from Home's palette, under Help", async () => {
    const h = await home();
    act(() => {
      h.store.getState().setPalette(true);
    });
    const user = userEvent.setup();
    const option = await screen.findByRole("option", { name: "Try other projects" });
    expect(option.closest("[cmdk-group]")).toHaveAttribute("data-value", "Help");
    await user.click(option);
    expect(await dialog()).toBeInTheDocument();
  });

  it("says in the desktop app that its links open in your browser", async () => {
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const h = await home();
    act(() => {
      h.store.getState().openDialog("emulators");
    });
    const d = await dialog();
    // a new window, which the desktop app's window hands to the system's browser
    for (const name of [
      "Open retro-phone.com, the DCT-3 emulator's site (opens in your browser)",
      "DCT-3 emulator's source on GitHub (opens in your browser)",
    ]) {
      expect(within(d).getByRole("link", { name })).toHaveAttribute("target", "_blank");
    }
  });
});

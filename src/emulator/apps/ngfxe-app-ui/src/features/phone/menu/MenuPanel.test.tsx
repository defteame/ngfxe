// SPDX-License-Identifier: MPL-2.0
// The running phone's menu on the demo core, in the desktop's shell: its rail at the stage's left and the panel beside
// it (Actions on a fresh profile), the panel's surfaces, the rail's keys, a section asked for from elsewhere shown with
// the keyboard's focus on its body, the connectors as a group of Actions, and the panel as a sheet on a narrower
// window.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import theme from "@ngfxe/theme-default";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "../../../app/App";
import { createMockCore } from "../../../core/mock";
import { AppProvider } from "../../../store/context";
import { createAppStore, MENU_SECTIONS, menuSections } from "../../../store/store";
import { fakeDeps, running, setWindowWidth } from "../../../test/harness";
import { SECTIONS, sectionsShown } from "../registry/sections";
import { runningPhone } from "../../../test/app";

/** The demo phone running, held still: no reports or frames of its own between a test's steps, each report a test's
 *  own command's (a section drawn again 50 times a second slowed a loaded run past its timeout). */
const phone = (key = "dies/ab12-0100/r3/final.nor") => runningPhone(key, { mock: { tickMs: 20, still: true } });

/** An element that is there (a test's: it throws where a cast would hide a miss). */
function must<T extends Element>(el: T | null | undefined): T {
  if (!el) throw new Error("no such element");
  return el;
}

/** A number that was found. */
function must2(v: number | undefined): number {
  if (v === undefined) throw new Error("no such value");
  return v;
}

const NAMES = ["Actions", "Phone content", "Configuration", "Keyboard", "Snapshots", "Status", "Logs"];

/** The rail. */
function rail(): HTMLElement {
  return screen.getByRole("navigation", { name: "Menu sections" });
}

/** The rail's section icons, top to bottom. */
function icons(): HTMLElement[] {
  return [...rail().querySelectorAll<HTMLElement>("button[data-section]")];
}

/** The icon the rail marks (the section the panel shows, or would). */
function marked(): string[] {
  return icons()
    .filter((b) => b.getAttribute("aria-current") === "true")
    .map((b) => b.getAttribute("aria-label") ?? "");
}

/** The section the panel shows: its head's words and its body's name; none where the panel is hidden. */
function shown(): string | null {
  const panel = document.querySelector<HTMLElement>('[data-menu="expanded"]');
  if (!panel) return null;
  const body = must(panel.querySelector<HTMLElement>("[data-section-body]"));
  const head = must(panel.querySelector<HTMLElement>('[data-slot="panel-header"]'));
  expect(head.textContent).toBe(body.getAttribute("aria-label"));
  return body.getAttribute("aria-label");
}

afterEach(() => {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: 1024 });
});

describe("the menu's rail and panel", () => {
  it("stands before the stage — at its left — the rail's icons in the sections' order, the panel at Actions", async () => {
    const h = await phone();
    // (the developer's, an eighth and the last, is the menu's only while the developer options are shown:
    // `../../developer/Developer.test.tsx`)
    expect(sectionsShown(false).map((s) => s.words)).toEqual(NAMES);
    expect(sectionsShown(false).map((s) => s.id)).toEqual([...menuSections(false)]);
    expect(SECTIONS.map((s) => s.id)).toEqual([...MENU_SECTIONS]);
    const menu = screen.getByRole("complementary", { name: "Menu" });
    const stage = screen.getByRole("application", { name: /the phone/i });
    // the menu comes first in the page, and so in the keyboard's order: the top bar, the rail, the panel, the stage
    expect(menu.compareDocumentPosition(stage) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(menu.parentElement?.firstElementChild).toBe(menu);
    expect(menu.firstElementChild).toBe(rail());
    expect(rail().nextElementSibling).toContainElement(must(menu.querySelector('[data-menu="expanded"]')));
    // the panel in the kit's slide, which brings it from under the rail
    expect(rail().nextElementSibling).toHaveAttribute("data-slot", "slide-panel");
    // the icons: named, their words their tooltips', the panel's toggle first
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual(NAMES);
    expect(icons().map((b) => b.textContent)).toEqual(Array(7).fill(""));
    expect(rail().querySelector("button")).toHaveAttribute("data-menu-toggle");
    expect(marked()).toEqual(["Actions"]);
    expect(shown()).toBe("Actions");
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "actions", sheetOpen: false });
    // the shown section is the panel's one region; no tab, no accordion's header
    expect(within(menu).getAllByRole("region")[0]).toHaveAttribute("data-section-body", "actions");
    expect(within(menu).queryByRole("tab")).toBeNull();
    expect(must(within(menu).getAllByRole("region")[0]).querySelector("[aria-expanded]")).toBeNull();
  });

  it("shows one section at a time: an icon shows its own", async () => {
    const h = await phone();
    const user = userEvent.setup();
    for (const name of ["Status", "Logs", "Configuration", "Keyboard", "Snapshots", "Actions"]) {
      await user.click(within(rail()).getByRole("button", { name }));
      expect(shown()).toBe(name);
      expect(marked()).toEqual([name]);
      // the shown body is the one body: the others are not drawn
      const bodies = [...document.querySelectorAll<HTMLElement>("[data-section-body]")];
      expect(bodies).toHaveLength(1);
      expect(screen.getByRole("region", { name })).toBe(bodies[0]);
    }
    expect(h.store.getState().menu.panelOpen).toBe(true);
  });

  it("opens each section at its top, and keeps a section's place while it stays open", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const scroller = () => must(document.querySelector<HTMLElement>('[data-menu="expanded"] [data-menu-scroll]'));
    await user.click(within(rail()).getByRole("button", { name: "Configuration" }));
    // (the test's page lays nothing out: the scroller's place, kept by hand)
    const config = scroller();
    let top = 0;
    Object.defineProperty(config, "scrollTop", {
      configurable: true,
      get: () => top,
      set: (v: number) => {
        top = v;
      },
    });
    config.scrollTop = 300;
    // a report that says something new of the phone draws the section again: its place stays
    const drawn = h.store.getState().phone?.status;
    act(() => {
      h.core.command({ cmd: "full_speed", on: true });
    });
    expect(h.store.getState().phone?.status).not.toBe(drawn);
    expect(scroller()).toBe(config);
    expect(scroller().scrollTop).toBe(300);
    // another section: a scroller of its own, at its top
    await user.click(within(rail()).getByRole("button", { name: "Keyboard" }));
    expect(shown()).toBe("Keyboard");
    expect(scroller()).not.toBe(config);
    expect(scroller().scrollTop).toBe(0);
  });

  it("has its section's name alone in the panel's head: no menu of its own", async () => {
    await phone();
    const user = userEvent.setup();
    for (const name of ["Snapshots", "Keyboard", "Actions"]) {
      await user.click(within(rail()).getByRole("button", { name }));
      const head = must(document.querySelector<HTMLElement>('[data-menu="expanded"] [data-slot="panel-header"]'));
      expect(head).toHaveTextContent(name);
      expect(within(head).queryByRole("button")).toBeNull();
    }
  });

  it("hides the panel at the marked icon and at the rail's toggle, and shows it again at the section it had", async () => {
    const h = await phone();
    const user = userEvent.setup();
    await user.click(within(rail()).getByRole("button", { name: "Keyboard" }));
    // the marked icon hides the panel; the rail stays, its icon still marked
    await user.click(within(rail()).getByRole("button", { name: "Keyboard" }));
    expect(shown()).toBeNull();
    expect(h.store.getState().menu).toMatchObject({ panelOpen: false, section: "keyboard" });
    expect(h.deps.stored.get("ngfxe.menu")).toBe("collapsed");
    expect(marked()).toEqual(["Keyboard"]);
    expect(within(rail()).getByRole("button", { name: "Keyboard" })).toHaveAttribute("data-variant", "ghost");
    // the toggle: expanded while the panel shows, no fill of its own beside the section's mark
    const toggle = within(rail()).getByRole("button", { name: "Show menu" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(toggle).not.toHaveAttribute("aria-pressed");
    await user.click(toggle);
    expect(shown()).toBe("Keyboard");
    expect(within(rail()).getByRole("button", { name: "Keyboard" })).toHaveAttribute("aria-current", "true");
    // the mark under it: the kit's, moving from one marked to the next
    expect(rail().querySelector('[data-slot="slide-mark"]')).not.toBeNull();
    await user.click(within(rail()).getByRole("button", { name: "Hide menu", expanded: true }));
    expect(shown()).toBeNull();
    // another icon shows the panel at its own section
    await user.click(within(rail()).getByRole("button", { name: "Status" }));
    expect(shown()).toBe("Status");
  });

  it("moves between its icons with Up and Down, Home and End, and shows one with Enter or Space", async () => {
    await phone();
    const user = userEvent.setup();
    const [actions, files, configuration, , , , logs] = icons();
    act(() => {
      actions?.focus();
    });
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(files);
    await user.keyboard("{End}");
    expect(document.activeElement).toBe(logs);
    // round the ends
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(actions);
    await user.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(logs);
    await user.keyboard("{Home}{ArrowDown}{ArrowDown}");
    expect(document.activeElement).toBe(configuration);
    // moving shows nothing; Enter shows the icon's section
    expect(shown()).toBe("Actions");
    await user.keyboard("{Enter}");
    expect(shown()).toBe("Configuration");
  });

  it("hidden with the pointer gives the keyboard back to the phone, hidden with the keyboard leaves it on the button", async () => {
    await phone();
    const user = userEvent.setup();
    const stage = must(document.querySelector<HTMLElement>("[data-phone-keys]"));
    // every section by its own icon, then the toggle
    for (const name of NAMES) {
      const icon = within(rail()).getByRole("button", { name });
      if (shown() !== name) await user.click(icon);
      expect(shown()).toBe(name);
      await user.click(icon);
      expect(shown()).toBeNull();
      expect(document.activeElement).toBe(stage);
      // shown with Enter the section has the keyboard: back to the icon, and Enter again
      for (const then of [name, null]) {
        act(() => {
          icon.focus();
        });
        await user.keyboard("{Enter}");
        expect(shown()).toBe(then);
      }
      expect(document.activeElement).toBe(icon);
    }
    const toggle = must(rail().querySelector<HTMLElement>("[data-menu-toggle]"));
    await user.click(toggle);
    await user.click(toggle);
    expect(shown()).toBeNull();
    expect(document.activeElement).toBe(stage);
    for (const key of ["{Enter}", " "]) {
      act(() => {
        toggle.focus();
      });
      await user.keyboard(key);
    }
    expect(shown()).toBeNull();
    expect(document.activeElement).toBe(toggle);
  });

  it("shows a section asked for from elsewhere, the keyboard on its body after a key, with the phone after a click", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const asked = async (name: string, by: "key" | "click" = "click") => {
      expect(shown()).toBe(name);
      await waitFor(() => {
        expect(by === "key" ? screen.getByRole("region", { name }) : screen.getByRole("application")).toHaveFocus();
      });
    };
    // the panel hidden first: each asking shows it
    const hidden = () => {
      act(() => {
        h.store.getState().setMenu(false);
      });
      expect(shown()).toBeNull();
    };
    hidden();
    // a menu of the menu bar
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    (await screen.findByRole("menuitem", { name: "Snapshots" })).focus();
    await user.keyboard("{Enter}");
    await asked("Snapshots", "key");
    // the window's shortcut (the core's `keymap` command)
    hidden();
    act(() => {
      h.store.getState().runCommand("keymap");
    });
    await asked("Keyboard", "key");
    hidden();
    await user.click(screen.getByRole("menuitem", { name: "Emulator" }));
    await user.click(await screen.findByRole("menuitem", { name: "Configuration" }));
    await asked("Configuration");
    // the configuration's own Keyboard map of a running phone
    await user.click(
      within(screen.getByRole("region", { name: "Configuration" })).getByRole("button", { name: /^Keyboard map$/ }),
    );
    await asked("Keyboard");
    expect(screen.queryByRole("dialog")).toBeNull();
    // an item of the status bar
    hidden();
    await user.click(must(document.querySelector<HTMLElement>("footer [data-dsp]")));
    await asked("Configuration");
    // Actions' Snapshots…
    await user.click(within(rail()).getByRole("button", { name: "Actions" }));
    await user.click(
      within(screen.getByRole("region", { name: "Actions" })).getByRole("button", { name: "Snapshots" }),
    );
    await asked("Snapshots");
    // the Keyboard section's Edit… is the editor's dialog still
    await user.click(within(rail()).getByRole("button", { name: "Keyboard" }));
    await user.click(within(screen.getByRole("region", { name: "Keyboard" })).getByRole("button", { name: /Edit…/ }));
    expect(await screen.findByRole("dialog", { name: "Edit keyboard map" })).toBeInTheDocument();
  });

  it("does not take the keyboard from the phone when the view is first drawn", async () => {
    await phone();
    expect(document.activeElement).toBe(screen.getByRole("application", { name: /the phone/i }));
  });

  it("tells the head from the body from a control: three surfaces, a line where the well begins", async () => {
    await phone();
    const menu = screen.getByRole("complementary", { name: "Menu" });
    // the rail, the panel and its head: the bar's surface — the menu's box none of its own (the stage's ground shows
    // in the panel's place until it stands there), the panel's edge its own (the chrome's hairline), moving with it
    expect(menu.className).not.toContain("bg-");
    expect(rail().className).toContain("bg-(--menu-bar)");
    expect(must(menu.querySelector('[data-menu="expanded"]')).className).toContain("bg-(--menu-bar)");
    expect(must(menu.querySelector("[data-panel-edge]")).className.split(/\s+/)).toContain("border-r");
    // the body: the kit's well surface under the head's one line, scrolling inside itself
    const region = screen.getByRole("region", { name: "Actions" });
    const well = must(region.querySelector<HTMLElement>("[data-menu-well]"));
    expect(well).toHaveAttribute("data-surface", "well");
    expect(region.className).not.toContain("box-shadow");
    const scroller = must(well.querySelector<HTMLElement>("[data-menu-scroll]"));
    expect(scroller.className).toContain("scroll-down");
    expect(scroller.className).toContain("[scrollbar-gutter:stable]");
    // a control the keyboard focuses at its edge scrolls clear of it, its ring whole
    expect(scroller).toHaveAttribute("data-focus-room");
    // its actions and connectors are rows (no surface of their own: no control's mark, the sheet's rule passes them by)
    const rows = region.querySelectorAll('[data-slot="row-button"]');
    expect(rows.length).toBeGreaterThanOrEqual(4);
    expect([...rows].filter((r) => r.hasAttribute("data-menu-control"))).toEqual([]);
    expect(within(region).getByRole("button", { name: /Screenshot/ })).toHaveAttribute("data-slot", "row-button");
    // the sheet: the well a step darker than the bar, the controls a step lighter than the well, in both themes
    const sheet = readFileSync(join(import.meta.dirname, "../../../styles/globals.css"), "utf8");
    // the theme's values, light and dark (each an OKLCH lightness)
    const tone = (name: "menu-bar" | "menu-well" | "menu-control") =>
      [theme.light[name], theme.dark[name]].map((v) => Number(/^oklch\(([0-9.]+) /.exec(v)?.[1]));
    const [barL, barD] = tone("menu-bar");
    const [wellL, wellD] = tone("menu-well");
    const [controlL, controlD] = tone("menu-control");
    expect(tone("menu-bar")).toHaveLength(2);
    for (const [bar, well2, control] of [
      [barL, wellL, controlL],
      [barD, wellD, controlD],
    ]) {
      // the design system's steps: chrome over the well, a raised control over it (each a step apart)
      expect(must2(bar) - must2(well2)).toBeGreaterThanOrEqual(0.015);
      expect(must2(control) - must2(well2)).toBeGreaterThanOrEqual(0.025);
    }
    // no second line where the well begins: the head's hairline alone (the kit's well draws its own ground)
    expect(sheet).not.toMatch(/\.menu-well \{[^}]*border-top/);
    expect(sheet).toMatch(
      /\.menu-well\[data-more-above\]::before,\s*\.menu-well\[data-more-below\]::after \{\s*opacity: 1;/,
    );
    // the controls' surface is the kit well's (its `--card`): the app's sheet selects no kit element there
    expect(sheet).not.toMatch(/\.menu-well[^{]*\[data-slot=/);
    // no fade over the body's own words any more
    expect(sheet).not.toContain("mask-image: linear-gradient");
  });

  it("keeps what a row draws past its pad from giving the section room to move sideways", async () => {
    await phone();
    const region = screen.getByRole("region", { name: "Actions" });
    const content = must(region.querySelector<HTMLElement>("[data-menu-content]"));
    // clipped, not hidden: a hidden side still scrolls as the keyboard goes to a control there
    expect(content.classList).toContain("overflow-x-clip");
  });

  it("shades an edge of the well that hides more, and none at an end: its sentinels as the browser sees them", async () => {
    // the browser's observer, played by hand: what it watches, in the scroller it was given
    const watched: {
      root: Element | null;
      targets: Element[];
      tell: (seen: { target: Element; isIntersecting: boolean }[]) => void;
    }[] = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        targets: Element[] = [];
        constructor(tell: (seen: { target: Element; isIntersecting: boolean }[]) => void, o: { root: Element | null }) {
          watched.push({ root: o.root, targets: this.targets, tell });
        }
        observe(el: Element) {
          this.targets.push(el);
        }
        disconnect() {
          this.targets.length = 0;
        }
      },
    );
    try {
      await phone();
      const region = screen.getByRole("region", { name: "Actions" });
      const well = must(region.querySelector<HTMLElement>("[data-menu-well]"));
      const scroller = must(well.querySelector<HTMLElement>("[data-menu-scroll]"));
      const io = watched.find((w) => w.root === scroller);
      if (!io) throw new Error("no observer on the menu's scroller");
      const [top, end] = io.targets;
      expect([top?.getAttribute("data-menu-edge"), end?.getAttribute("data-menu-edge")]).toEqual(["top", "end"]);
      const seen = (atTop: boolean, atEnd: boolean) => {
        act(() => {
          io.tell([
            { target: must(top), isIntersecting: atTop },
            { target: must(end), isIntersecting: atEnd },
          ]);
        });
        return [well.hasAttribute("data-more-above"), well.hasAttribute("data-more-below")];
      };
      expect(seen(true, false)).toEqual([false, true]);
      expect(seen(false, false)).toEqual([true, true]);
      expect(seen(false, true)).toEqual([true, false]);
      expect(must(well.parentElement)).toHaveAttribute("data-section-body", "actions");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("holds Status's rows, and Actions' own buttons run the menus' commands", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const menu = screen.getByRole("complementary", { name: "Menu" });
    await user.click(within(menu).getByRole("radio", { name: "Unlimited" }));
    expect(h.store.getState().phone?.status.fast).toBe(true);
    await user.click(within(menu).getByRole("button", { name: "Pause" }));
    expect(h.store.getState().phone?.status.paused).toBe(true);
    await user.click(within(rail()).getByRole("button", { name: "Status" }));
    const status = screen.getByRole("region", { name: "Status" });
    const phoneGroup = within(status).getByRole("region", { name: "Phone" });
    const terms = within(phoneGroup).getAllByRole("term");
    expect(terms.map((t) => t.textContent)).toEqual(
      expect.arrayContaining([
        "Power",
        "Screen light",
        "Keypad light",
        "Network",
        "Speed",
        "Machine time",
        "Steps",
        "DSP",
      ]),
    );
    // the DSP last, in the configuration's words
    expect(terms.at(-1)?.textContent).toBe("DSP");
    expect(terms.at(-1)?.nextElementSibling?.textContent).toMatch(/^(LLE|HLE) \(/);
  });
});

describe("the emulator's group of Actions", () => {
  it("has Pause as a button saying what it does: Pause while the phone runs, Resume while it is paused", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const group = within(screen.getByRole("region", { name: "Actions" })).getByRole("region", { name: "Emulator" });
    const pause = within(group).getByRole("button", { name: "Pause" });
    expect(pause).not.toHaveAttribute("aria-pressed");
    expect(within(group).queryByRole("switch")).toBeNull();
    await user.click(pause);
    expect(h.store.getState().phone?.status.paused).toBe(true);
    const resume = await within(group).findByRole("button", { name: /^Resume/ });
    expect(resume).toHaveTextContent("Paused");
    expect(resume.querySelector("svg")?.getAttribute("class")).toContain("lucide-play");
    await user.click(resume);
    expect(h.store.getState().phone?.status.paused).toBe(false);
    expect(await within(group).findByRole("button", { name: "Pause" })).toBeInTheDocument();
  });

  it("chooses the emulation speed, Realtime or Unlimited, Realtime first and chosen; the arrow keys move it", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const group = within(screen.getByRole("region", { name: "Actions" })).getByRole("region", { name: "Emulator" });
    const speed = within(group).getByRole("radiogroup", { name: "Speed" });
    const [realtime, unlimited] = within(speed).getAllByRole("radio");
    expect([realtime?.textContent, unlimited?.textContent]).toEqual(["Realtime", "Unlimited"]);
    expect(realtime).toHaveAttribute("aria-checked", "true");
    await user.click(must(unlimited));
    expect(h.store.getState().phone?.status.fast).toBe(true);
    expect(unlimited).toHaveAttribute("aria-checked", "true");
    // the click gave the keyboard to the phone, and Tab brings it here again
    expect(unlimited).not.toHaveFocus();
    must(unlimited).focus();
    // the arrow held as a person holds it (Radix moves the choice with the focus while an arrow is down)
    await user.keyboard("{ArrowLeft>}");
    await waitFor(() => {
      expect(h.store.getState().phone?.status.fast).toBe(false);
    });
    await user.keyboard("{/ArrowLeft}");
    expect(realtime).toHaveAttribute("aria-checked", "true");
  });
});

describe("the connectors, a group of Actions", () => {
  it("has the rows and controls the stage's list had, after Power", async () => {
    const h = await phone();
    const actions = screen.getByRole("region", { name: "Actions" });
    // the groups, in their order: Connectors after Power
    expect(
      within(actions)
        .getAllByRole("heading", { level: 3 })
        .map((g) => g.textContent)
        .slice(0, 6),
    ).toEqual(["Emulator", "Power", "Connectors", "Save and export", "Phone content", "Network"]);
    const group = within(actions).getByRole("region", { name: "Connectors" });
    expect(group).toHaveAttribute("data-menu-group", "connectors");
    const rows = within(group).getAllByRole("button");
    // the dock's keys, by the keys they are and the words they say; the basic headset is the Pop-Port's
    expect(rows.map((r) => r.getAttribute("data-key"))).toEqual(["charger", "hook", "simout"]);
    // each its own icon, its state a dot and its word in sentence case
    expect(rows.map((r) => r.textContent)).toEqual([
      "Charger,Unplugged",
      "Headset button,No headset",
      "SIM card,Inserted",
    ]);
    expect(rows.map((r) => r.querySelector("svg")?.getAttribute("class") ?? "")).toEqual([
      expect.stringContaining("lucide-battery-charging"),
      expect.stringContaining("lucide-headset"),
      expect.stringContaining("lucide-card-sim"),
    ]);
    expect(rows.every((r) => r.querySelector('[data-slot="row-aside"] [data-slot="status-dot"]') !== null)).toBe(true);
    expect(rows.map((r) => r.getAttribute("aria-pressed"))).toEqual(["false", "false", "true"]);
    // the Pop-Port: one row saying what is in it, the configuration's one choice
    const port = within(group).getByRole<HTMLSelectElement>("combobox", { name: "Pop-Port" });
    expect(port.closest("[data-pop-port-row]")).not.toBeNull();
    expect([...port.options].map((o) => o.text)).toEqual([
      "None",
      "Headset",
      "USB cable",
      "Identified headset",
      "Car kit",
    ]);
    expect(port.value).toBe("");
    // a pointer's press plugs in (pressed and let go, as the dock's row was)
    const press = vi.spyOn(h.core, "pressKey");
    const charger = within(group).getByRole("button", { name: /^Charger ?, Unplugged$/ });
    const k = h.store.getState().phone?.face.names.indexOf("charger") ?? -1;
    fireEvent.pointerDown(charger, { button: 0, pointerId: 2 });
    fireEvent.pointerUp(charger, { button: 0, pointerId: 2 });
    expect(press.mock.calls).toEqual([
      [k, true],
      [k, false],
    ]);
    expect(await within(group).findByRole("button", { name: /^Charger ?, Charging$/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    // the basic headset chosen: plugged in, the row says so, its button then up
    const cmd = vi.spyOn(h.core, "command");
    fireEvent.change(port, { target: { value: "headset" } });
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "plug", connector: "pop-port", accessory: "headset" });
    expect(await within(group).findByRole("button", { name: /^Headset button ?, Up$/ })).toBeInTheDocument();
    expect(port.value).toBe("headset");
    // None: pulled out, the button says so again
    fireEvent.change(port, { target: { value: "" } });
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "plug", connector: "pop-port", accessory: "headset" });
    expect(await within(group).findByRole("button", { name: /^Headset button ?, No headset$/ })).toBeInTheDocument();
    expect(port.value).toBe("");
    // an identified accessory chosen, then None: pulled out
    fireEvent.change(port, { target: { value: "car-kit" } });
    await waitFor(() => {
      expect(port.value).toBe("car-kit");
    });
    fireEvent.change(port, { target: { value: "" } });
    expect(cmd).toHaveBeenLastCalledWith({ cmd: "plug", connector: "pop-port", accessory: "car-kit" });
    await waitFor(() => {
      expect(port.value).toBe("");
    });
  });

  it("works the headset's button with the basic headset and with one that names itself", async () => {
    const h = await phone();
    const group = within(screen.getByRole("region", { name: "Actions" })).getByRole("region", { name: "Connectors" });
    const port = within(group).getByRole<HTMLSelectElement>("combobox", { name: "Pop-Port" });
    const button = (words: string) =>
      within(group).findByRole("button", { name: new RegExp(`^Headset button ?, ${words}$`) });
    const choose = async (v: string) => {
      fireEvent.change(port, { target: { value: v } });
      await waitFor(() => {
        expect(port.value).toBe(v);
      });
    };
    // none: the button says so, greyed, as the menus' item
    expect(await button("No headset")).toBeDisabled();
    // the basic headset in: the button up, and held down while pressed
    await choose("headset");
    const b = await button("Up");
    expect(b).toBeEnabled();
    fireEvent.pointerDown(b, { button: 0, pointerId: 3 });
    await waitFor(() => {
      expect(h.store.getState().phone?.status.hook).toBe(true);
    });
    expect(await button("Held down")).toBeInTheDocument();
    fireEvent.pointerUp(b, { button: 0, pointerId: 3 });
    expect(await button("Up")).toBeInTheDocument();
    // the identified headset in, the port free before it (the demo machine's time stands still here): its button works
    // alike
    await choose("");
    await choose("identified-headset");
    expect(await button("Up")).toBeEnabled();
    // an identified accessory that is no headset: no headset
    await choose("");
    await choose("car-kit");
    expect(await button("No headset")).toBeDisabled();
  });

  it("names a row's key in the status bar under the pointer, and no longer once the row goes", async () => {
    await phone();
    const user = userEvent.setup();
    const group = within(screen.getByRole("region", { name: "Actions" })).getByRole("region", { name: "Connectors" });
    const said = () => [...document.querySelectorAll("[data-hint-words]")].map((e) => e.textContent).join(" ");
    fireEvent.pointerEnter(within(group).getByRole("button", { name: /^Charger/ }));
    expect(said()).toMatch(/^Charger: plug in or out/);
    // another section: the row goes with the pointer still on it, and its words with it
    await user.click(
      within(screen.getByRole("navigation", { name: "Menu sections" })).getByRole("button", { name: "Configuration" }),
    );
    expect(said()).not.toMatch(/Charger/);
  });

  it("takes a finger on a row by the shared rule: a scroll started on it does nothing, a tap acts once", async () => {
    const h = await phone();
    const group = within(screen.getByRole("region", { name: "Actions" })).getByRole("region", { name: "Connectors" });
    const charger = within(group).getByRole("button", { name: /^Charger ?, Unplugged$/ });
    // the headset's button takes a press with the basic headset in
    act(() => {
      h.store.getState().choosePopPort("headset");
    });
    const hook = await within(group).findByRole("button", { name: /^Headset button ?, Up$/ });
    const names = h.store.getState().phone?.face.names ?? [];
    const press = vi.spyOn(h.core, "pressKey");
    const cmd = vi.spyOn(h.core, "command");
    const finger = (y: number) => ({ button: 0, pointerId: 9, pointerType: "touch", clientX: 40, clientY: y });
    // the row lets the browser pan from it (no `touch-action: none`) and takes no finger at its touch
    expect(charger.className).not.toMatch(/touch-none/);
    fireEvent.pointerDown(charger, finger(100));
    expect(press).not.toHaveBeenCalled();
    // a scroll: the browser takes the gesture (pointercancel); then one that moved past the slop and lifted
    fireEvent.pointerCancel(charger, finger(60));
    fireEvent.pointerDown(charger, finger(100));
    fireEvent.pointerMove(charger, finger(80));
    fireEvent.pointerUp(charger, finger(40));
    fireEvent.click(charger, { detail: 1 });
    expect(press).not.toHaveBeenCalled();
    expect(cmd.mock.calls.filter(([c]) => c.cmd === "hold")).toEqual([]);
    expect(charger).toHaveAttribute("aria-pressed", "false");
    // a tap: one press of the plug, the charger plugged in
    fireEvent.pointerDown(charger, finger(100));
    fireEvent.pointerUp(charger, finger(102));
    fireEvent.click(charger, { detail: 1 });
    expect(cmd.mock.calls.filter(([c]) => c.cmd === "hold")).toEqual([
      [{ cmd: "hold", key: names.indexOf("charger"), ms: 0 }],
    ]);
    expect(await within(group).findByRole("button", { name: /^Charger ?, Charging$/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    // a key (the headset's button): a finger still on it holds it until it lifts
    vi.useFakeTimers();
    try {
      fireEvent.pointerDown(hook, finger(140));
      expect(press).not.toHaveBeenCalled();
      act(() => {
        vi.advanceTimersByTime(200);
      });
      expect(press.mock.calls).toEqual([[names.indexOf("hook"), true]]);
      fireEvent.pointerUp(hook, finger(141));
      expect(press.mock.calls).toEqual([
        [names.indexOf("hook"), true],
        [names.indexOf("hook"), false],
      ]);
      // set off to scroll at once: nothing pressed
      fireEvent.pointerDown(hook, finger(140));
      fireEvent.pointerMove(hook, finger(100));
      fireEvent.pointerCancel(hook, finger(60));
      act(() => {
        vi.advanceTimersByTime(500);
      });
      expect(press).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("puts a board's new plug under Other keys, after them, and its new key on the drawn phone alone", async () => {
    await phone("images/extra-keys.nor");
    const actions = screen.getByRole("region", { name: "Actions" });
    const names = within(actions)
      .getAllByRole("heading", { level: 3 })
      .map((g) => g.textContent);
    expect(names.slice(0, 4)).toEqual(["Emulator", "Power", "Connectors", "Other keys"]);
    expect(
      within(within(actions).getByRole("region", { name: "Other keys" }))
        .getAllByRole("button")
        .map((b) => b.getAttribute("data-key")),
    ).toEqual(["slide"]);
  });

  it("wraps no button's words: Save and export is a column, and so is the phone's content, onto it and off it", async () => {
    const h = await phone();
    const actions = within(screen.getByRole("region", { name: "Actions" }));
    const rows = (name: string) =>
      within(actions.getByRole("region", { name }))
        .getAllByRole("button")
        .map((b) => b.textContent);
    expect(rows("Save and export")).toEqual(["Screenshot", "Snapshots", "Export phone instance…"]);
    act(() => {
      h.store.setState({ content: { ...h.store.getState().content, available: true } });
    });
    expect(rows("Phone content")).toEqual([
      "Install content…",
      "Install queue",
      "Export all content…",
      "Phone content",
    ]);
    // each a row of its own: the group is one column
    for (const name of ["Save and export", "Phone content"])
      expect(actions.getByRole("region", { name }).querySelector(".grid-cols-2")).toBeNull();
  });
});

describe("what the phone can reach, a group of Actions", () => {
  it("follows Network: a list of the numbers to use, each with its kind's icon and what answers", async () => {
    const h = await phone();
    const actions = screen.getByRole("region", { name: "Actions" });
    const heads = within(actions)
      .getAllByRole("heading", { level: 3 })
      .map((g) => g.textContent);
    expect(heads.indexOf("From the phone")).toBe(heads.indexOf("Network") + 1);
    const group = within(actions).getByRole("region", { name: "From the phone" });
    const items = within(within(group).getByRole("list")).getAllByRole("listitem");
    expect(items.map((i) => i.getAttribute("data-service")).join(" ")).toBe(
      "call call call call call call message mail stream",
    );
    expect(items[0]).toHaveTextContent("Call 555 0100Echo test: your voice comes back");
    expect(items[0]?.querySelector("svg")?.getAttribute("class")).toContain("lucide-phone");
    // nothing to press: words to read, and the numbers to select
    expect(within(group).queryByRole("button")).toBeNull();
    // the phone's own options: the other side of a call set to Echo, then no network
    const p = h.store.getState().phone;
    act(() => {
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, far_end: "echo" } } });
    });
    expect(within(group).getAllByRole("listitem")[0]).toHaveTextContent(
      "Call any numberAnswers in 3 s, your voice comes back",
    );
    act(() => {
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: false } } });
    });
    expect(within(group).queryByRole("list")).toBeNull();
    expect(group).toHaveTextContent("No network. Turn on Emulate operator network");
  });
});

describe("a section asked for by its group", () => {
  it("shows Status at its camera and microphone where the Media section was asked for: the palette's", async () => {
    // (the test's page lays nothing out: the boxes the menu's scroller measures, given by hand; the page's own
    // scrolling, noted)
    const intoView: Element[] = [];
    Object.defineProperty(Element.prototype, "scrollIntoView", {
      configurable: true,
      value: function (this: Element) {
        intoView.push(this);
      },
    });
    const box = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      const top =
        this.getAttribute("data-menu-group") === "media" ? 300 : this.hasAttribute("data-menu-scroll") ? 100 : 0;
      return DOMRect.fromRect({ x: 0, y: top, width: 0, height: 0 });
    });
    try {
      const h = await phone();
      const user = userEvent.setup();
      // the menu's own scroller (each section's its own): where it is scrolled to, noted
      const scrolled: number[] = [];
      Object.defineProperty(HTMLElement.prototype, "scrollTop", {
        configurable: true,
        get: () => 0,
        set(this: HTMLElement, v: number) {
          if (this.matches('[data-menu="expanded"] [data-menu-scroll]')) scrolled.push(v);
        },
      });
      act(() => {
        h.store.getState().setPalette(true);
      });
      const palette = await screen.findByRole("dialog");
      await user.type(within(palette).getByRole("combobox"), "camera and microphone");
      await user.click(await within(palette).findByRole("option", { name: /Menu: Status › Camera and microphone/ }));
      expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "status", group: "media" });
      expect(shown()).toBe("Status");
      // the group, in Status after the phone's readouts, brought to the top of the menu's scroller: the page never
      // moves for it
      const region = screen.getByRole("region", { name: "Status" });
      const group = must(region.querySelector<HTMLElement>('[data-menu-group="media"]'));
      expect(within(group).getByRole("heading", { name: "Camera and microphone" })).toBeInTheDocument();
      expect(scrolled).toContain(200);
      expect(intoView.filter((e) => e.closest("[data-menu-group]"))).toEqual([]);
      const titles = [...region.querySelectorAll("h3")].map((t) => t.textContent);
      expect(titles).toEqual(["Phone", "Camera and microphone", "Sound"]);
    } finally {
      box.mockRestore();
      Reflect.deleteProperty(Element.prototype, "scrollIntoView");
      Reflect.deleteProperty(HTMLElement.prototype, "scrollTop");
    }
  });
});

describe("the menu kept", () => {
  /** A phone running on a profile that kept `stored`. */
  async function kept(stored: Record<string, string>) {
    const core = createMockCore({ tickMs: 20, still: true });
    const deps = fakeDeps();
    for (const [k, v] of Object.entries(stored)) deps.stored.set(k, v);
    const store = createAppStore(core, deps);
    await store.getState().start();
    render(
      <AppProvider store={store} core={core}>
        <App />
      </AppProvider>,
    );
    await act(async () => {
      await store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    });
    await act(async () => {
      await running({ core, store, deps });
    });
    return store;
  }

  it("starts with the panel as it was left, at Actions whatever section an earlier version kept", async () => {
    const store = await kept({ "ngfxe.menu": "collapsed", "ngfxe.menu.section": "logs" });
    expect(store.getState().menu).toMatchObject({ panelOpen: false, section: "actions" });
    expect(marked()).toEqual(["Actions"]);
    expect(shown()).toBeNull();
  });

  it("reads a profile's kept inspector: a closed one the panel hidden, an open one the panel, at Actions", async () => {
    const closed = await kept({ "ngfxe.inspector": "closed" });
    expect(closed.getState().menu).toMatchObject({ panelOpen: false, section: "actions" });
    expect(shown()).toBeNull();
    expect(marked()).toEqual(["Actions"]);
  });

  it("shows the first section where none is open", async () => {
    const store = await kept({ "ngfxe.menu": "expanded" });
    act(() => {
      store.getState().toggleSection("actions");
    });
    expect(store.getState().menu).toMatchObject({ panelOpen: true, section: null });
    expect(shown()).toBe("Actions");
    expect(marked()).toEqual(["Actions"]);
  });
});

describe("the menu on a narrower window", () => {
  it("is its rail, the panel a drawer beside it below the top bar, its close in its head; narrower still, the drawer with a rail of its own", async () => {
    setWindowWidth(800);
    const h = await phone();
    const user = userEvent.setup();
    // a fresh profile's menu is shown, but a narrower window never starts under it: the rail
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, sheetOpen: false });
    expect(screen.queryByRole("complementary", { name: "Menu" })).toBeNull();
    await user.click(within(rail()).getByRole("button", { name: "Status" }));
    const sheet = await screen.findByRole("dialog", { name: "Menu" });
    // the docked panel's place and width: below the top bar, beside the page's rail (inert under the scrim), no
    // second rail
    expect(sheet.style.top).toContain("var(--spacing)");
    expect(sheet.style.left).toContain("var(--chrome-rail)");
    expect(sheet.className).toContain("w-[calc(var(--chrome-panel)-var(--chrome-rail))]");
    expect(within(sheet).queryByRole("navigation", { name: "Menu sections" })).toBeNull();
    expect(within(sheet).getByRole("region", { name: "Status" })).toBeInTheDocument();
    expect(within(sheet).getByText("Machine time")).toBeInTheDocument();
    // its one close, in the panel's head: the keyboard is the phone's again
    const head = must(sheet.querySelector<HTMLElement>('[data-slot="panel-header"]'));
    expect(within(sheet).getAllByRole("button", { name: "Close" })).toEqual([
      within(head).getByRole("button", { name: "Close" }),
    ]);
    await user.click(within(head).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Menu" })).toBeNull();
    });
    expect(h.store.getState().menu.sheetOpen).toBe(false);
    // too narrow for the rail: none; the top bar's toggle opens the sheet
    setWindowWidth(600);
    await waitFor(() => {
      expect(screen.queryByRole("navigation", { name: "Menu sections" })).toBeNull();
    });
    await user.click(must(screen.getByRole("banner").querySelector<HTMLElement>("[data-menu-toggle='bar']")));
    const alone = await screen.findByRole("dialog", { name: "Menu" });
    // no rail beside it: a rail of its own, at the window's edge
    expect(within(alone).getByRole("navigation", { name: "Menu sections" })).toBeInTheDocument();
    expect(alone.style.left).toBe("");
  });

  it("gives the keyboard back as its drawer closes: to the button a key opened it at where a key closes it, else to the phone", async () => {
    setWindowWidth(800);
    await phone();
    const user = userEvent.setup();
    const stage = must(document.querySelector<HTMLElement>("[data-phone-keys]"));
    const drawer = () => screen.findByRole("dialog", { name: "Menu" });
    const gone = async (to: HTMLElement) => {
      await waitFor(() => {
        expect(screen.queryByRole("dialog", { name: "Menu" })).toBeNull();
      });
      expect(document.activeElement).toBe(to);
    };
    /** Opened with the keyboard at `from` and closed with it, then each with the pointer. */
    const each = async (from: HTMLElement) => {
      const byKey = async () => {
        act(() => {
          from.focus();
        });
        await user.keyboard("{Enter}");
        return drawer();
      };
      await byKey();
      await user.keyboard("{Escape}");
      await gone(from);
      const close = within(await byKey()).getByRole("button", { name: "Close" });
      act(() => {
        close.focus();
      });
      await user.keyboard("{Enter}");
      await gone(from);
      await user.click(within(await byKey()).getByRole("button", { name: "Close" }));
      await gone(stage);
      await user.click(from);
      await drawer();
      await user.keyboard("{Escape}");
      await gone(stage);
    };
    // the rail's icon and its toggle
    await each(within(rail()).getByRole("button", { name: "Status" }));
    await each(must(rail().querySelector<HTMLElement>("[data-menu-toggle]")));
    // narrower still, the top bar's toggle; the drawer's own rail hides it too
    setWindowWidth(600);
    await waitFor(() => {
      expect(screen.queryByRole("navigation", { name: "Menu sections" })).toBeNull();
    });
    const bar = must(document.querySelector<HTMLElement>("[data-menu-toggle='bar']"));
    await each(bar);
    act(() => {
      bar.focus();
    });
    await user.keyboard("{Enter}");
    const inside = within(await drawer()).getByRole("button", { name: "Hide menu" });
    act(() => {
      inside.focus();
    });
    await user.keyboard("{Enter}");
    await gone(bar);
    await user.click(bar);
    await user.click(within(await drawer()).getByRole("button", { name: "Hide menu" }));
    await gone(stage);
  });
});

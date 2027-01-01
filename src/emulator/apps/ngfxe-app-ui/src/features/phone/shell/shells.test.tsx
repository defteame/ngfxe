// SPDX-License-Identifier: MPL-2.0
// The running phone's two shells on the demo core, from the same registrations (`../registry/`): the desktop's (top bar
// menus, the stage's View menu beside the size control, rail and panel, status bar) and the phone's on a phone-shaped
// window (one bar under the stage with its meters and View, Menu and ⌄, which hides it to a handle; its menu a sheet
// with the sections as tabs and a ⋯). What is registered once (a command, a section, a meter, the stage controls)
// appears in both and does the same; the appearance is the View sheet's on a phone and the Settings menu's on the
// desktop.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, fireEvent, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { EnvFile } from "@ngfxe/core";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { overlayRef } from "@ngfxe/ui-kit/overlay";
import { BAR_HEIGHT, BAR_LENGTHWISE } from "../../../shared/layout/barHeights";
import { APP_WORD } from "../../../shared/layout/line";
import { barShape } from "../../../shared/layout/shell";
import { BAR_KEY } from "../../../store/store";
import { USED_KEY } from "../../../store/ui";
import { StatusItems } from "../meters/StatusItems";
import { itemsFor, PLACEMENTS } from "../registry/commands";
import { METERS, type Meter } from "../registry/meters";
import { QUIET_MS } from "../stage/docks";
import { ASK_SAID_MS } from "../stage/MediaNote";
import { useSideOfSheet } from "./sheetSide";
import { App } from "../../../app/App";
import { resolveFlags, setPage } from "../../../core/flags";
import type { DemoCore } from "../../../core/mock";
import { renderIn, started, type Harness } from "../../../test/harness";
import { runningPhone } from "../../../test/app";

/** The test page's media queries, a list of them answered as a browser does (any of them; happy-dom's own answers a
 *  list with a comma in it as none). */
function mediaLists(answers: Record<string, boolean> = {}): void {
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
    const list = real(q);
    const parts = q.split(",").map((p) => p.trim());
    const answer = answers[q];
    Object.defineProperty(list, "matches", { get: () => answer ?? parts.some((p) => real(p).matches) });
    return list;
  });
}

/** The test page's window (happy-dom's: its media queries follow it). */
function viewport(width: number, height: number): void {
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({
    width,
    height,
  });
}

const phone = (prefs: Record<string, string> = {}) => runningPhone("phone:everyday", { kept: prefs });

afterEach(() => {
  vi.restoreAllMocks();
  viewport(1024, 768);
});

/** The roles a person acts on, and the groups of choices they stand in. */
const CONTROLS = [
  "button",
  "link",
  "switch",
  "checkbox",
  "radio",
  "radiogroup",
  "combobox",
  "slider",
  "spinbutton",
  "textbox",
  "tab",
] as const;

/** The accessible names of `el`'s controls (`CONTROLS`), as a screen reader says them. */
function controlNames(el: HTMLElement): string[] {
  const names: string[] = [];
  for (const role of CONTROLS)
    within(el).queryAllByRole(role, {
      name: (name) => {
        names.push(name);
        return true;
      },
    });
  return names;
}

/** The names said more than once in `names`. */
const twice = (names: readonly string[]) => names.filter((n, k) => names.indexOf(n) !== k);

describe("the desktop's shell", () => {
  it("has the top bar's menus, the stage's View menu, the rail and the status bar", async () => {
    const h = await phone();
    const user = userEvent.setup();
    expect(document.querySelector("[data-shell]")).toHaveAttribute("data-shell", "desktop");
    expect(screen.getByRole("menubar", { name: "The phone's menus" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Menu sections" })).toBeInTheDocument();
    // the status bar: the meters registered for the bar — the speed and the network the phone's status line has
    // too —, and at its end the View menu and the size control; no phone's controls
    const bar = screen.getByRole("contentinfo");
    // the way Home first, as the other pages' bars have it (← All phones, no title); no Stop in the bar
    const banner = screen.getByRole("banner");
    expect(within(banner).getByRole("button", { name: "All phones" })).toHaveAttribute("data-variant", "ghost");
    expect(within(banner).queryByRole("button", { name: "Stop the phone" })).toBeNull();
    // the palette's hint with its key: a keyboard is likely beside a mouse
    expect(
      must(screen.getByRole("banner").querySelector<HTMLElement>("[data-palette-hint]")).querySelector("kbd"),
    ).not.toBeNull();
    const meters = within(bar)
      .getAllByRole("button")
      .map((b) => b.getAttribute("aria-label")?.replace(/:.*$/, ""));
    expect(meters).toEqual(expect.arrayContaining(["Speed", "Network"]));
    expect(document.querySelector("[data-status-bar-end] [data-stage-view]")).not.toBeNull();
    expect(document.querySelector("[data-status-bar-end] [data-size-control]")).not.toBeNull();
    expect(document.querySelector("[data-stage-corner] button")).toBeNull();
    expect(document.querySelector("[data-phone-controls]")).toBeNull();
    // full screen: in the top bar's View menu, which holds view things alone (the appearance is Settings')
    await user.click(screen.getByRole("menuitem", { name: "View" }));
    expect(await screen.findByRole("menuitemcheckbox", { name: "Full screen" })).toBeInTheDocument();
    const topView = screen.getByRole("menu");
    for (const word of ["Theme", "Accent", "Stage", "Dark", "Minimal"])
      expect(within(topView).queryByText(word)).toBeNull();
    await user.keyboard("{Escape}");
    // Settings: the theme, the accent and the stage, a line, then the page's own
    await user.click(within(screen.getByRole("banner")).getByRole("button", { name: "Settings" }));
    const settings = await screen.findByRole("menu", { name: "Settings" });
    expect(
      within(settings)
        .getAllByRole("menuitemradio")
        .map((r) => r.textContent.trim()),
    ).toEqual([
      "Dark",
      "Light",
      "System",
      "Blue",
      "Violet",
      "Emerald",
      "Amber",
      "Rose",
      "Graphite",
      "Minimal",
      "Screen light",
    ]);
    await user.keyboard("{Escape}");
    // and in the stage's View menu, beside the size control (not the size: the control's own parts are there)
    await user.click(must(document.querySelector<HTMLElement>("[data-status-bar-end] [data-stage-view]")));
    const view = await screen.findByRole("menu", { name: "View" });
    expect(within(view).getByRole("menuitemcheckbox", { name: "Full screen" })).toBeInTheDocument();
    expect(within(view).queryByRole("menuitem", { name: "Larger screen" })).toBeNull();
    await user.click(within(view).getByRole("menuitemcheckbox", { name: "Full screen" }));
    expect(h.store.getState().immersive).toBe(true);
  });

  it("leads its top bar with the way back: ← All phones, asking as Stop asks", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const banner = screen.getByRole("banner");
    // the other pages' crumb: after the wordmark, a rule and ← All phones, then the menus; no title, the phone's name
    // is the bar's middle's, said once
    const crumb = must(banner.querySelector<HTMLElement>("[data-bar-crumb]"));
    const home = within(crumb).getByRole("button", { name: "All phones" });
    expect(home).toHaveAttribute("data-way-home");
    expect(home.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
    expect(crumb.querySelector("[data-bar-title]")).toBeNull();
    expect(crumb.textContent.trim()).toBe("All phones");
    // the first of the bar's controls, before the menus (the wordmark is no link on the tests' page)
    const controls = within(banner).getAllByRole("button");
    expect(controls[0]).toBe(home);
    expect(home.compareDocumentPosition(screen.getByRole("menubar"))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    // the links where Stop stood: after the phone's name, before the palette's hint, a rule after them
    const links = must(banner.querySelector<HTMLElement>("[data-project-links]"));
    const name = must(banner.querySelector<HTMLElement>("[data-phone-title]"));
    expect(name.compareDocumentPosition(links)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(links.compareDocumentPosition(must(banner.querySelector("[data-palette-hint]")))).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
    expect(
      [...links.querySelectorAll(':scope > [data-slot="separator"]')].map((r) => r.classList.contains("hidden")),
    ).toEqual([true, false]);
    // Home is Stop, from the keyboard too: its dialog, the same choices; Escape keeps the phone running and gives the
    // keyboard back to Home
    home.focus();
    await user.keyboard("{Enter}");
    const ask = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    expect(h.store.getState().ask).toEqual({ kind: "stop", key: "phone:everyday" });
    expect(within(ask).getByRole("button", { name: "Stop now" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().phone?.state).toBe("running");
    await waitFor(() => {
      expect(document.activeElement).toBe(home);
    });
    // the answer stops the phone and Home returns, as Stop's does
    await user.click(home);
    const again = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
    await user.click(within(again).getByRole("button", { name: "Stop now" }));
    await screen.findByRole("list", { name: "Phone instances" });
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().route).toBe("home");
  });

  it("gives way where its bar has no room, in order: Credits, Guide, the room between the menus, the way back's words, the palette's hint, Overrides, the environment's name, Privacy", async () => {
    const local: EnvFile = { schema: "ngfxe.env/1", env: "local", public: false, overrides: "any" };
    setPage(local, resolveFlags("?flag.skins.editor=on", local, null));
    /** Whether `el` is drawn: neither it nor what holds it hidden. */
    const drawn = (el: Element | null) => {
      for (let at = el; at !== null; at = at.parentElement) if (at.classList.contains("hidden")) return false;
      return el !== null;
    };
    const bar = () => must(document.querySelector<HTMLElement>("[data-top-bar]"));
    // each part's test of a bar (none but the running phone's has them) and what it takes
    const parts: [(b: HTMLElement) => boolean, number][] = [
      [(b) => b.querySelector('[data-project-link="credits"]') !== null, 40],
      [(b) => b.querySelector('[data-project-link="guide"]') !== null, 40],
      [(b) => b.querySelector('[data-slot="menubar-trigger"]')?.classList.contains("sm:px-3") === true, 32],
      [(b) => b.querySelector("[data-way-home] span")?.classList.contains("sr-only") === false, 50],
      [(b) => drawn(b.querySelector("[data-palette-hint]")), 46],
      [(b) => drawn(b.querySelector('[data-env-badge] [title^="Flags overridden"]')), 30],
      [(b) => drawn(b.querySelector("[data-env-badge]")), 50],
      [(b) => b.querySelector('[data-project-link="privacy"]') !== null, 40],
    ];
    // the bar measured by hand: `room` wide, its content 600 px and what each part still shown takes (928 with all)
    const measured = (room: number) => {
      vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
        if (this.hasAttribute("data-top-bar")) return new DOMRect(0, 0, room, 48);
        const top = this.parentElement;
        // its last item ends where its content does
        if (top?.hasAttribute("data-top-bar") !== true || this !== top.lastElementChild) return new DOMRect();
        const content = parts.reduce((sum, [shown, takes]) => sum + (shown(top) ? takes : 0), 600);
        return new DOMRect(0, 0, content, 32);
      });
    };
    try {
      for (const [room, away] of [
        [928, 0],
        [900, 1],
        [860, 2],
        [820, 3],
        [780, 4],
        [740, 5],
        [700, 6],
        [650, 7],
        [610, 8],
        [500, 8],
      ] as const) {
        measured(room);
        await phone();
        expect(bar()).toHaveAttribute("data-give-way", String(away));
        expect(parts.map(([shown]) => shown(bar()))).toEqual([
          away < 1,
          away < 2,
          away < 3,
          away < 4,
          away < 5,
          away < 6,
          away < 7,
          away < 8,
        ]);
        // Credits left to the Help menu under 1024 px of bar, Guide under 896, where each would take another part's
        // room
        if (away < 1) expect(bar().querySelector('[data-project-link="credits"]')).toHaveClass("@max-5xl:hidden");
        if (away < 2) expect(bar().querySelector('[data-project-link="guide"]')).toHaveClass("@max-4xl:hidden");
        // never the way back, the menus or the phone's state
        expect(within(bar()).getByRole("button", { name: "All phones" })).toBeInTheDocument();
        expect(screen.getByRole("menubar")).toBeInTheDocument();
        expect(bar().querySelector("[data-phone-state]")).not.toBeNull();
        cleanup();
        vi.restoreAllMocks();
      }
    } finally {
      setPage(null, resolveFlags("", null, null));
    }
  });

  it("gives the keyboard, Stop's dialog of the menu or the palette given up, to Home after a key, else to the phone", async () => {
    await phone();
    const user = userEvent.setup();
    const home = within(screen.getByRole("banner")).getByRole("button", { name: "All phones" });
    const givenUp = async (how: "Cancel" | "Escape", to: HTMLElement) => {
      const ask = await screen.findByRole("alertdialog", { name: "Stop this phone?" });
      if (how === "Cancel") await user.click(within(ask).getByRole("button", { name: "Cancel" }));
      else await user.keyboard("{Escape}");
      await waitFor(() => {
        expect(screen.queryByRole("alertdialog")).toBeNull();
      });
      await waitFor(() => {
        expect(to).toHaveFocus();
      });
    };
    const item = async () => {
      await user.click(screen.getByRole("menuitem", { name: "Phone" }));
      return screen.findByRole("menuitem", { name: /^Stop…/ });
    };
    const row = async () => {
      await user.click(screen.getByRole("button", { name: /commands/i }));
      const palette = await screen.findByRole("dialog", { name: "Commands" });
      await user.type(within(palette).getByRole("combobox"), "stop the phone");
      return within(palette).getByRole("option", { name: /^Stop the phone…/ });
    };
    // the Phone menu's Stop… and the palette's Stop the phone…: each gone with its menu, so a key's goes to Home
    (await item()).focus();
    await user.keyboard("{Enter}");
    await givenUp("Cancel", home);
    expect(await row()).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{Enter}");
    await givenUp("Escape", home);
    // the pointer's go to the phone
    const keys = screen.getByRole("application");
    await user.click(await item());
    await givenUp("Cancel", keys);
    await user.click(await row());
    await givenUp("Escape", keys);
  });

  it("goes Home at once from a phone stopped by a failure, as Stop does: no dialog", async () => {
    const h = await started();
    renderIn(h, <App />);
    await act(async () => {
      await h.store.getState().powerOn("images/crash.nor");
    });
    await waitFor(() => {
      expect(typeof h.store.getState().phone?.state).toBe("object");
    });
    // under the failure's own dialog (its Back to all phones stops as Stop stops a failed phone), the bar's way back
    // does the same
    const banner = screen.getByRole("banner", { hidden: true });
    fireEvent.click(within(banner).getByRole("button", { name: "All phones", hidden: true }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(h.store.getState().ask).toBeNull();
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().route).toBe("home");
  });
});

describe("the phone's shell", () => {
  it("has no bar over the stage: one bar under it, its meters and its controls on one line; its menu a sheet", async () => {
    mediaLists();
    viewport(390, 844);
    const h = await phone();
    const user = userEvent.setup();
    expect(document.querySelector("[data-shell]")).toHaveAttribute("data-shell", "phone");
    // no menu bar, no top bar, no rail: the stage and one bar under it — the meters, then the controls —, nothing
    // floating on the stage
    expect(screen.queryByRole("menubar")).toBeNull();
    expect(screen.queryByRole("banner")).toBeNull();
    expect(screen.queryByRole("navigation", { name: "Menu sections" })).toBeNull();
    const line = must(document.querySelector<HTMLElement>("[data-status-line]"));
    const controls = screen.getByRole("group", { name: "The phone's controls" });
    expect(line).toContainElement(controls);
    expect(document.querySelector("[data-stage-controls]")).toBeNull();
    expect(
      within(controls)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label") ?? b.textContent),
    ).toEqual(["View", APP_WORD]);
    // what hides it is over its end, the page's own
    expect(screen.getByRole("button", { name: "Hide bar" })).toHaveAttribute("aria-expanded", "true");
    expect(within(line).queryByRole("button", { name: "Hide bar" })).toBeNull();
    // the meters in the toasts' band, before the controls: the speed and the network's bars at every
    // width (`line.test.ts`)
    const band = must(line.querySelector<HTMLElement>("[data-toast-band]"));
    expect(band).not.toContainElement(controls);
    expect(
      within(band)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label")?.replace(/:.*$/, "")),
    ).toEqual(["Network", "Speed"]);
    // the line keeps its live status whatever needs the person (a toast says that over it): the sound held back, a
    // notice read out, never in the status's place
    act(() => {
      h.store.setState({ soundHeld: true });
    });
    expect(line.querySelector("[data-hint]")).toBeNull();
    expect(line.querySelector("[data-speed]")).not.toBeNull();
    act(() => {
      h.store.setState({ soundHeld: false });
      h.store.getState().showNotice({ text: "Saved", error: false });
    });
    expect(line.querySelector("[data-hint]")).toBeNull();
    expect(line.querySelector("[data-speed]")).not.toBeNull();
    expect(within(line).getByRole("status")).toHaveTextContent("Saved");
    // your camera and your microphone in use: a lamp each beside the speed, in one item; gone with them
    const running = h.store.getState().phone;
    if (!running) throw new Error("no phone");
    const status = running.status;
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && { ...s.phone, status: { ...status, live_camera: "Camera", live_mic: "Microphone" } },
      }));
    });
    expect(
      within(band)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label")?.replace(/:.*$/, "")),
    ).toEqual(["Network", "Camera and microphone in use", "Speed"]);
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status } }));
    });
    expect(band.querySelector("[data-live-lamp]")).toBeNull();
    // a phone that isn't being saved: its mark there, a sign where there is no room for its words
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && { ...s.phone, status: { ...status, not_kept: "the disk is full" } },
      }));
    });
    expect(
      within(band)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["", "", expect.stringContaining("%")]);
    expect(band.querySelector("[data-not-kept] svg")).not.toBeNull();
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status } }));
    });
    expect(band.querySelector("[data-not-kept]")).toBeNull();
    // the View sheet: the registry's view placement drawn compactly — the size a stepper, the theme a segmented
    // control —, the same commands
    await user.click(within(controls).getByRole("button", { name: "View" }));
    const view = await screen.findByRole("dialog", { name: "View" });
    expect(view).toHaveAttribute("data-view-sheet");
    expect(within(view).getByRole("group", { name: "Screen size" })).toBeInTheDocument();
    expect(within(view).getByRole("button", { name: "Larger screen" })).toBeInTheDocument();
    expect(within(view).getByRole("radiogroup", { name: "Theme" })).toBeInTheDocument();
    // every control of the sheet a name of its own
    expect(twice(controlNames(view))).toEqual([]);
    // a browser without a full screen of its own offers none (`../immersive.test.tsx`)
    expect(within(view).queryByRole("switch", { name: "Full screen" })).toBeNull();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "View" })).toBeNull();
    });
    // the menu's sheet: its head, its sections as tabs, the one shown
    await user.click(await screen.findByRole("button", { name: APP_WORD }));
    const sheet = await screen.findByRole("dialog", { name: APP_WORD });
    expect(sheet).toHaveAttribute("data-menu", "sheet");
    // a quieter head: the kit's small one, led by the way Home as the desktop's bar is (← All phones, a ghost of the
    // bar's size with its words, asking as Stop asks), ⋯ a ghost icon at its end; no Stop of its own
    const head = must(sheet.querySelector<HTMLElement>('[data-slot="panel-header"]'));
    expect(head).toHaveAttribute("data-size", "sm");
    const home = within(head).getByRole("button", { name: "All phones" });
    expect(home).toHaveAttribute("data-way-home");
    expect(home).toHaveAttribute("data-variant", "ghost");
    expect(home).toHaveAttribute("data-size", "bar");
    expect(within(sheet).queryByRole("button", { name: "Stop the phone" })).toBeNull();
    // Home and ⋯ its only controls: Privacy is an item of its ⋯
    expect(
      within(head)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label") ?? b.textContent.trim()),
    ).toEqual(["All phones", "More"]);
    expect(within(head).getByRole("button", { name: "More" })).toHaveAttribute("data-variant", "ghost");
    expect(within(head).getByRole("button", { name: "More" })).toHaveAttribute("data-size", "icon-bar");
    // five tabs in sight, as under a finger: each its icon over a short word, its whole name its name
    const tabs = within(sheet).getByRole("tablist", { name: "Menu sections" });
    expect(
      within(tabs)
        .getAllByRole("tab")
        .map((t) => t.querySelector('span[aria-hidden="true"]')?.textContent),
    ).toEqual(["Actions", "Content", "Config", "Snaps", "Status"]);
    expect(within(tabs).getByRole("tab", { name: "Configuration" })).toBeInTheDocument();
    await user.click(within(tabs).getByRole("tab", { name: "Status" }));
    expect(h.store.getState().menu.section).toBe("status");
    expect(within(sheet).getByRole("region", { name: "Status" })).toBeInTheDocument();
    // its ⋯: Privacy, a plain item, the notice's words in a small dialog
    await user.click(within(sheet).getByRole("button", { name: "More" }));
    let more = await screen.findByRole("menu", { name: "More" });
    await user.click(within(more).getByRole("menuitem", { name: "Privacy" }));
    const privacy = await screen.findByRole("dialog", { name: "Privacy" });
    expect(privacy).toHaveTextContent("ngfxe runs entirely in this browser:");
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Privacy" })).toBeNull();
    });
    // and the key map, as the desktop's Help menu has it
    await user.click(await screen.findByRole("button", { name: APP_WORD }));
    const again = await screen.findByRole("dialog", { name: APP_WORD });
    await user.click(within(again).getByRole("button", { name: "More" }));
    more = await screen.findByRole("menu", { name: "More" });
    expect(within(more).getByRole("menuitem", { name: "Keyboard map" })).toBeInTheDocument();
    await user.click(within(more).getByRole("menuitem", { name: "Keyboard map" }));
    await waitFor(() => {
      expect(h.store.getState().menu).toMatchObject({ section: "keyboard", sheetOpen: true });
    });
  });

  it("keeps the install queue off the phone in a band at the stage's foot, over what waits for a restart in the strip", async () => {
    mediaLists();
    viewport(390, 844);
    // as drawn: the strip 76 px, the install queue 200 px
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      if (this.matches("[data-note-strip]")) return this.querySelector("[data-restart-bar]") ? 76 : 0;
      return this.hasAttribute("data-stage-corner") && this.children.length > 0 ? 200 : 0;
    });
    const h = await phone();
    const room = must(document.querySelector<HTMLElement>("[data-phone-room]"));
    expect(room.style.bottom).toBe("0px");
    act(() => {
      h.store.setState({ pending: { options: { sound: false }, dsp: null } });
    });
    expect(document.querySelector("[data-note-strip] [data-restart-bar]")).toHaveTextContent(
      "Restart to apply 1 change",
    );
    // on a phone's window the number alone: the Configuration names them
    expect(document.querySelector("[data-restart-bar]")).toHaveTextContent(/changeDiscardRestart now$/);
    await waitFor(() => {
      expect(room.style.bottom).toBe("76px");
    });
    act(() => {
      h.store.getState().showContent(true);
    });
    const corner = must(document.querySelector<HTMLElement>("[data-stage-corner]"));
    expect(corner).toContainElement(await screen.findByRole("complementary", { name: "Install queue" }));
    expect([corner.style.left, corner.style.right, corner.style.bottom]).toEqual(["8px", "8px", "84px"]);
    // the phone laid out over both, the band's inset above and below it
    await waitFor(() => {
      expect(room.style.bottom).toBe(`${String(76 + 200 + 16)}px`);
    });
  });

  it.each([
    ["stands clear of the phone, which stays", 844, 0],
    ["would lie on its keys, for which the phone makes room", 480, 44],
  ])("says that there is no camera in the strip over the bar: it %s", async (_, high, given) => {
    mediaLists();
    viewport(390, high);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.matches("[data-note-strip]") && this.querySelector("[data-media-ask]") !== null ? 44 : 0;
    });
    const h = await phone();
    const room = must(document.querySelector<HTMLElement>("[data-phone-room]"));
    const where = () => [room.style.right, room.style.bottom, h.store.getState().phone?.scale];
    const before = where();
    expect(before.slice(0, 2)).toEqual(["0px", "0px"]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    try {
      act(() => {
        (h.core as DemoCore).useMedia("camera", true);
      });
      const said = await screen.findByRole("alert");
      expect(said).toHaveTextContent(/camera/);
      expect(said.closest("[data-note-strip]")).not.toBeNull();
      await waitFor(() => {
        expect(room.style.bottom).toBe(`${String(given)}px`);
      });
      // folded into the camera's sign, it leaves the phone as it was
      await act(() => vi.advanceTimersByTimeAsync(ASK_SAID_MS));
      expect(screen.queryByRole("alert")).toBeNull();
      expect(document.querySelector("[data-status-line] [data-camera-wanted]")).not.toBeNull();
      await waitFor(() => {
        expect(where()).toEqual(before);
      });
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a note that would lie on the keys once they have been let alone, and then for all of its time", async () => {
    mediaLists();
    viewport(390, 480);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.matches("[data-note-strip]") && this.querySelector("[data-media-ask]") !== null ? 44 : 0;
    });
    const h = await phone();
    const room = must(document.querySelector<HTMLElement>("[data-phone-room]"));
    const five = must(document.querySelector("[data-phone-keys] [data-key='5']"));
    const seen = () => screen.getByRole("alert").closest(".invisible") === null;
    const tap = () => {
      const finger = { button: 0, pointerId: 2, pointerType: "touch" };
      fireEvent.pointerDown(five, finger);
      fireEvent.pointerUp(five, finger);
    };
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    try {
      tap();
      act(() => {
        (h.core as DemoCore).useMedia("camera", true);
      });
      await screen.findByRole("alert");
      // pressed again and again for longer than it is said: no key moves, and it lies over none
      for (let passed = 0; passed < ASK_SAID_MS + QUIET_MS; passed += QUIET_MS / 2) {
        expect([seen(), room.style.bottom]).toEqual([false, "0px"]);
        tap();
        await act(() => vi.advanceTimersByTimeAsync(QUIET_MS / 2));
      }
      await act(() => vi.advanceTimersByTimeAsync(QUIET_MS));
      expect([seen(), room.style.bottom]).toEqual([true, "44px"]);
      await act(() => vi.advanceTimersByTimeAsync(ASK_SAID_MS - QUIET_MS));
      expect(seen()).toBe(true);
      await act(() => vi.advanceTimersByTimeAsync(QUIET_MS));
      expect(screen.queryByRole("alert")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("gives the keyboard back to the menu's row that opened a window, the menu open over the phone still", async () => {
    mediaLists();
    viewport(390, 844);
    await phone();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: APP_WORD }));
    const sheet = await screen.findByRole("dialog", { name: APP_WORD });
    for (const name of ["Incoming call…", "Incoming message…"]) {
      const row = within(sheet).getByRole("button", { name });
      row.focus();
      await user.keyboard("{Enter}");
      const window = await screen.findByRole("dialog", { name: name.slice(0, -1) });
      await user.keyboard("{Escape}");
      await waitFor(() => {
        expect(window).not.toBeInTheDocument();
      });
      expect(row).toHaveFocus();
    }
    // no menu over it: the phone, for its keys
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(sheet).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(screen.getByRole("application")).toHaveFocus();
    });
    // the sheet a key opened at its button and a key closes: that button again
    const menu = screen.getByRole("button", { name: APP_WORD });
    menu.focus();
    await user.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: APP_WORD });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: APP_WORD })).toBeNull();
    });
    await waitFor(() => {
      expect(menu).toHaveFocus();
    });
  });

  it("shows the phone, with the keyboard, once a window or a row has the network bring it something", async () => {
    mediaLists();
    viewport(390, 844);
    const h = await phone();
    const user = userEvent.setup();
    const gone = async () => {
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(h.store.getState().menu.sheetOpen).toBe(false);
      await waitFor(() => {
        expect(screen.getByRole("application")).toHaveFocus();
      });
    };
    const sends: [row: string, send?: string][] = [
      ["Incoming call…", "Call the phone"],
      ["Incoming message…", "Send"],
      ["Send internet settings"],
    ];
    for (const [name, send] of sends) {
      await user.click(await screen.findByRole("button", { name: APP_WORD }));
      const sheet = await screen.findByRole("dialog", { name: APP_WORD });
      await user.click(within(sheet).getByRole("button", { name }));
      if (send !== undefined) {
        const window = await screen.findByRole("dialog", { name: name.slice(0, -1) });
        await user.click(within(window).getByRole("button", { name: send }));
      }
      await gone();
    }
    // by the keyboard alone too: not back to the button that opened the menu
    screen.getByRole("button", { name: APP_WORD }).focus();
    await user.keyboard("{Enter}");
    within(await screen.findByRole("dialog", { name: APP_WORD }))
      .getByRole("button", { name: "Incoming call…" })
      .focus();
    await user.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Incoming call" });
    await user.keyboard("{Enter}");
    await gone();
    // docked beside the phone it stays
    act(() => {
      h.store.getState().setMenuAt("panel");
      h.store.getState().setPanel(true);
      h.store.getState().phoneCommand({ cmd: "settings", what: "internet" });
    });
    expect(h.store.getState().menu.panelOpen).toBe(true);
  });

  it("under a finger alone has the same five tabs, the logs and the key map the ⋯'s, opened in the sheet as from every other way in", async () => {
    // a phone's own pointer: coarse, none that hovers, no fine one
    mediaLists({ "(pointer: coarse)": true, "(hover: hover)": false, "(any-pointer: fine)": false });
    viewport(390, 844);
    const h = await phone();
    const user = userEvent.setup();
    expect(document.querySelector("[data-shell]")).toHaveAttribute("data-shell", "phone");
    await user.click(await screen.findByRole("button", { name: APP_WORD }));
    let sheet = await screen.findByRole("dialog", { name: APP_WORD });
    const strip = () => within(sheet).getByRole("tablist", { name: "Menu sections" });
    expect(
      within(strip())
        .getAllByRole("tab")
        .map((t) => t.getAttribute("data-section")),
    ).toEqual(["actions", "files", "config", "snapshots", "status"]);
    // the head's ⋯: Logs, then Help's, where Keyboard map, after the quick guide, opens the Keyboard section in the sheet
    // — no tab chosen
    await user.click(within(sheet).getByRole("button", { name: "More" }));
    const more = await screen.findByRole("menu", { name: "More" });
    const [logs, guide, keymap] = within(more).getAllByRole("menuitem");
    expect(logs).toHaveAccessibleName("Logs");
    expect(guide).toHaveAccessibleName("Quick guide");
    expect(keymap).toHaveAccessibleName("Keyboard map");
    await user.click(within(more).getByRole("menuitem", { name: "Keyboard map" }));
    await waitFor(() => {
      expect(h.store.getState().menu).toMatchObject({ section: "keyboard", sheetOpen: true });
    });
    sheet = await screen.findByRole("dialog", { name: APP_WORD });
    expect(within(sheet).getByRole("region", { name: "Keyboard" })).toBeInTheDocument();
    expect(
      within(strip())
        .getAllByRole("tab")
        .filter((t) => t.getAttribute("aria-selected") === "true"),
    ).toEqual([]);
    // a sub-page: its head says it (the ⋯ item's words), with the way back to the tab shown before
    expect(sheet.querySelector("[data-section-title]")).toHaveTextContent("Keyboard map");
    await user.click(within(sheet).getByRole("button", { name: "Back to Actions" }));
    expect(within(sheet).getByRole("region", { name: "Actions" })).toBeInTheDocument();
    expect(within(strip()).getByRole("tab", { name: "Actions" })).toHaveAttribute("aria-selected", "true");
    expect(sheet.querySelector("[data-section-title]")).toBeNull();
    // a tab taken from there: that section, chosen, and no head of its own (the tab says it)
    await user.click(within(strip()).getByRole("tab", { name: "Status" }));
    expect(within(sheet).getByRole("region", { name: "Status" })).toBeInTheDocument();
    expect(sheet.querySelector("[data-section-title]")).toBeNull();
    // every other way in (the palette's key map and Menu: Keyboard, Configuration's link) shows the menu at it: the
    // sheet, at Keyboard
    act(() => {
      h.store.getState().setSheet(false);
    });
    act(() => {
      h.store.getState().runCommand("keymap");
    });
    sheet = await screen.findByRole("dialog", { name: APP_WORD });
    expect(within(sheet).getByRole("region", { name: "Keyboard" })).toBeInTheDocument();
  });
});

describe("the appearance on a phone's window", () => {
  it("stays open while the page is turned, to either side and back, and closes to the phone", async () => {
    mediaLists({
      "(hover: hover)": false,
      "(max-width: 639.98px), (max-height: 499.98px) and (pointer: coarse)": true,
    });
    viewport(390, 844);
    await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "View" }));
    const shown = () => screen.findByRole("dialog", { name: "View" });
    await shown();
    for (const [width, height, rail] of [
      [844, 390, "right"],
      [390, 844, undefined],
    ] as const) {
      act(() => {
        viewport(width, height);
      });
      // the bar is another one, and the sheet at its side
      expect(must(document.querySelector<HTMLElement>("[data-status-line]")).dataset.rail).toBe(rail);
      expect((await shown()).querySelector("[data-view-appearance]")).not.toBeNull();
    }
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "View" })).toBeNull();
    });
    expect(screen.getByRole("application")).toHaveFocus();
  });

  it("comes to the side of a turned page once a form over it is gone", () => {
    mediaLists({
      "(hover: hover)": false,
      "(max-width: 639.98px), (max-height: 499.98px) and (pointer: coarse)": true,
    });
    viewport(390, 844);
    const { result } = renderHook(() => useSideOfSheet('[data-menu="sheet"]', true));
    const form = document.createElement("div");
    let gone: ReturnType<ReturnType<typeof overlayRef>>;
    act(() => {
      gone = overlayRef("dialog")(form);
    });
    act(() => {
      viewport(844, 390);
    });
    // drawn anew it would lie over the form
    expect(result.current).toBe("bottom");
    // the form goes after the page's last drawing for it, as its own closing ends
    act(() => {
      if (typeof gone === "function") gone();
    });
    expect(result.current).toBe("right");
  });

  /** A radio group's choices, each its name and whether it is on. */
  const radios = (el: HTMLElement) =>
    within(el)
      .getAllByRole("radio")
      .map((r) => [r.getAttribute("aria-label") ?? r.textContent.trim(), r.getAttribute("aria-checked")]);

  it("is the View sheet's Appearance group: the theme, the accent and the stage, one height, nowhere else", async () => {
    mediaLists();
    viewport(390, 844);
    const h = await phone();
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "View" }));
    const view = await screen.findByRole("dialog", { name: "View" });
    // the view's own rows first, then the group under its head
    const group = must(view.querySelector<HTMLElement>("[data-view-appearance]"));
    expect(within(group).getByRole("heading", { name: "Appearance" })).toBeInTheDocument();
    const rows = [...group.querySelectorAll<HTMLElement>("[data-sheet-row]")].map((r) => r.dataset.sheetRow);
    expect(rows).toEqual(["theme", "accent", "stage"]);
    const before = [...view.querySelectorAll<HTMLElement>("[data-sheet-row]")]
      .filter((r) => !group.contains(r))
      .map((r) => r.dataset.sheetRow);
    expect(before).not.toEqual(expect.arrayContaining(["theme"]));
    // the theme and the stage side by side in their words, the accent the system's list
    const theme = within(group).getByRole("radiogroup", { name: "Theme" });
    expect(radios(theme)).toEqual([
      ["Dark", "true"],
      ["Light", "false"],
      ["System", "false"],
    ]);
    expect(within(group).getByRole("combobox", { name: "Accent" })).toBeInTheDocument();
    const stage = within(group).getByRole("radiogroup", { name: "Stage" });
    expect(radios(stage).map(([n]) => n)).toEqual(["Minimal", "Screen light"]);
    // one height: a field's, every control of the sheet
    expect(theme.className).toContain("[--segmented-h:var(--spacing-input)]");
    expect(stage.className).toContain("[--segmented-h:var(--spacing-input)]");
    expect(view.querySelector('[data-slot="control-cluster"]')).toHaveClass("h-input");
    // a choice made there is the page's
    await user.click(within(stage).getByRole("radio", { name: "Screen light" }));
    expect(h.store.getState().stage).toBe("dynamic");
    // no two controls of the sheet share a name
    expect(twice(controlNames(view))).toEqual([]);
    await user.keyboard("{Escape}");
    // and nowhere else on the phone's window: the menu's sheet holds none of it
    await user.click(screen.getByRole("button", { name: APP_WORD }));
    const sheet = await screen.findByRole("dialog", { name: APP_WORD });
    for (const word of ["Theme", "Accent"]) expect(within(sheet).queryByText(word)).toBeNull();
  });
});

describe("the phone's bar hidden", () => {
  it("hides at its toggle, its row given to the stage, the arrow in the same corner; never full screen; kept", async () => {
    mediaLists();
    viewport(390, 844);
    const h = await phone();
    const user = userEvent.setup();
    const line = must(document.querySelector<HTMLElement>("[data-status-line]"));
    const toggle = screen.getByRole("button", { name: "Hide bar" });
    const tab = must(document.querySelector<HTMLElement>("[data-bar-corner]"));
    // shown: the row the bar's height, its end the arrow's place
    expect(line.className).toContain(BAR_HEIGHT.line);
    expect(must(line.querySelector("[data-bar-end]"))).toBeInTheDocument();
    expect(tab).toHaveAttribute("data-at", "foot");
    expect(tab).not.toHaveAttribute("data-away");
    await user.click(toggle);
    // the same control, named for what it does now; the bar without a row, slid off the page's foot, inert while away
    expect(toggle).toHaveAccessibleName("Show bar");
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    // its sign is one drawing beside it, folded over by its style
    expect(tab.querySelectorAll("svg")).toHaveLength(1);
    expect(toggle.querySelector("svg")).toBeNull();
    // beneath it the same line, wider and in the stage's colour, while the bar is hidden: a phone's case that reaches
    // under the sign may be of the sign's own colour
    const [rim, sign] = [...tab.querySelectorAll("path")];
    expect(must(rim)).toHaveAttribute("data-bar-rim");
    expect(must(rim).getAttribute("d")).toBe(must(sign).getAttribute("d"));
    const sheet = readFileSync(join(import.meta.dirname, "BarCorner.module.css"), "utf8").replace(/\s+/g, " ");
    expect(sheet).toContain(".chevron .rim { stroke: var(--stage); stroke-width: 4; stroke-opacity: 0;");
    expect(sheet).toContain(".corner[data-away] .rim { stroke-opacity: 1; }");
    expect(document.querySelector("[data-status-line]")).toBe(line);
    expect(document.querySelector("[data-bars-away]")).not.toBeNull();
    const holder = must(line.closest("[inert]"));
    expect(holder.className.split(" ")).toEqual(expect.arrayContaining(["absolute", "translate-y-full"]));
    expect(document.querySelector("[data-bar-corner]")).toBe(tab);
    expect(tab).toHaveAttribute("data-at", "foot");
    expect(tab).toHaveAttribute("data-away");
    // nothing of it anywhere else
    expect(screen.getAllByRole("button", { name: /^Show bar/ })).toEqual([toggle]);
    // not full screen, and kept in this browser
    expect(h.store.getState().immersive).toBe(false);
    expect(document.querySelector("[data-immersive]")).toBeNull();
    expect(h.deps.stored.get(BAR_KEY)).toBe("collapsed");
    // pressed, the phone has the keyboard; by the keyboard, the arrow keeps it
    expect(screen.getByRole("application")).toHaveFocus();
    toggle.focus();
    await user.keyboard("{Enter}");
    expect(toggle).toHaveFocus();
    expect(toggle).toHaveAccessibleName("Hide bar");
    expect(document.querySelector("[data-bars-away]")).toBeNull();
    expect(line.closest("[inert]")).toBeNull();
    expect(holder.className).not.toMatch(/absolute|translate-y-full/);
    expect(h.deps.stored.get(BAR_KEY)).toBe("shown");
  });

  it("stays hidden at the next start, as kept", async () => {
    mediaLists();
    viewport(390, 844);
    await phone({ [BAR_KEY]: "collapsed" });
    const line = must(document.querySelector<HTMLElement>("[data-status-line]"));
    expect(line.closest("[inert]")).not.toBeNull();
    expect(screen.getByRole("button", { name: "Show bar" })).toBeInTheDocument();
  });

  it("on a window turned on its side: the same bar along the glass's foot, hidden to the same arrow", async () => {
    // a phone turned on its side: a finger alone, a window too short for a tablet's
    mediaLists({
      "(hover: hover)": false,
      "(max-width: 639.98px), (max-height: 499.98px) and (pointer: coarse)": true,
    });
    viewport(844, 390);
    const h = await phone();
    const user = userEvent.setup();
    const line = must(document.querySelector<HTMLElement>("[data-status-line]"));
    expect(line).toHaveAttribute("data-rail", "right");
    expect(line.className).toContain(BAR_LENGTHWISE);
    // the order of the one under the stage
    const names = within(line)
      .getAllByRole("button")
      .map((b) => (b.getAttribute("aria-label") ?? b.textContent).replace(/:.*$/, ""));
    expect(names).toEqual(["Network", "Speed", "View", APP_WORD]);
    const tab = must(document.querySelector<HTMLElement>("[data-bar-corner]"));
    expect(tab).toHaveAttribute("data-at", "right");
    const toggle = screen.getByRole("button", { name: "Hide bar" });
    await user.click(toggle);
    expect(toggle).toHaveAccessibleName("Show bar");
    const holder = must(line.closest("[inert]"));
    expect(holder.className.split(" ")).toEqual(expect.arrayContaining(["absolute", "translate-x-full"]));
    expect(document.querySelector("[data-bar-corner]")).toBe(tab);
    expect(h.deps.stored.get(BAR_KEY)).toBe("collapsed");
  });
});

describe("a tablet's shell", () => {
  it("keeps the rail and the panel, its top bar's menus sheets a finger opens: no menu bar", async () => {
    // a tablet: a finger alone (no pointer that hovers, no fine one), a window too wide for a phone's
    mediaLists({ "(hover: hover)": false, "(pointer: coarse)": true, "(any-pointer: fine)": false });
    viewport(820, 1180);
    await phone();
    const user = userEvent.setup();
    expect(document.querySelector("[data-shell]")).toHaveAttribute("data-shell", "tablet");
    expect(screen.queryByRole("menubar")).toBeNull();
    expect(screen.getByRole("navigation", { name: "Menu sections" })).toBeInTheDocument();
    const menus = must(document.querySelector<HTMLElement>("[data-tablet-menus]"));
    expect(
      within(menus)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["Phone", "Emulator", "View", "Help"]);
    // the way back labelled, its words never hidden; no Stop in the bar
    const home = within(screen.getByRole("banner")).getByRole("button", { name: "All phones" });
    expect(home).toHaveTextContent("All phones");
    expect(home.querySelector(".sr-only, [class*='sr-only']")).toBeNull();
    expect(within(screen.getByRole("banner")).queryByRole("button", { name: "Stop the phone" })).toBeNull();
    // the palette's hint a button still, its key's hint gone: no keyboard is likely under a finger alone
    const hint = must(screen.getByRole("banner").querySelector<HTMLElement>("[data-palette-hint]"));
    expect(hint.querySelector("kbd")).toBeNull();
    // Help: an action sheet, the key map in it as in the desktop's Help menu
    await user.click(within(menus).getByRole("button", { name: "Help" }));
    const help = await screen.findByRole("menu", { name: "Help" });
    expect(help.closest('[data-slot="menu-sheet"]')).not.toBeNull();
    expect(within(help).getByRole("menuitem", { name: "Keyboard map" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    // the screen's size too: an action sheet like every other menu under a finger
    await user.click(screen.getByRole("button", { name: /^Size: / }));
    const size = await screen.findByRole("menu", { name: "Screen size" });
    expect(size.closest('[data-slot="menu-sheet"]')).not.toBeNull();
    expect(within(size).getByRole("menuitemradio", { name: /^Fit/ })).toBeInTheDocument();
  });

  it("gives the keyboard back to the phone as a menu a finger opened closes, and as a window its row opened does", async () => {
    mediaLists({ "(hover: hover)": false, "(pointer: coarse)": true, "(any-pointer: fine)": false });
    viewport(820, 1180);
    await phone();
    const user = userEvent.setup();
    const help = within(must(document.querySelector<HTMLElement>("[data-tablet-menus]"))).getByRole("button", {
      name: "Help",
    });
    const settings = within(screen.getByRole("banner")).getByRole("button", { name: "Settings" });
    const back = async (to: HTMLElement) => {
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await waitFor(() => {
        expect(to).toHaveFocus();
      });
    };
    const keys = must(document.querySelector<HTMLElement>("[data-phone-keys]"));
    for (const button of [help, settings]) {
      keys.focus();
      await user.click(button);
      await screen.findByRole("menu");
      await user.keyboard("{Escape}");
      await back(keys);
    }
    // a window, twice: its code is loaded at the first opening, the menu gone by then
    for (let times = 0; times < 2; times += 1) {
      await user.click(help);
      await user.click(within(await screen.findByRole("menu", { name: "Help" })).getByText("Quick guide"));
      const guide = await screen.findByRole("dialog", { name: "Quick guide" });
      // the sheet gone for good: the keyboard is the window's still
      await waitFor(() => {
        expect(document.querySelector('[data-slot="menu-sheet"]')).toBeNull();
      });
      await waitFor(() => {
        expect(guide.contains(document.activeElement)).toBe(true);
      });
      await user.keyboard("{Escape}");
      await back(keys);
    }
    // by a keyboard alone: back to the menu's button
    help.focus();
    await user.keyboard("{Enter}");
    await screen.findByRole("menu", { name: "Help" });
    await user.keyboard("{Escape}");
    await back(help);
  });

  it("opens its menu as a drawer beside the rail, below the top bar: the panel's width, no second rail, its × in the head", async () => {
    mediaLists({ "(hover: hover)": false, "(pointer: coarse)": true, "(any-pointer: fine)": false });
    viewport(820, 1180);
    await phone();
    const user = userEvent.setup();
    const rail = screen.getByRole("navigation", { name: "Menu sections" });
    // under the comfortable density the rail's icons carry their words
    expect(rail).toHaveAttribute("data-worded");
    expect(within(rail).getByRole("button", { name: "Configuration" })).toHaveTextContent("Config");
    await user.click(within(rail).getByRole("button", { name: "Status" }));
    const drawer = await screen.findByRole("dialog", { name: "Menu" });
    expect(drawer.style.top).not.toBe("");
    expect(drawer.style.left).toContain("var(--chrome-rail)");
    expect(drawer.className).toContain("w-[calc(var(--chrome-panel)-var(--chrome-rail))]");
    expect(within(drawer).queryByRole("navigation")).toBeNull();
    const head = must(drawer.querySelector<HTMLElement>('[data-slot="panel-header"]'));
    expect(head).toHaveTextContent("Status");
    expect(within(drawer).getAllByRole("button", { name: "Close" })).toEqual([
      within(head).getByRole("button", { name: "Close" }),
    ]);
  });
});

describe("the top bar's menus under a mouse", () => {
  it("give the keyboard back to the phone: one pressed, the next the mouse moved to, Settings, a window a row opened", async () => {
    mediaLists();
    await phone();
    const user = userEvent.setup();
    const keys = must(document.querySelector<HTMLElement>("[data-phone-keys]"));
    const title = (name: string) => within(screen.getByRole("menubar")).getByRole("menuitem", { name });
    const back = async (to: HTMLElement) => {
      await waitFor(() => {
        expect(screen.queryByRole("menu")).toBeNull();
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await waitFor(() => {
        expect(to).toHaveFocus();
      });
    };
    keys.focus();
    await user.click(title("Phone"));
    await screen.findByRole("menu", { name: "Phone" });
    await user.hover(title("Help"));
    await screen.findByRole("menu", { name: "Help" });
    await user.keyboard("{Escape}");
    await back(keys);
    await user.click(within(screen.getByRole("banner")).getByRole("button", { name: "Settings" }));
    await screen.findByRole("menu", { name: "Settings" });
    await user.keyboard("{Escape}");
    await back(keys);
    await user.click(title("Phone"));
    await user.click(await screen.findByRole("menuitem", { name: /^Export all content/ }));
    await screen.findByRole("dialog", { name: /^Export all content/ });
    await user.keyboard("{Escape}");
    await back(keys);
    // by the keyboard alone: back to the title it walked to
    title("Phone").focus();
    await user.keyboard("{Enter}");
    await screen.findByRole("menu", { name: "Phone" });
    await user.keyboard("{Escape}");
    await back(title("Phone"));
  });
});

describe("the menu's panel under a mouse", () => {
  it("hands the keyboard to the phone after each control and after a window it opens; a key leaves it there", async () => {
    mediaLists();
    await phone();
    const user = userEvent.setup();
    const keys = screen.getByRole("application");
    const panel = must(document.querySelector<HTMLElement>('[data-menu="expanded"]'));
    // the one button, whose word is Resume next
    const pause = within(panel).getByRole("button", { name: "Pause" });
    await user.click(pause);
    expect(keys).toHaveFocus();
    await user.click(within(panel).getByRole("radio", { name: "Unlimited" }));
    expect(keys).toHaveFocus();
    await user.click(within(panel).getByRole("button", { name: "Incoming call…" }));
    await screen.findByRole("dialog", { name: "Incoming call" });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(keys).toHaveFocus();
    });
    pause.focus();
    await user.keyboard("{Enter}");
    expect(pause).toHaveFocus();
  });

  it("hands it to the phone from an empty place, a control that is off and for a section shown by a click", async () => {
    mediaLists();
    await phone();
    const user = userEvent.setup();
    const keys = screen.getByRole("application");
    const body = must(document.querySelector<HTMLElement>("[data-section-body]"));
    await user.click(within(body).getByRole("heading", { name: "Power" }));
    expect(keys).toHaveFocus();
    await user.click(body);
    expect(keys).toHaveFocus();
    // a control that is off gets no click, and its press moves the keyboard to the ground around it
    await user.click(must(body.querySelector<HTMLElement>("button:disabled")));
    expect(keys).toHaveFocus();
    // between two choices, and between two menus' titles
    await user.click(must(body.querySelector<HTMLElement>('[role="radiogroup"]')));
    expect(keys).toHaveFocus();
    await user.click(screen.getByRole("menubar"));
    expect(keys).toHaveFocus();
    const status = within(screen.getByRole("navigation", { name: "Menu sections" })).getByRole("button", {
      name: "Status",
    });
    await user.click(status);
    expect(screen.getByRole("region", { name: "Status" })).toBeInTheDocument();
    expect(keys).toHaveFocus();
    within(screen.getByRole("navigation", { name: "Menu sections" }))
      .getByRole("button", { name: "Configuration" })
      .focus();
    await user.keyboard("{Enter}");
    expect(screen.getByRole("region", { name: "Configuration" })).toHaveFocus();
  });

  it("has handed the keyboard over as the click ends, for the key that comes at once", async () => {
    mediaLists();
    await phone();
    const panel = must(document.querySelector<HTMLElement>('[data-menu="expanded"]'));
    const pause = within(panel).getByRole("button", { name: "Pause" });
    pause.focus();
    fireEvent.click(pause, { detail: 1 });
    // no timer: a browser runs this before the next key
    await Promise.resolve();
    expect(screen.getByRole("application")).toHaveFocus();
  });
});

describe("the status bar under the menu's drawer", () => {
  it("starts the hint's words past the drawer while it stands over the bar's start, the meters in their place", async () => {
    // a narrower desktop window: the rail, its panel a drawer beside it over the stage and the bar's start
    mediaLists();
    viewport(820, 1180);
    await phone();
    const user = userEvent.setup();
    const bar = must(document.querySelector<HTMLElement>("[data-status-bar]"));
    const hint = must(bar.querySelector<HTMLElement>("[data-hint]"));
    const classes = bar.className;
    expect(hint.querySelector("[data-hint-past]")).toBeNull();
    const rail = screen.getByRole("navigation", { name: "Menu sections" });
    await user.click(within(rail).getByRole("button", { name: "Status" }));
    const drawer = await screen.findByRole("dialog", { name: "Menu" });
    expect(drawer.style.left).toContain("var(--chrome-rail)");
    // a room inside the hint alone, as wide as the drawer reaches; the bar itself (its fit, its meters) as it was
    expect(must(hint.querySelector("[data-hint-past]")).className).toContain("w-[calc(var(--chrome-panel)");
    expect(hint).toHaveClass("overflow-hidden");
    expect(bar.className).toBe(classes);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(hint.querySelector("[data-hint-past]")).toBeNull();
    });
  });
});

describe("the meters' registry", () => {
  it("stands a meter added to the list in each place it names: the desktop's status bar and the phone's line", async () => {
    const h = await phone();
    const p = h.store.getState().phone;
    if (p === null) throw new Error("no phone");
    const added: Meter = {
      id: "added",
      at: ["bar", "line"],
      View: () => <span data-added="">A meter added once</span>,
    };
    for (const place of ["bar", "line"] as const) {
      const { unmount } = renderIn(
        h,
        <TooltipProvider>
          <StatusItems
            status={p.status}
            dsp={h.store.getState().dsp}
            shape={barShape(1280)}
            place={place}
            meters={[...METERS, added]}
          />
        </TooltipProvider>,
      );
      expect(document.querySelectorAll("[data-added]")).toHaveLength(1);
      unmount();
    }
    // one placed in one place alone is in no other
    const { unmount } = renderIn(
      h,
      <TooltipProvider>
        <StatusItems
          status={p.status}
          dsp={h.store.getState().dsp}
          shape={barShape(1280)}
          place="line"
          meters={[{ ...added, at: ["bar"] }]}
        />
      </TooltipProvider>,
    );
    expect(document.querySelector("[data-added]")).toBeNull();
    unmount();
  });
});

describe("a phone that opens", () => {
  /** The demo clamshell, running and closed. */
  const clamshell = () => runningPhone("dies/ef56-0100/r1/final.nor", { mock: { tickMs: 20, skins: "poses" } });
  const button = () => must(document.querySelector<HTMLButtonElement>("[data-pose-switch]"));
  const pose = (h: Harness) => h.store.getState().phone?.pose ?? 0;

  it("has its lid before View in the desktop's bar, and the same in the Phone menu and the palette, not among the views", async () => {
    const h = await clamshell();
    expect(button()).toHaveAccessibleName("Open lid");
    const view = must(document.querySelector("[data-stage-view]"));
    expect(button().compareDocumentPosition(view) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const c = { s: h.store.getState(), full: false, narrow: false, links: { site: null } };
    for (const p of ["menubar", "palette"] as const) {
      const g = itemsFor(p, c).find((x) => x.id === "move");
      expect(g?.menu).toBe("Phone");
      expect(g?.items.map((i) => i.words)).toEqual(["Open lid"]);
    }
    for (const p of PLACEMENTS) expect(itemsFor(p, c).some((g) => g.id === "pose")).toBe(false);
    act(() => {
      button().click();
    });
    expect(pose(h)).toBe(1);
    expect(button()).toHaveAccessibleName("Close lid");
    expect(button()).toHaveTextContent(/^Lid$/);
    expect(h.store.getState().notice?.text).toBe("The phone is open");
  });

  it("has it on a phone's window before View and App, each with its sign, and nothing gives way to it", async () => {
    mediaLists();
    viewport(390, 844);
    const h = await clamshell();
    const controls = () => screen.getByRole("group", { name: "The phone's controls" });
    const names = (el: HTMLElement) =>
      within(el)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label")?.replace(/:.*$/, "") ?? b.textContent);
    // at a width: the lid's word, whole while nobody has opened it and there is the room
    const at = (width: number) => {
      act(() => {
        viewport(width, 640);
        window.dispatchEvent(new Event("resize"));
      });
      expect(names(controls())).toEqual([pose(h) === 0 ? "Open lid" : "Close lid", "View", APP_WORD]);
      expect(controls().querySelectorAll("svg")).toHaveLength(3);
      expect(names(must(document.querySelector<HTMLElement>("[data-toast-band]")))).toEqual(["Network", "Speed"]);
      return button().textContent;
    };
    expect([393, 360, 320].map(at)).toEqual(["Open lid", "Open lid", "Lid"]);
    act(() => {
      h.store.getState().setPose(1);
    });
    expect([430, 393, 360, 320].map(at)).toEqual(["Lid", "Lid", "Lid", "Lid"]);
  });

  it("stands out and says what it does until a phone was opened once in this browser, and nothing in a bar is filled", async () => {
    /** What stands out in the bar the button is in. */
    const told = () => {
      const bar = must(button().closest("[data-bars]"));
      expect(bar.querySelector('[data-variant="default"]')).toBeNull();
      return [...bar.querySelectorAll("[data-told]")].map((e) => e.textContent);
    };
    const h = await clamshell();
    expect(button()).toHaveTextContent(/^Open lid$/);
    expect(told()).toEqual(["Open lid"]);
    // by whatever way: its key, its picture, the menu
    act(() => {
      h.store.getState().setPose(1);
    });
    expect(button()).toHaveTextContent(/^Lid$/);
    expect(told()).toEqual([]);
    expect(JSON.parse(h.deps.stored.get(USED_KEY) ?? "{}")).toEqual({ opened: true });
    // a phone's window has the same item: used in one place, used in all
    h.store.getState().stop(true);
    cleanup();
    mediaLists();
    viewport(390, 844);
    const next = (kept: Record<string, string>) =>
      runningPhone("dies/ef56-0100/r1/final.nor", { mock: { tickMs: 20, skins: "poses" }, kept });
    const narrow = await next({});
    expect(told()).toEqual(["Open lid"]);
    narrow.store.getState().stop(true);
    cleanup();
    await next({ [USED_KEY]: '{"opened":true}' });
    expect(button()).toHaveTextContent(/^Lid$/);
    expect(told()).toEqual([]);
  });

  it("is not there on a phone that does not open", async () => {
    await phone();
    expect(document.querySelector("[data-pose-switch]")).toBeNull();
  });
});

/** An element that is there (a test's: it throws where a cast would hide a miss). */
function must<T extends Element>(el: T | null | undefined): T {
  if (!el) throw new Error("no such element");
  return el;
}

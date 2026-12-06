// SPDX-License-Identifier: MPL-2.0
// The developer options on the demo core: *Show developer options* (off unless chosen; a switch at the Configuration
// section's end, and the palette's command) and the menu's last section it shows (`useDeveloper`, `DeveloperGroup`),
// with its first controls, the dither's amount and kind, kept per browser and on the stage while the options are shown.

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createMockCore } from "../../core/mock";
import { DITHER_DEFAULT } from "../../model/screen/ditherSettings";
import { sectionsShown } from "../phone/registry/sections";
import { AppProvider } from "../../store/context";
import { createAppStore, ditherInUse, MENU_SECTIONS, menuSections } from "../../store/store";
import { fakeDeps, type Harness } from "../../test/harness";
import { DeveloperGroup } from "./DeveloperGroup";
import { useDeveloper } from "./useDeveloper";
// the dither's tiles, which the stage loads the first time a developer's dither is asked for: loaded with this file,
// so that a test's wait for them is their making, not the module's first transform on a busy host
import "../../model/screen/ditherTiles";
import { runningPhone } from "../../test/app";

type User = ReturnType<typeof userEvent.setup>;

const EVERYDAY = ["Actions", "Configuration", "Keyboard", "Snapshots", "Status", "Logs"];
const MEDIA_COMMAND = "Menu: Status › Camera and microphone";

/** The demo's phone running, the page on it; `kept`: what the browser kept before; `still`: the machine held still
 *  once it runs (the mock's `still`: its first ticks at once, then none), for a test of the page alone — the stage's
 *  dither — which a phone ticking every 20 ms would only slow, its renders crowding the test's own on a busy host. */
const phone = (kept: Record<string, string> = {}, still = false) =>
  runningPhone("phone:everyday", { mock: { tickMs: 20, still }, kept });

/** The menu's rail. */
function rail(): HTMLElement {
  return screen.getByRole("navigation", { name: "Menu sections" });
}

/** A section of the menu shown (its icon on the rail): its body. */
async function section(user: User, name: string): Promise<HTMLElement> {
  if (shown()[0] !== name) await user.click(within(rail()).getByRole("button", { name }));
  return screen.findByRole("region", { name });
}

/** The rail's icons, top to bottom. */
function icons(): HTMLElement[] {
  return [...rail().querySelectorAll<HTMLElement>("button[data-section]")];
}

/** The section the panel shows (none where it is hidden). */
function shown(): string[] {
  const body = document.querySelector<HTMLElement>('[data-menu="expanded"] [data-section-body]');
  return body ? [body.getAttribute("aria-label") ?? ""] : [];
}

/** The stage's own element. */
function stage(): HTMLElement {
  const el = document.querySelector<HTMLElement>("[data-stage-lights]");
  if (!el) throw new Error("no stage");
  return el;
}

/** A slider moved to `percent`, not yet let go. */
function move(slider: HTMLElement, percent: number): void {
  fireEvent.input(slider, { target: { value: String(percent) } });
}

/** …and let go: its value settled. */
function settle(slider: HTMLElement, percent: number): void {
  move(slider, percent);
  fireEvent.change(slider, { target: { value: String(percent) } });
}

/** The palette's commands that open a section of the menu, as it lists them for `typed`. */
async function paletteSections(h: Harness, user: User): Promise<string[]> {
  act(() => {
    h.store.getState().setPalette(true);
  });
  const palette = await screen.findByRole("dialog");
  await user.type(within(palette).getByRole("combobox"), "Menu:");
  const found = (await within(palette).findAllByRole("option"))
    .map((o) => o.textContent)
    .filter((t) => t.startsWith("Menu: "));
  await user.keyboard("{Escape}");
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  return found;
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the developer options", () => {
  it("are off unless chosen: one switch at the Configuration section's end, and no section of theirs", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const config = await section(user, "Configuration");
    expect(h.store.getState().developer).toBe(false);
    // the menu: its six sections, none the developer's — no icon, nothing of it in the page
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual(EVERYDAY);
    expect(screen.queryByRole("button", { name: "Developer" })).toBeNull();
    expect(document.querySelector('[data-section="developer"], [data-section-body="developer"]')).toBeNull();
    expect(screen.queryByRole("slider", { name: "Dither amount" })).toBeNull();
    const toggle = within(config).getByRole("switch", { name: "Show developer options" });
    expect(toggle).not.toBeChecked();
    // the last thing of the section, with where what it shows appears said under it
    const row = config.querySelector<HTMLElement>("[data-developer-switch]");
    expect(row?.nextElementSibling).toBeNull();
    expect(row?.querySelector("[data-developer-line]")).toHaveTextContent("Adds a Developer section to the menu.");
  });

  it("show a section of the menu of their own, the last, after Logs — and open nothing", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const config = await section(user, "Configuration");
    await user.click(within(config).getByRole("switch", { name: "Show developer options" }));
    expect(h.store.getState().developer).toBe(true);
    expect(h.deps.stored.get("ngfxe.developer")).toBe("on");
    // the seventh icon, after Logs; the menu stays where it was — Configuration shown, the switch still its last
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual([...EVERYDAY, "Developer"]);
    expect(shown()).toEqual(["Configuration"]);
    expect(h.store.getState().menu.section).toBe("config");
    expect(within(config).getByRole("switch", { name: "Show developer options" })).toBeChecked();
    expect(config.querySelector("[data-developer-switch]")?.nextElementSibling).toBeNull();
    expect(within(config).queryByRole("slider", { name: "Dither amount" })).toBeNull();
    // an icon as the others are: named, its sign, not the one shown
    const icon = within(rail()).getByRole("button", { name: "Developer" });
    expect(icon).not.toHaveAttribute("aria-current");
    expect(icon.querySelector("svg")).not.toBeNull();
    // it shows its section as the others do, and is kept
    await user.click(icon);
    expect(shown()).toEqual(["Developer"]);
    expect(h.deps.stored.get("ngfxe.menu.section")).toBe("developer");
    const body = screen.getByRole("region", { name: "Developer" });
    expect(within(body).getByRole("heading", { level: 3, name: "Dither" })).toBeInTheDocument();
    expect(within(body).getByRole("slider", { name: "Dither amount" })).toHaveValue("100");
    expect(within(body).getByRole("combobox", { name: "Dither kind" })).toHaveValue("blue");
    expect(within(body).getByRole("button", { name: "Reset the dither" })).toBeDisabled();
    await user.click(within(rail()).getByRole("button", { name: "Logs" }));
    await user.click(icon);
    expect(shown()).toEqual(["Developer"]);
  });

  it("take their section away when hidden: shown, the panel is at the first then", async () => {
    const h = await phone({ "ngfxe.developer": "on" });
    const user = userEvent.setup();
    await section(user, "Developer");
    expect(h.store.getState().menu.section).toBe("developer");
    // (the palette's command: the switch is another section's)
    act(() => {
      h.store.getState().setPalette(true);
    });
    const palette = await screen.findByRole("dialog");
    await user.type(within(palette).getByRole("combobox"), "developer options");
    await user.click(await within(palette).findByRole("option", { name: /Hide developer options/ }));
    expect(h.store.getState().developer).toBe(false);
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: null });
    expect(h.deps.stored.get("ngfxe.menu.section")).toBe("none");
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual(EVERYDAY);
    expect(shown()).toEqual(["Actions"]);
    expect(screen.queryByRole("region", { name: "Developer" })).toBeNull();
    // hidden while another section is shown: that one stays
    await user.click(within(rail()).getByRole("button", { name: "Status" }));
    act(() => {
      h.store.getState().setDeveloper(true);
    });
    act(() => {
      h.store.getState().setDeveloper(false);
    });
    expect(shown()).toEqual(["Status"]);
    // and a section the menu has not is not shown, whoever asks
    act(() => {
      h.store.getState().toggleSection("developer");
    });
    expect(h.store.getState().menu.section).toBe("status");
    const asked = h.store.getState().menu.asked;
    act(() => {
      h.store.getState().setMenu(true, "developer");
    });
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "status", asked });
    expect(h.deps.stored.get("ngfxe.menu.section")).toBe("status");
  });

  it("are in the keyboard's order only while shown: the icon after Logs'", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const tabbable = () =>
      [...rail().querySelectorAll<HTMLElement>("button")]
        .filter((el) => el.tabIndex >= 0 && !el.hasAttribute("disabled"))
        .map((el) => el.getAttribute("data-section") ?? el.getAttribute("aria-label") ?? el.textContent);
    // off: nothing of the developer's is there to be reached
    expect(tabbable()).not.toContain("developer");
    expect(tabbable().at(-1)).toBe("logs");
    // End, among the icons: the last is Logs'
    act(() => {
      icons()[0]?.focus();
    });
    await user.keyboard("{End}");
    expect(document.activeElement).toBe(within(rail()).getByRole("button", { name: "Logs" }));
    act(() => {
      h.store.getState().setDeveloper(true);
    });
    expect(tabbable().slice(-2)).toEqual(["logs", "developer"]);
    // the rail's keys take it as an icon: End is the developer's, Down from it the first, Up from the first it
    await user.keyboard("{End}");
    const icon = within(rail()).getByRole("button", { name: "Developer" });
    expect(document.activeElement).toBe(icon);
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(within(rail()).getByRole("button", { name: "Actions" }));
    await user.keyboard("{ArrowUp}{Enter}");
    expect(shown()).toEqual(["Developer"]);
  });

  it("have their icon on the rail only while shown; it shows the panel at their section", async () => {
    const h = await phone({ "ngfxe.menu": "collapsed" });
    const user = userEvent.setup();
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual(EVERYDAY);
    act(() => {
      h.store.getState().setDeveloper(true);
    });
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual([...EVERYDAY, "Developer"]);
    const icon = within(rail()).getByRole("button", { name: "Developer" });
    // an icon as the others: no words, the rail's last
    expect(icon.textContent).toBe("");
    expect(icon.querySelector("svg")).not.toBeNull();
    expect(icons().at(-1)).toBe(icon);
    // shown, the menu is not taken to it: no icon is the current one's but the section's that was
    expect(
      icons()
        .filter((b) => b.getAttribute("aria-current") === "true")
        .map((b) => b.getAttribute("aria-label")),
    ).toEqual(["Actions"]);
    await user.click(icon);
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "developer" });
    expect(shown()).toEqual(["Developer"]);
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByRole("region", { name: "Developer" }));
    });
    // hidden again: six icons, the first the current one
    act(() => {
      h.store.getState().setMenu(false);
    });
    expect(within(rail()).getByRole("button", { name: "Developer" })).toHaveAttribute("aria-current", "true");
    act(() => {
      h.store.getState().setDeveloper(false);
    });
    expect(icons().map((b) => b.getAttribute("aria-label"))).toEqual(EVERYDAY);
    expect(rail().querySelector('[aria-current="true"]')).toHaveAttribute("aria-label", "Actions");
  });

  it("read back a kept open section of theirs only while shown: else it is a name the menu does not know", async () => {
    // the sections the menu has, by the one switch
    expect(menuSections(false)).toEqual(["actions", "config", "keyboard", "snapshots", "status", "logs"]);
    expect(menuSections(true)).toEqual([...MENU_SECTIONS]);
    expect(MENU_SECTIONS.at(-1)).toBe("developer");
    expect(sectionsShown(false).map((s) => s.words)).toEqual(EVERYDAY);
    expect(sectionsShown(true).map((s) => s.words)).toEqual([...EVERYDAY, "Developer"]);
    expect(sectionsShown(true).map((s) => s.id)).toEqual([...MENU_SECTIONS]);
    // kept open, the options off since: Actions, as any unknown name
    const off = await phone({ "ngfxe.menu.section": "developer" });
    expect(off.store.getState().menu.section).toBe("actions");
    expect(shown()).toEqual(["Actions"]);
    expect(screen.queryByRole("button", { name: "Developer" })).toBeNull();
  });

  it("start at their section where it was left open and they are shown", async () => {
    const on = await phone({ "ngfxe.menu.section": "developer", "ngfxe.developer": "on" });
    expect(on.store.getState().menu.section).toBe("developer");
    expect(shown()).toEqual(["Developer"]);
    expect(screen.getByRole("region", { name: "Developer" })).toBeInTheDocument();
  });

  it("are the palette's too, from anywhere — and their section is its command only while it is there", async () => {
    const h = await phone();
    const user = userEvent.setup();
    // (and Status at its camera and microphone, the former Media section's command)
    expect(await paletteSections(h, user)).toEqual([...EVERYDAY.map((n) => `Menu: ${n}`), MEDIA_COMMAND]);
    act(() => {
      h.store.getState().setPalette(true);
    });
    const palette = await screen.findByRole("dialog");
    await user.type(within(palette).getByRole("combobox"), "developer");
    await user.click(await within(palette).findByRole("option", { name: /Show developer options/ }));
    expect(h.store.getState().developer).toBe(true);
    // shown from the palette: the menu is where it was
    expect(shown()).toEqual(["Actions"]);
    expect(await paletteSections(h, user)).toEqual([
      ...[...EVERYDAY, "Developer"].map((n) => `Menu: ${n}`),
      MEDIA_COMMAND,
    ]);
    act(() => {
      h.store.getState().setPalette(true);
    });
    const again = await screen.findByRole("dialog");
    await user.type(within(again).getByRole("combobox"), "developer");
    expect(await within(again).findByRole("option", { name: /Hide developer options/ })).toBeInTheDocument();
    // its section's command shows it, the keyboard on its body
    await user.click(within(again).getByRole("option", { name: "Menu: Developer" }));
    expect(shown()).toEqual(["Developer"]);
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByRole("region", { name: "Developer" }));
    });
  });

  it("stand on the menu's three surfaces as every section does: the kit's well, its controls on the control surface", async () => {
    await phone({ "ngfxe.developer": "on" });
    const user = userEvent.setup();
    const body = await section(user, "Developer");
    // the panel's head names it, on the panel's own surface
    const panel = screen.getByRole("complementary", { name: "Menu" }).querySelector('[data-menu="expanded"]');
    expect(panel?.className).toContain("bg-(--menu-bar)");
    expect(panel?.querySelector('[data-slot="panel-header"]')).toHaveTextContent("Developer");
    // its body: the kit's well surface, scrolling inside itself
    const well = body.querySelector<HTMLElement>("[data-menu-well]");
    expect(well).toHaveAttribute("data-surface", "well");
    expect(well?.querySelector("[data-menu-scroll]")?.className).toContain("overflow-y-auto");
    // flat on the well, no box of its own; Reset a ghost button in the group's head, as every section's action (the
    // well's controls stand on the control surface: the kit's well sets their `--card`)
    expect(body.querySelector("[data-dither-controls]")?.className).not.toContain("border");
    const reset = within(body).getByRole("button", { name: "Reset the dither" });
    expect(reset).toHaveAttribute("data-variant", "ghost");
    expect(reset.closest('[data-slot="section-head"]')).not.toBeNull();
  });

  it("show their controls through one mechanism: a group that renders nothing while they are off", async () => {
    const core = createMockCore({ tickMs: 20 });
    const store = createAppStore(core, fakeDeps());
    await store.getState().start();
    function Probe() {
      return <span data-testid="on">{String(useDeveloper())}</span>;
    }
    render(
      <AppProvider store={store} core={core}>
        <Probe />
        <DeveloperGroup title="Later">
          <button type="button">a developer&apos;s control</button>
        </DeveloperGroup>
      </AppProvider>,
    );
    expect(screen.getByTestId("on")).toHaveTextContent("false");
    expect(screen.queryByRole("button", { name: "a developer's control" })).toBeNull();
    act(() => {
      store.getState().setDeveloper(true);
    });
    expect(screen.getByTestId("on")).toHaveTextContent("true");
    expect(screen.getByRole("button", { name: "a developer's control" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Later" })).toBeInTheDocument();
  });

  it("set the dither's kind and amount: kept, and on the stage while the options are shown", async () => {
    const made: string[] = [];
    vi.spyOn(URL, "createObjectURL").mockImplementation(() => {
      made.push(`blob:tile-${made.length}`);
      return made[made.length - 1] ?? "";
    });
    const gone = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
    const h = await phone({ "ngfxe.developer": "on" }, true);
    const user = userEvent.setup();
    const body = await section(user, "Developer");
    // today's: nothing made, nothing marked — the committed tile is the sheet's
    expect(ditherInUse(h.store.getState())).toBe(DITHER_DEFAULT);
    expect(stage()).not.toHaveAttribute("data-dither");
    const kind = within(body).getByRole("combobox", { name: "Dither kind" });
    expect(
      within(kind)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["Fine noise", "Plain noise", "Ordered pattern", "Coarse grain", "None"]);
    // every mark the stage takes from the choice on, each change's record holding the mark before it (the tile may
    // come at once — the stage shown long enough — or a moment later: what is checked is the order, not an instant)
    const before: (string | null)[] = [];
    const marks = new MutationObserver((records) => {
      before.push(...records.map((r) => r.oldValue));
    });
    marks.observe(stage(), { attributeFilter: ["data-dither"], attributeOldValue: true });
    await user.selectOptions(kind, "ordered");
    expect(h.store.getState().dither).toEqual({ kind: "ordered", amount: 1 });
    expect(h.deps.stored.get("ngfxe.dither.kind")).toBe("ordered");
    expect(h.deps.stored.get("ngfxe.dither.amount")).toBe("100");
    expect(body.querySelector("[data-dither-line]")).toHaveTextContent("8 × 8 pattern; visible up close.");
    await waitFor(() => {
      expect(stage()).toHaveAttribute("data-dither", "ordered");
    });
    before.push(...marks.takeRecords().map((r) => r.oldValue));
    marks.disconnect();
    // never the default's tile while another is being made: none, then its own two pictures
    expect([...before, stage().getAttribute("data-dither")]).toEqual([null, "none", "ordered"]);
    expect(made).toHaveLength(2);
    expect(stage().style.getPropertyValue("--stage-dither-plus")).toBe('url("blob:tile-0")');
    expect(stage().style.getPropertyValue("--stage-dither-minus")).toBe('url("blob:tile-1")');
    // another amount: its own pictures, the ones before let go
    settle(within(body).getByRole("slider", { name: "Dither amount" }), 200);
    expect(h.store.getState().dither).toEqual({ kind: "ordered", amount: 2 });
    await waitFor(() => {
      expect(made).toHaveLength(4);
    });
    expect(gone).toHaveBeenCalledWith("blob:tile-0");
    // none: no dither at all, its amount nothing to set
    await user.selectOptions(kind, "none");
    expect(stage()).toHaveAttribute("data-dither", "none");
    expect(within(body).getByRole("slider", { name: "Dither amount" })).toBeDisabled();
    // the options hidden (the Configuration section's switch): what they set applies no more — today's stage — and
    // comes back with them
    const config = await section(user, "Configuration");
    await user.click(within(config).getByRole("switch", { name: "Show developer options" }));
    expect(ditherInUse(h.store.getState())).toBe(DITHER_DEFAULT);
    expect(stage()).not.toHaveAttribute("data-dither");
    expect(stage().style.getPropertyValue("--stage-dither-plus")).toBe("");
    expect(h.store.getState().dither).toEqual({ kind: "none", amount: 2 });
    await user.click(within(config).getByRole("switch", { name: "Show developer options" }));
    expect(stage()).toHaveAttribute("data-dither", "none");
    const again = await section(user, "Developer");
    await user.click(within(again).getByRole("button", { name: "Reset the dither" }));
    expect(h.store.getState().dither).toEqual({ kind: "blue", amount: 1 });
    expect(stage()).not.toHaveAttribute("data-dither");
  });

  it("draw the dither exaggerated and lay a banding test strip: each off unless asked, never kept", async () => {
    const made: string[] = [];
    vi.spyOn(URL, "createObjectURL").mockImplementation(() => {
      made.push(`blob:tile-${made.length}`);
      return made[made.length - 1] ?? "";
    });
    vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
    const h = await phone({ "ngfxe.developer": "on" }, true);
    const user = userEvent.setup();
    const body = await section(user, "Developer");
    const x20 = within(body).getByRole("switch", { name: "Exaggerate ×20" });
    const strip = within(body).getByRole("switch", { name: "Banding test strip" });
    expect(x20).not.toBeChecked();
    expect(strip).not.toBeChecked();
    expect(x20).toHaveAccessibleDescription("Not kept.");
    expect(strip).toHaveAccessibleDescription("Not kept.");
    // off: the stage as it was — today's dither unmarked, nothing made, no strip
    expect(stage()).not.toHaveAttribute("data-dither");
    expect(stage().querySelector("[data-stage-strip]")).toBeNull();
    // ×20: today's kind and amount drawn twenty times stronger, its own two pictures
    await user.click(x20);
    expect(h.store.getState().ditherExaggerated).toBe(true);
    await waitFor(() => {
      expect(stage()).toHaveAttribute("data-dither", "blue");
    });
    expect(stage()).toHaveAttribute("data-dither-gain", "20");
    expect(made).toHaveLength(2);
    // the strip: across the stage behind the phone, its own dither under its light
    await user.click(strip);
    const laid = stage().querySelector("[data-stage-strip]");
    expect(laid?.querySelector(".stage-dither[data-strip-dither]")).not.toBeNull();
    expect(laid?.querySelector(".stage-strip-light")).not.toBeNull();
    // off again: the dither as set, no strip
    await user.click(x20);
    await waitFor(() => {
      expect(stage()).not.toHaveAttribute("data-dither");
    });
    expect(stage()).not.toHaveAttribute("data-dither-gain");
    await user.click(x20);
    // no dither to draw stronger: the switch waits
    await user.selectOptions(within(body).getByRole("combobox", { name: "Dither kind" }), "none");
    expect(x20).toBeDisabled();
    // nothing of either kept
    expect([...h.deps.stored.keys()].filter((k) => /exagger|strip|band/i.test(k))).toEqual([]);
    // the options hidden: both off, and nothing of them on the stage
    const config = await section(user, "Configuration");
    await user.click(within(config).getByRole("switch", { name: "Show developer options" }));
    expect(stage().querySelector("[data-stage-strip]")).toBeNull();
    expect(stage()).not.toHaveAttribute("data-dither-gain");
    expect([h.store.getState().ditherExaggerated, h.store.getState().bandingStrip]).toEqual([false, false]);
  });
});

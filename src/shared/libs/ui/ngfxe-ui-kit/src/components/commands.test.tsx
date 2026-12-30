// SPDX-License-Identifier: MPL-2.0
// What a placement's blocks say of what cannot act now, in each of their three shapes (`./commands.tsx`), and a sheet's
// items that are rows of their own.

import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { LayoutProvider } from "../layout";
import type { Placed } from "../registry";
import { MenubarBlocks, MenuBlocks, SheetBlocks } from "./commands";
import { Menu, MenuContent, MenuTrigger } from "./menu";
import { Menubar, MenubarContent, MenubarMenu, MenubarTrigger } from "./menubar";
import { TabLabel, Tabs, TabsList, TabsTrigger } from "./tabs";

afterEach(cleanup);

const LID = "Open lid first";
const FILLS = "Fills the screen";
const run = vi.fn();
const placed = (part: Partial<Placed> & Pick<Placed, "id" | "kind" | "items">): Placed => ({
  menu: "View",
  joined: false,
  ...part,
});
const WAYS = placed({
  id: "ways",
  kind: "choice",
  label: "Shown as",
  compact: "rows",
  items: [
    { id: "large", words: "Screen and keys", disabled: true, hint: LID, run },
    { id: "whole", words: "Whole phone", on: true, run },
  ],
});
const SIZE = placed({
  id: "size",
  kind: "choice",
  label: "Screen size",
  sub: { title: "Screen size", aside: "Fit (2×)" },
  compact: "stepper",
  items: ["Fit", "Real"].map((words) => ({ id: words, words, disabled: true, hint: FILLS, run })),
});
const LOOK = placed({
  id: "look",
  kind: "choice",
  label: "Look",
  compact: "select",
  items: ["Photo", "Generic"].map((words) => ({ id: words, words, disabled: true, hint: "Whole phone only", run })),
});
const ROUND = (grey: boolean) =>
  placed({
    id: "round",
    kind: "actions",
    compact: "rows",
    items: [{ id: "round", words: "Turn round", ...(grey ? { disabled: true, hint: "It follows" } : {}), run }],
  });
const row = (id: string) => {
  const el = document.querySelector<HTMLElement>(`[data-sheet-row="${id}"]`);
  if (el === null) throw new Error(`no row ${id}`);
  return el;
};

describe("a sheet's rows", () => {
  it("show the one in force of a few as every segment does, a step's row too, and each tick of several with its mark", () => {
    run.mockClear();
    const theme = placed({
      id: "theme",
      kind: "choice",
      label: "Theme",
      compact: "segments",
      items: ["Dark", "Light"].map((words, i) => ({ id: words, words, on: i === 0, run })),
    });
    const size = placed({
      id: "size",
      kind: "choice",
      label: "Screen size",
      compact: "stepper",
      items: [
        { id: "less", words: "Smaller", step: -1, run },
        { id: "Fit", words: "Fit", on: true, run },
        { id: "Real", words: "Real", run },
        { id: "more", words: "Larger", step: 1, run },
      ],
    });
    const views = placed({
      id: "views",
      kind: "ticks",
      label: "Views",
      compact: "chips",
      items: ["Front", "Back", "Left"].map((words, i) => ({ id: words, words, on: i < 2, run })),
    });
    render(<SheetBlocks blocks={[theme, size, views]} />);
    const [dark, light, fit, real] = ["Dark", "Light", "Fit", "Real"].map((name) =>
      screen.getByRole("radio", { name }),
    );
    expect([dark, light, fit, real].map((x) => x?.getAttribute("aria-checked"))).toEqual([
      "true",
      "false",
      "true",
      "false",
    ]);
    expect(fit?.className).toBe(dark?.className);
    expect(fit?.querySelector("svg")).toBeNull();
    const ticks = within(screen.getByRole("group", { name: "Views" })).getAllByRole("checkbox");
    expect(ticks.map((t) => [t.getAttribute("aria-checked"), t.querySelector("svg") !== null])).toEqual([
      ["true", true],
      ["true", true],
      ["false", false],
    ]);
    // nothing in a sheet says it by a pressed button
    expect(document.querySelector("[aria-pressed]")).toBeNull();
    for (const name of ["Real", "Smaller", "Larger"])
      fireEvent.click(screen.getByRole(name === "Real" ? "radio" : "button", { name }));
    for (const t of ticks) fireEvent.click(t);
    expect(run).toHaveBeenCalledTimes(6);
  });

  it("keep the keyboard on a stepper's step at its last size, where it does nothing", () => {
    run.mockClear();
    const size = (last: boolean) =>
      placed({
        id: "size",
        kind: "choice",
        label: "Screen size",
        compact: "stepper",
        items: [
          { id: "Fit", words: "Fit", on: true, run },
          { id: "more", words: "Larger", step: 1, disabled: last, run },
        ],
      });
    const { rerender } = render(<SheetBlocks blocks={[size(false)]} />);
    const more = screen.getByRole<HTMLButtonElement>("button", { name: "Larger" });
    more.focus();
    fireEvent.click(more);
    rerender(<SheetBlocks blocks={[size(true)]} />);
    expect(screen.getByRole("button", { name: "Larger" })).toBe(more);
    expect([more.getAttribute("aria-disabled"), more.disabled]).toEqual(["true", false]);
    expect(document.activeElement).toBe(more);
    fireEvent.click(more);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("have beside a name what is in force in one line with it, out of sight where the row has no room", () => {
    const size = placed({
      id: "size",
      kind: "choice",
      label: "Screen size",
      sub: { title: "Screen size", aside: "2×" },
      compact: "stepper",
      items: [{ id: "Fit", words: "Fit", on: true, run }],
    });
    render(<SheetBlocks blocks={[size]} />);
    const aside = row("size").querySelector("[data-sheet-aside]");
    expect(aside?.parentElement?.textContent).toBe("Screen size2×");
    expect(aside?.parentElement?.className.split(" ")).toEqual(
      expect.arrayContaining(["h-lh", "w-min", "grow", "flex-wrap", "overflow-hidden"]),
    );
  });

  it("are a choice's items with a tick on the one in force, a drawing before each, what is grey saying why", () => {
    run.mockClear();
    render(<SheetBlocks blocks={[WAYS]} signs={{ large: <i data-sign="large" />, whole: <i data-sign="whole" /> }} />);
    const ways = within(screen.getByRole("radiogroup", { name: "Shown as" })).getAllByRole("radio");
    expect(ways.map((w) => [w.textContent, w.getAttribute("aria-checked"), w.matches(":disabled")])).toEqual([
      [`Screen and keys${LID}`, "false", true],
      ["Whole phone", "true", false],
    ]);
    expect(ways.map((w) => w.firstElementChild?.getAttribute("data-sign"))).toEqual(["large", "whole"]);
    expect(ways.map((w) => w.querySelector("svg") !== null)).toEqual([false, true]);
    for (const w of ways) fireEvent.click(w);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("have the reason in the control's place while all of it is grey", () => {
    render(<SheetBlocks blocks={[SIZE, LOOK]} />);
    expect(row("size").textContent).toBe(`Screen size${FILLS}`);
    expect(row("look").textContent).toBe("LookWhole phone only");
    expect(document.querySelectorAll("button, select")).toHaveLength(0);
    expect(screen.getByRole("group", { name: "Look" }).getAttribute("aria-disabled")).toBe("true");
  });

  it("run an action wherever they are pressed, and say why they can't", () => {
    run.mockClear();
    render(<SheetBlocks blocks={[ROUND(false)]} />);
    fireEvent.click(screen.getByRole("button", { name: "Turn round" }));
    expect(run).toHaveBeenCalledTimes(1);
    cleanup();
    render(<SheetBlocks blocks={[ROUND(true)]} />);
    expect(screen.getByRole("button").matches(":disabled")).toBe(true);
    expect(row("round").textContent).toBe("Turn roundIt follows");
  });
});

describe("a menu's blocks", () => {
  it("say why beside the name of one that is grey, under the words of an item that is grey alone", () => {
    render(
      <LayoutProvider layout={{ pointer: { fine: true, coarse: false, hover: true }, viewport: "large" }}>
        <Menu open>
          <MenuTrigger>
            <button type="button">View</button>
          </MenuTrigger>
          <MenuContent title="View">
            <MenuBlocks blocks={[WAYS, LOOK]} />
          </MenuContent>
        </Menu>
      </LayoutProvider>,
    );
    const labels = [...document.querySelectorAll('[data-slot="dropdown-menu-label"]')].map((l) => l.textContent);
    expect(labels).toEqual(["Shown as", "LookWhole phone only"]);
    expect(screen.getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual([
      `Screen and keys${LID}`,
      "Whole phone",
      "Photo",
      "Generic",
    ]);
  });

  it("say it at the end of a menu bar's rows, and keep the submenu of one that is grey shut", () => {
    render(
      <Menubar defaultValue="view">
        <MenubarMenu value="view">
          <MenubarTrigger>View</MenubarTrigger>
          <MenubarContent>
            <MenubarBlocks blocks={[WAYS, SIZE, LOOK]} />
          </MenubarContent>
        </MenubarMenu>
      </Menubar>,
    );
    const size = screen.getByRole("menuitem", { name: /^Screen size/ });
    expect(size.textContent).toBe(`Screen size${FILLS}`);
    expect(size.getAttribute("aria-disabled")).toBe("true");
    expect(screen.getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual([
      `Screen and keys${LID}`,
      "Whole phone",
      "Photo",
      "Generic",
    ]);
  });
});

describe("a strip's tab", () => {
  it("shows its short word however wide the strip is, and is called by its whole name", () => {
    render(
      <Tabs value="snaps">
        <TabsList variant="strip">
          <TabsTrigger value="snaps">
            <TabLabel short="Snaps">Snapshots</TabLabel>
          </TabsTrigger>
        </TabsList>
      </Tabs>,
    );
    const tab = screen.getByRole("tab", { name: "Snapshots" });
    const drawn = [...tab.querySelectorAll("span")].filter((s) => !s.classList.contains("sr-only"));
    expect(drawn.map((s) => s.textContent)).toEqual(["Snaps"]);
    expect(drawn[0]?.className).not.toMatch(/hidden/);
  });
});

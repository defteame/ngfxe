// SPDX-License-Identifier: MPL-2.0
// The Structure panel (`./Structure.tsx`, `./PackageTree.tsx`, `./StructureAsks.tsx`) and the top row's breadcrumb
// (`./Crumbs.tsx`) over a session of the tests' package (a picture look of a front and a back, and a generic look).

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { SkinPackage } from "@ngfxe/core";

import { testPackage } from "../../test/skinDoc";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";

import { Canvas } from "./Canvas";
import { Crumbs } from "./Crumbs";
import { Properties } from "./Properties";
import { createSession, docNow, SessionContext } from "./session";
import { Structure } from "./Structure";
import { StructureAsks } from "./StructureAsks";
import { selectNode, structureOf } from "./structureState";
import { voiceOf } from "./voice";

const PKG: SkinPackage = {
  id: "test-fold",
  title: "A test fold",
  built_in: false,
  skins: [],
  fits: ["TF-1"],
  findings: [],
  files: [],
  front: null,
};

/** The panel, the breadcrumb, the asks and the properties over a session of the tests' package. */
function shown() {
  const session = createSession(PKG, testPackage(), {});
  render(
    <TooltipProvider>
      <SessionContext value={session}>
        <Crumbs />
        <Structure />
        <StructureAsks />
        <Properties />
      </SessionContext>
    </TooltipProvider>,
  );
  return { session, user: userEvent.setup() };
}

const said = (s: ReturnType<typeof createSession>) => voiceOf(s).getState().said.words;

describe("the Structure panel", () => {
  it("shows the package, its looks and a picture look's views, the one shown marked, and shows a view from its row", async () => {
    const { session, user } = shown();
    const tree = screen.getByRole("tree", { name: "The skin" });
    const rows = within(tree)
      .getAllByRole("treeitem")
      .map((r) => r.getAttribute("aria-label"));
    expect(rows).toEqual([
      "A test fold, the skin, 2 looks",
      "Silver, a picture look, 2 views, shown",
      "Open · Front, 4 keys, shown",
      "Open · Back, 0 keys",
      "Plain, a generic look, colours",
    ]);
    expect(screen.getByRole("treeitem", { name: /^Silver, / })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("treeitem", { name: /^Open · Front, / })).toHaveAttribute("data-current");
    // a name on one line under a pointer, cut, the whole of it in a tooltip (two lines under a finger: the editor's)
    const name = screen.getByRole("treeitem", { name: /^Open · Back, / }).querySelector("span[title]");
    expect(name?.getAttribute("title")).toBe("Open · Back");
    expect(name?.className).toMatch(/(^| )truncate( |$)/);
    expect(name?.className).not.toMatch(/line-clamp/);
    // a view shown from its row: the canvas's, the breadcrumb's, its lists' head
    await user.click(screen.getByRole("treeitem", { name: /^Open · Back, / }));
    expect(session.getState().view).toEqual({ look: 0, view: 1 });
    expect(screen.getByRole("button", { name: "View: Open · Back" })).toBeInTheDocument();
    expect(screen.getByRole("tree", { name: "Silver · Open · Back" })).toBeInTheDocument();
    // the package's row: its details in the properties
    await user.click(screen.getByRole("treeitem", { name: /the skin,/ }));
    expect(structureOf(session).getState().node).toEqual({ kind: "package" });
    expect(screen.getByLabelText("Description")).toBeInTheDocument();
    // a generic look shown from the breadcrumb: its fields, its colours among them
    await user.click(screen.getByRole("button", { name: "Look: Silver" }));
    await user.click(screen.getByRole("menuitemradio", { name: "Plain" }));
    expect(session.getState().view.look).toBe(1);
    act(() => {
      selectNode(session, null);
    });
    expect(screen.getByRole("radio", { name: "Generic" })).toBeChecked();
    expect(screen.getByLabelText("Key held")).toHaveValue("");
  });

  it("marks the chosen row and the view shown without the accent: a tree says where one is", async () => {
    const { user } = shown();
    const line = (name: RegExp) => screen.getByRole("treeitem", { name }).firstElementChild;
    const classes = (e: Element | null | undefined) => (e?.getAttribute("class") ?? "").split(/\s+/);
    await user.click(screen.getByRole("treeitem", { name: /the skin,/ }));
    // chosen: the neutral fill and no line, its icon and what it holds in the text's colour
    expect(classes(line(/the skin,/))).toContain("bg-nav-current");
    expect(line(/the skin,/)?.className).not.toMatch(/selected/);
    expect(classes(line(/the skin,/)?.querySelector(":scope > svg"))).toContain("text-foreground");
    await user.click(screen.getByRole("treeitem", { name: /^Open · Back, / }));
    expect(classes(within(screen.getByRole("treeitem", { name: /^Open · Back, / })).getByText("0 keys"))).toContain(
      "text-foreground",
    );
    expect(classes(line(/the skin,/))).not.toContain("bg-nav-current");
    // the view shown: its bar in the text's colour
    expect(classes(line(/^Open · Back, /)?.firstElementChild)).toContain("bg-foreground");
  });

  it("keeps the view shown whole in sight in the skin part as it is picked from the breadcrumb", async () => {
    const seen = vi.spyOn(Element.prototype, "scrollIntoView");
    const { user } = shown();
    seen.mockClear();
    await user.click(screen.getByRole("button", { name: "View: Open · Front" }));
    await user.click(screen.getByRole("menuitemradio", { name: /^Open · Back/ }));
    const row = screen.getByRole("treeitem", { name: /^Open · Back, / }).firstElementChild;
    expect(seen.mock.contexts).toContain(row);
    expect(seen).toHaveBeenCalledWith({ block: "nearest" });
    // clear of the part's faded edges
    expect(document.querySelector("[data-skin-package-part]")?.className).toMatch(/(^| )scroll-py-6( |$)/);
  });

  it("scrolls the skin part as a look's row is dragged past its edge, so the drop line comes into sight", async () => {
    shown();
    const part = screen.getByRole("tree", { name: "The skin" }).closest<HTMLElement>("[data-skin-package-part]");
    if (part === null) throw new Error("no skin part");
    // the part 60 px tall at 100, scrolled 60 down its 120: Silver's row (0 to 30) above it, Plain's (90 to 120) in it
    let top = 60;
    Object.defineProperty(part, "scrollTop", {
      configurable: true,
      get: () => top,
      set: (v: number) => {
        top = Math.min(Math.max(v, 0), 60);
      },
    });
    const rows: Record<string, number> = { "look:0": 0, "look:1": 90 };
    const rowOf = (el: Element) => {
      const node = el.parentElement?.getAttribute("data-node");
      return node !== null && node !== undefined && el.parentElement?.firstElementChild === el ? rows[node] : undefined;
    };
    const box = (y: number, h: number) => new DOMRect(0, y, 240, h);
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      if (this === part) return box(100, 60);
      const at = rowOf(this);
      return at === undefined ? box(0, 0) : box(100 + at - top, 30);
    });
    vi.spyOn(document, "elementFromPoint").mockImplementation((_x: number, y: number) => {
      const node = Object.entries(rows).find(([, at]) => y >= 100 + at - top && y < 130 + at - top)?.[0];
      return node === undefined ? null : (document.querySelector(`[data-node="${node}"] > div`) ?? null);
    });
    // Plain's row pressed and dragged above the part: the part scrolls up to its top, the line before Silver
    const plain = screen.getByRole("treeitem", { name: /^Plain, / });
    fireEvent.pointerDown(plain, { pointerType: "mouse", button: 0, clientX: 40, clientY: 145 });
    fireEvent.pointerMove(window, { pointerType: "mouse", clientX: 40, clientY: 120 });
    fireEvent.pointerMove(window, { pointerType: "mouse", clientX: 40, clientY: 60 });
    await waitFor(() => {
      expect(top).toBe(0);
    });
    const silver = screen.getByRole("treeitem", { name: /^Silver, / });
    await waitFor(() => {
      expect(silver.querySelector("[data-drop]")).toHaveAttribute("data-drop", "before");
    });
    fireEvent.pointerUp(window, { pointerType: "mouse", clientX: 40, clientY: 60 });
  });

  it("walks the package's rows by the keys: Up and Down select, Left and Right fold and open, Enter shows", async () => {
    const { session, user } = shown();
    const front = screen.getByRole("treeitem", { name: /^Open · Front, / });
    // one tab stop: the view shown's row
    expect(front).toHaveAttribute("tabindex", "0");
    act(() => {
      front.focus();
    });
    await user.keyboard("{ArrowDown}");
    const back = screen.getByRole("treeitem", { name: /^Open · Back, / });
    expect(back).toHaveFocus();
    expect(structureOf(session).getState().node).toEqual({ kind: "view", look: 0, view: 1 });
    await user.keyboard("{Enter}");
    expect(session.getState().view).toEqual({ look: 0, view: 1 });
    // Left: to the look; Left again folds it; Right opens it again
    await user.keyboard("{ArrowLeft}");
    const silver = screen.getByRole("treeitem", { name: /^Silver, / });
    expect(silver).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(silver).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("treeitem", { name: /^Open · Back, / })).toBeNull();
    await user.keyboard("{ArrowRight}");
    expect(silver).toHaveAttribute("aria-expanded", "true");
  });

  it("folds and opens a look by its twisty, the focus left on the row pressed before, so no ring is drawn round it", async () => {
    const { user } = shown();
    const silver = screen.getByRole("treeitem", { name: /^Silver, / });
    await user.click(silver);
    expect(silver).toHaveFocus();
    const twisty = silver.querySelector<HTMLButtonElement>(":scope > div > button");
    if (twisty === null) throw new Error("no twisty");
    await user.click(twisty);
    expect(silver).toHaveAttribute("aria-expanded", "false");
    expect(twisty).not.toHaveFocus();
    expect(silver).toHaveFocus();
    // the keys go on from the row
    await user.keyboard("{ArrowRight}");
    expect(silver).toHaveAttribute("aria-expanded", "true");
  });

  it("holds a look's actions in its menu, renames it in place, and asks before taking placed work out", async () => {
    const { session, user } = shown();
    const silver = screen.getByRole("treeitem", { name: /^Silver, / });
    await user.click(within(silver).getByRole("button", { name: "More for Silver" }));
    const items = screen.getAllByRole("menuitem").map((m) => m.textContent);
    expect(items).toEqual([
      "Show on the canvasEnter",
      "RenameF2",
      "DuplicateCtrl+D",
      "Add view…",
      "Move upAlt+↑",
      "Move downAlt+↓",
      "Delete look…Del",
    ]);
    // its kind a choice, the look's own ticked, each with its icon so that the three stand in one column
    const kinds = screen.getAllByRole("menuitemradio");
    expect(kinds.map((m) => m.textContent)).toEqual([
      "Picture look",
      "Generic look",
      "3D model lookNot drawn by this app",
    ]);
    expect(screen.getByRole("menuitemradio", { name: "Picture look" })).toBeChecked();
    for (const kind of ["picture", "generic", "model"]) {
      expect(document.querySelector(`[role="menuitemradio"][data-kind="${kind}"] > svg`)).not.toBeNull();
    }
    await user.keyboard("{Escape}");
    // F2: the title edited in place, Escape putting it back
    act(() => {
      silver.focus();
    });
    await user.keyboard("{F2}");
    const field = screen.getByRole("textbox", { name: "The look's title" });
    expect(field).toHaveValue("Silver");
    // inset in its row: its ring clear of the next row's line
    expect(field.closest('[role="treeitem"]')?.firstElementChild?.className).toMatch(/(^| )py-0\.5( |$)/);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("textbox", { name: "The look's title" })).toBeNull();
    // Delete on a look with outlines: asked first, saying what goes
    act(() => {
      silver.focus();
    });
    await user.keyboard("{Delete}");
    const dialog = await screen.findByRole("alertdialog", { name: "Delete Silver?" });
    expect(
      within(dialog).getByText(
        /^Its 2 views, its \d+ outlines and its 2 pictures will be deleted\. Undo brings them back\.$/,
      ),
    ).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(structureOf(session).getState().ask).toBeNull();
    // Ctrl+D: duplicated (or refused, said)
    act(() => {
      silver.focus();
    });
    await user.keyboard("{Control>}d{/Control}");
    expect(said(session)).not.toBe("");
  });

  it("hides and locks a list from its row's menu, kept in the session as the View menu's layers", async () => {
    const { session, user } = shown();
    const keys = screen.getByRole("treeitem", { name: /^Keys, / });
    // the row's own line (its children's rows apart) and its count's words, as nothing set shows them
    const line = () => within(keys.firstElementChild as HTMLElement);
    const count = /^\d+( of \d+)?$/;
    expect(line().getByText(count)).toBeInTheDocument();
    const fromMenu = async (words: string) => {
      await user.click(within(keys).getByRole("button", { name: "More for Keys" }));
      await user.click(screen.getByRole("menuitem", { name: words }));
    };
    // nothing set: no glyph after its words
    expect(within(keys).queryByRole("button", { name: "Unlock Keys" })).toBeNull();
    await fromMenu("Lock Keys");
    expect(session.getState().locked.keys).toBe(true);
    // said at once, in the hint line as in the live region
    expect(voiceOf(session).getState().notice?.words).toBe("Keys locked");
    expect(screen.getByRole("treeitem", { name: /^Keys, .*, locked$/ })).toBeInTheDocument();
    await fromMenu("Hide Keys");
    expect(session.getState().layers.keys).toBe(false);
    expect(screen.getByRole("treeitem", { name: /^Keys, .*, hidden, locked$/ })).toBeInTheDocument();
    // under a mouse, each state set a glyph after the list's words, which undoes it; the glyphs take the count's place
    expect(line().queryByText(count)).toBeNull();
    await user.click(within(keys).getByRole("button", { name: "Unlock Keys" }));
    expect(session.getState().locked.keys).toBe(false);
    expect(voiceOf(session).getState().notice?.words).toBe("Keys unlocked");
    await user.click(within(keys).getByRole("button", { name: "Show Keys" }));
    expect(session.getState().layers.keys).toBe(true);
    // nothing set again: its count back
    expect(line().getByText(count)).toBeInTheDocument();
  });

  it("asks a new look's picture and rights, and a new view's side, in their dialogs", async () => {
    const { session, user } = shown();
    await user.click(screen.getByRole("button", { name: "More for A test fold" }));
    expect(screen.getByRole("menuitem", { name: /^Like Silver/ })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: /^3D model look/ })).toHaveAttribute("aria-disabled", "true");
    await user.click(screen.getByRole("menuitem", { name: /^Picture look from a file/ }));
    const dialog = await screen.findByRole("dialog", { name: "Add a picture look" });
    // no picture and no credit yet: not taken
    expect(within(dialog).getByRole("button", { name: "Add look" })).toBeDisabled();
    await user.type(within(dialog).getByLabelText("Title"), "Dark grey");
    expect(within(dialog).getByLabelText("Id")).toHaveValue("dark-grey");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    // a view: from the look's ⋯
    await user.click(screen.getByRole("button", { name: "More for Silver" }));
    await user.click(screen.getByRole("menuitem", { name: "Add view…" }));
    expect(await screen.findByRole("dialog", { name: "Add a view to Silver" })).toBeInTheDocument();
    expect(structureOf(session).getState().ask).toEqual({ kind: "view", look: 0 });
  });
  it("adds a generic look, renames it in place, moves it up, makes Silver generic asked first, and takes a look out", async () => {
    const { session, user } = shown();
    const doc = () => docNow(session.getState());
    // a generic look from the package's ⋯: after the others, selected, said
    await user.click(screen.getByRole("button", { name: "More for A test fold" }));
    await user.click(screen.getByRole("menuitem", { name: /^Generic look/ }));
    expect(doc().manifest.looks.map((l) => l.kind)).toEqual(["picture", "generic", "generic"]);
    expect(said(session)).toMatch(/added/);
    // renamed in place: F2, its title typed, Enter
    const added = screen.getAllByRole("treeitem").find((r) => r.getAttribute("data-node") === "look:2");
    if (added === undefined) throw new Error("no row of the look added");
    act(() => {
      added.focus();
    });
    await user.keyboard("{F2}");
    const field = screen.getByRole("textbox", { name: "The look's title" });
    await user.clear(field);
    await user.type(field, "Stone{Enter}");
    expect(doc().manifest.looks[2]?.title).toBe("Stone");
    // moved up by Alt+Up: second of three
    const stone = screen.getByRole("treeitem", { name: /^Stone, / });
    act(() => {
      stone.focus();
    });
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect(doc().manifest.looks.map((l) => l.title)).toEqual(["Silver", "Stone", "Plain"]);
    // Silver made generic: asked first, its views and outlines said to go
    const silver = screen.getByRole("treeitem", { name: /^Silver, / });
    await user.click(within(silver).getByRole("button", { name: "More for Silver" }));
    await user.click(screen.getByRole("menuitemradio", { name: "Generic look" }));
    const ask = await screen.findByRole("alertdialog", { name: "Make Silver a generic look?" });
    await user.click(within(ask).getByRole("button", { name: "Make it generic" }));
    expect(doc().manifest.looks[0]?.kind).toBe("generic");
    // one step back: a picture look again, its views with it
    act(() => {
      session.getState().undo();
    });
    expect(doc().manifest.looks[0]?.kind).toBe("picture");
    // Plain taken out at once: nothing placed goes
    const plain = screen.getByRole("treeitem", { name: /^Plain, / });
    act(() => {
      plain.focus();
    });
    await user.keyboard("{Delete}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(doc().manifest.looks.map((l) => l.title)).toEqual(["Silver", "Stone"]);
  });

  it("keeps the focus on the row acted on: a look duplicated, moved, renamed from its menu, and after an ask", async () => {
    const { user } = shown();
    const row = (name: RegExp) => screen.getByRole("treeitem", { name });
    // duplicated from its ⋯: the copy's row takes the focus, not the ⋯ it was asked from
    await user.click(within(row(/^Silver, /)).getByRole("button", { name: "More for Silver" }));
    await user.click(screen.getByRole("menuitem", { name: /^Duplicate/ }));
    await waitFor(() => {
      expect(row(/^Silver copy, /)).toHaveFocus();
    });
    // moved down by Alt+Down: the focus goes with it, so a second Alt+Down moves the same look
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(() => {
      expect(row(/^Silver copy, /)).toHaveFocus();
    });
    expect(row(/^Silver copy, /)).toHaveAttribute("data-node", "look:2");
    // Rename from its ⋯: the field takes the focus, and what is typed goes into it
    await user.click(within(row(/^Silver copy, /)).getByRole("button", { name: "More for Silver copy" }));
    await user.click(screen.getByRole("menuitem", { name: /^Rename/ }));
    await waitFor(() => {
      expect(screen.getByRole("textbox", { name: "The look's title" })).toHaveFocus();
    });
    await user.keyboard("{Escape}");
    // after an ask answered: back on the look's row, not on the page
    await user.click(within(row(/^Silver, /)).getByRole("button", { name: "More for Silver" }));
    await user.click(screen.getByRole("menuitemradio", { name: "Generic look" }));
    const ask = await screen.findByRole("alertdialog", { name: "Make Silver a generic look?" });
    await user.click(within(ask).getByRole("button", { name: "Make it generic" }));
    await waitFor(() => {
      expect(row(/^Silver, /)).toHaveFocus();
    });
  });

  it("shows a generic look added from the package's ⋯, and says its view part places nothing", async () => {
    const { session, user } = shown();
    await user.click(screen.getByRole("button", { name: "More for A test fold" }));
    await user.click(screen.getByRole("menuitem", { name: /^Generic look/ }));
    // shown: the canvas's look and the breadcrumb's, as a look added any other way is
    expect(session.getState().view.look).toBe(2);
    expect(screen.getByRole("button", { name: "Look: Generic" })).toBeInTheDocument();
    // its view part: nothing to place, so no filter and no lists
    const part = document.querySelector("[data-skin-checklist]");
    expect(part).toHaveAttribute("data-nothing-placed", "generic");
    // said once: the canvas says why, the view part only that it places nothing
    expect(part).toHaveTextContent("Nothing to place on this look.");
    expect(part).not.toHaveTextContent("drawn from");
    expect(screen.queryByRole("searchbox", { name: "Filter the rows" })).toBeNull();
  });

  it("says a colour it does not take, and shows each colour's swatch, the app's own where none is set", async () => {
    const { session, user } = shown();
    await user.click(screen.getByRole("button", { name: "Look: Silver" }));
    await user.click(screen.getByRole("menuitemradio", { name: "Plain" }));
    act(() => {
      selectNode(session, { kind: "look", look: 1 });
    });
    const body = screen.getByLabelText("Body");
    expect(body).toHaveAttribute("placeholder", "auto");
    const swatch = () => body.parentElement?.querySelector("[data-swatch]");
    expect(swatch()).not.toBeNull();
    // words it does not take, and the field left: put back, and said so
    await user.type(body, "red");
    await user.tab();
    expect(body).toHaveValue("");
    expect(voiceOf(session).getState().notice?.words).toBe("Body not changed: A colour as #rrggbb.");
    // a colour taken: its swatch drawn in it
    await user.type(body, "#112233");
    await user.tab();
    expect(body).toHaveValue("#112233");
    expect(swatch()?.getAttribute("style")).toContain("#112233");
  });

  it("marks a new picture's credit as needed, and says what a dialog's button still waits for", async () => {
    const { user } = shown();
    await user.click(screen.getByRole("button", { name: "More for A test fold" }));
    await user.click(screen.getByRole("menuitem", { name: /^Picture look from a file/ }));
    const dialog = await screen.findByRole("dialog", { name: "Add a picture look" });
    expect(within(dialog).getByLabelText("Credit")).toHaveAttribute("aria-required", "true");
    expect(within(dialog).getByText("(needed)")).toBeInTheDocument();
    const add = within(dialog).getByRole("button", { name: "Add look" });
    expect(add).toBeDisabled();
    expect(add).toHaveAccessibleDescription("Still needed: the front's picture, its credit, a title.");
    await user.type(within(dialog).getByLabelText("Credit"), "Me, 2026");
    await user.type(within(dialog).getByLabelText("Title"), "Dark grey");
    expect(add).toHaveAccessibleDescription("Still needed: the front's picture.");
  });

  it("asks which lists to copy and what of this view's outlines with the kit's own boxes", async () => {
    const { user } = shown();
    const back = screen.getByRole("treeitem", { name: /^Open · Back, / });
    await user.click(within(back).getByRole("button", { name: /^More for Silver, / }));
    await user.click(screen.getByRole("menuitem", { name: "Copy outlines from…" }));
    const dialog = await screen.findByRole("dialog", { name: "Copy outlines" });
    const boxes = within(dialog).getAllByRole("checkbox");
    expect(boxes.length).toBeGreaterThan(0);
    for (const b of boxes) expect(b).toHaveAttribute("data-slot", "checkbox");
    const replace = within(dialog).getByRole("radio", { name: "Replaced by the copies" });
    expect(replace).toHaveAttribute("data-slot", "radio-group-item");
    await user.click(replace);
    expect(replace).toBeChecked();
    expect(within(dialog).getByRole("radio", { name: "Kept: copy only what it lacks" })).not.toBeChecked();
  });

  it("closes a menu of the view part onto its row", async () => {
    const { user } = shown();
    const key = document.querySelector<HTMLElement>('[data-skin-checklist] [role="treeitem"][data-node^="shape:key:"]');
    if (key === null) throw new Error("no placed key's row");
    act(() => {
      key.focus();
    });
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(await screen.findByRole("menuitem", { name: /^Zoom to/ })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(key).toHaveFocus();
    });
  });

  it("shows the view's fields once an Undo takes the look selected out", async () => {
    const { session, user } = shown();
    await user.click(screen.getByRole("button", { name: "More for A test fold" }));
    await user.click(screen.getByRole("menuitem", { name: /^Generic look/ }));
    expect(structureOf(session).getState().node).toEqual({ kind: "look", look: 2 });
    act(() => {
      session.getState().undo();
    });
    // the look selected gone: the properties of the view shown, not nothing under their heading
    expect(docNow(session.getState()).manifest.looks).toHaveLength(2);
    const props = document.querySelector("[data-properties]");
    expect(props?.children.length).toBeGreaterThan(1);
  });

  it("keeps its rows' words from a drag's selection, and a focused control's ring in view in each part", () => {
    shown();
    const silver = screen.getByRole("treeitem", { name: /^Silver, / });
    expect(silver.className).toMatch(/(^| )select-none( |$)/);
    // the kit's focus room on each scrolling part: the package's, the view's, the properties'
    expect(document.querySelector("[data-skin-package-tree]")?.parentElement).toHaveAttribute("data-focus-room");
    expect(document.querySelector('[data-skin-checklist] [role="tree"]')).toHaveAttribute("data-focus-room");
    expect(document.querySelector("[data-properties]")).toHaveAttribute("data-focus-room");
  });

  it("says what it refuses on a look with no picture, in the editor's live region", async () => {
    const session = createSession(PKG, testPackage(), {});
    act(() => {
      session.getState().showLook(1);
    });
    render(
      <TooltipProvider>
        <SessionContext value={session}>
          <Canvas />
          <Properties />
        </SessionContext>
      </TooltipProvider>,
    );
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Body"), "red");
    await user.tab();
    expect(document.querySelector("[data-skin-canvas] [aria-live]")).toHaveTextContent(
      "Body not changed: A colour as #rrggbb",
    );
  });

  it("duplicates a view onto a side its look has not got, from the view's menu", async () => {
    const { session, user } = shown();
    const front = screen.getByRole("treeitem", { name: /^Open · Front, / });
    await user.click(within(front).getByRole("button", { name: /^More for Silver, / }));
    await user.click(screen.getByRole("menuitem", { name: "Duplicate as another side…" }));
    const dialog = await screen.findByRole("dialog", { name: /^Duplicate Silver's / });
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    const look = docNow(session.getState()).manifest.looks[0];
    expect(look?.kind === "picture" ? look.views.length : 0).toBe(3);
  });
});

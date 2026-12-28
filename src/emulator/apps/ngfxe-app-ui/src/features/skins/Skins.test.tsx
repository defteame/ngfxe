// SPDX-License-Identifier: MPL-2.0
// The Skins page over the demo core: its door in Home's bar; the built-in package read-only with the editor's flag off
// (its kill switch; the editor's doors, on by default: `../skin-editor/SkinEditor.test.tsx`) and exported; a duplicate
// saved as one of mine, exported, renamed and deleted after asking; long titles; drafts listed, discarded and resumed;
// and the library as a person's may be (`skins=library`): its sections, the cards in Home's order of phones, looks
// switched on a card and in its Preview, a package this version cannot use, and the ways to import in My skins' head;
// and the skins of a phone still being brought up, where Home offers it and where it does not.

import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { FAMILIES, withFamilies, type SkinPackage } from "@ngfxe/core";

import { App } from "../../app/App";
import { offeredFamilies } from "../../core/family";
import { resolveFlags, setPage } from "../../core/flags";
import { createMockCore } from "../../core/mock";
import type { Core, CoreEventName, CoreEvents } from "../../core/types";
import { loadSkinEditor } from "../skin-editor";
import { freeze, onTestsClock, person } from "../../test/clock";
import { renderIn, started } from "../../test/harness";

// the page's timers and clock on the tests' clock (`../../test/clock.ts`) from its first render, never the host's speed
onTestsClock();

/** The editor's flag off for a test (its kill switch): no door to the editor; the flags as the page's own after it. */
function editorOff() {
  setPage(null, resolveFlags("?flag.skins.editor=off", null, null));
}
afterEach(() => {
  setPage(null, resolveFlags("", null, null));
});

/** The app at Home, then its Skins page from Home's bar. */
async function library() {
  const h = await started();
  renderIn(h, <App />);
  freeze();
  await screen.findByRole("list", { name: "Phone instances" });
  const user = person();
  await user.click(screen.getByRole("button", { name: "Skin editor" }));
  await screen.findByRole("heading", { level: 2, name: "Skin editor" });
  await screen.findByRole("article", { name: "Demo Phone" });
  return { h, user };
}

/** A package's card by its title. */
const card = (name: string | RegExp) => screen.getByRole("article", { name });

/** My skins' head. */
function mineHead(): HTMLElement {
  const head = document.getElementById("ngfxe-skins-mine")?.closest('[data-slot="section-head"]');
  if (!(head instanceof HTMLElement)) throw new Error("no My skins head");
  return head;
}

describe("Home › Skins", () => {
  it("lists the built-in package read-only, with no editor's door with its flag off", async () => {
    editorOff();
    const { h } = await library();
    expect(h.store.getState().route).toBe("skins");
    const demo = card("Demo Phone");
    // its top opens its Preview; its actions Duplicate…, nothing else
    expect(within(demo).getByRole("button", { name: "Demo Phone" })).toHaveAttribute("aria-haspopup", "dialog");
    expect(within(demo).getByRole("button", { name: "Duplicate…" })).toBeInTheDocument();
    expect(demo.querySelector("[data-skin-fits]")?.textContent).toBe("Fits the Demo Phone (AB-12)");
    // no badge saying what its section says
    expect(within(demo).queryByText("Built in")).toBeNull();
    expect(demo.querySelector("[data-skin-state]")).toBeNull();
    // its one look in the chip a card of many shows its looks in, chosen, its dot in its swatch's colour
    const looks = within(demo).getByRole("radiogroup", { name: "Looks of Demo Phone" });
    expect(within(looks).getAllByRole("radio")).toHaveLength(1);
    expect(within(looks).getByRole("radio", { name: "Grey" })).toBeChecked();
    expect(looks.querySelector("[data-look-swatch]")?.getAttribute("data-look-swatch")).toMatch(/^#[0-9a-f]{6}$/);
    expect(within(demo).queryByRole("button", { name: /^More for/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Edit(?! keyboard)/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /New skin/ })).toBeNull();
    // no door to this page in its own bar
    expect(screen.queryByRole("button", { name: "Skin editor" })).toBeNull();
    // none of mine yet: the dashed row says how to start, the ways in in My skins' head
    const empty = document.querySelector('[data-empty="skins"]');
    if (!(empty instanceof HTMLElement)) throw new Error("no empty row");
    expect(empty.textContent).toBe(
      "No skins of your own yet. Duplicate a built-in skin below, or import a .ngfxe-skin file or its folder.",
    );
    expect(within(empty).queryByRole("button")).toBeNull();
    const head = mineHead();
    expect(within(head).getByRole("button", { name: "Import…" })).toBeInTheDocument();
    expect(within(head).getByRole("button", { name: "Import folder…" })).toBeInTheDocument();
    expect(document.querySelector("main header [data-import]")).toBeNull();
  });

  it("offers the editor's door by default: Edit on a card", async () => {
    await library();
    expect(within(card("Demo Phone")).getByRole("button", { name: "Edit" })).toBeInTheDocument();
  });

  it("duplicates the built-in package as one of mine, its id offered, and exports, renames and deletes it", async () => {
    const { h, user } = await library();
    await user.click(within(card("Demo Phone")).getByRole("button", { name: "Duplicate…" }));
    const dialog = await screen.findByRole("dialog", { name: "Duplicate skin" });
    expect(within(dialog).getByLabelText("Id")).toHaveValue("demo-phone-copy");
    expect(within(dialog).getByLabelText("Name")).toHaveValue("Demo Phone copy");
    expect(within(dialog).getByLabelText("Id")).toHaveAccessibleDescription(
      "A folder name: lower-case letters, digits and hyphens.",
    );
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    const mine = await screen.findByRole("article", { name: "Demo Phone copy" });
    expect(within(mine).getByText("Checks pass")).toBeInTheDocument();
    // mine listed: the empty row gone, the ways in still in My skins' head
    expect(document.querySelector('[data-empty="skins"]')).toBeNull();
    expect(within(mineHead()).getByRole("button", { name: "Import…" })).toBeInTheDocument();
    expect(within(mineHead()).getByRole("button", { name: "Import folder…" })).toBeInTheDocument();
    // exported: the core's download
    await user.click(within(mine).getByRole("button", { name: "Export" }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toContain("demo-phone-copy.ngfxe-skin");
    });
    // renamed
    await user.click(within(mine).getByRole("button", { name: "More for Demo Phone copy" }));
    expect(screen.getAllByRole("menuitem").map((m) => m.textContent.trim())).toEqual([
      "Duplicate…",
      "Rename…",
      "Delete…",
    ]);
    await user.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const rename = await screen.findByRole("dialog", { name: "Rename skin" });
    await user.clear(within(rename).getByLabelText("Name"));
    await user.type(within(rename).getByLabelText("Name"), "Silver");
    await user.click(within(rename).getByRole("button", { name: "Rename" }));
    const silver = await screen.findByRole("article", { name: "Silver" });
    // deleted after asking: a confirmation, its name in its description, an export offered
    await user.click(within(silver).getByRole("button", { name: "More for Silver" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Delete this skin?" });
    expect(ask.querySelector("[data-skin-asked]")?.textContent).toBe("Silver");
    expect(within(ask).getByRole("button", { name: "Export a copy first" })).toBeInTheDocument();
    expect(within(ask).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.click(within(ask).getByRole("button", { name: "Delete it" }));
    await waitFor(() => {
      expect(screen.queryByRole("article", { name: "Silver" })).toBeNull();
    });
  });

  it("exports a built-in package from its card as it ships", async () => {
    const { h, user } = await library();
    await user.click(within(card("Demo Phone")).getByRole("button", { name: "Export" }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toContain("demo-phone.ngfxe-skin");
    });
  });

  it("refuses a built-in package's id under its field, and offers Replace for an id of mine, saying beside it what it overwrites", async () => {
    const { user } = await library();
    const duplicate = async () => {
      await user.click(within(card("Demo Phone")).getByRole("button", { name: "Duplicate…" }));
      return screen.findByRole("dialog", { name: "Duplicate skin" });
    };
    // the built-in package's own id: refused, the dialog kept with the core's words as the field's error
    let dialog = await duplicate();
    await user.clear(within(dialog).getByLabelText("Id"));
    await user.type(within(dialog).getByLabelText("Id"), "demo-phone");
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    expect(await within(dialog).findByText(/is a built-in skin's id/)).toBeInTheDocument();
    const field = within(dialog).getByLabelText("Id");
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription(/demo-phone is a built-in skin's id/);
    // a sentence as the field's help is, its full stop added to the core's words
    expect(
      within(dialog)
        .getByText(/is a built-in skin's id/)
        .closest("[data-skin-refusal]"),
    ).toHaveTextContent(/give yours another\.$/);
    // no name: Duplicate waits, and says why beside it at the foot
    const name = within(dialog).getByLabelText("Name");
    await user.clear(name);
    expect(within(dialog).getByRole("button", { name: "Duplicate" })).toBeDisabled();
    expect(dialog.querySelector("[data-skin-waits]")).toHaveTextContent("Duplicate needs a name.");
    await user.type(name, "Mine");
    expect(dialog.querySelector("[data-skin-waits]")).toBeNull();
    // typed again: the refusal gone
    await user.type(field, "-2");
    expect(field).not.toHaveAttribute("aria-invalid");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    // saved as offered, then the same id again: Replace offered in its place
    dialog = await duplicate();
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    await screen.findByRole("article", { name: "Demo Phone copy" });
    dialog = await duplicate();
    expect(within(dialog).getByLabelText("Id")).toHaveValue("demo-phone-copy-2");
    await user.clear(within(dialog).getByLabelText("Id"));
    await user.type(within(dialog).getByLabelText("Id"), "demo-phone-copy");
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    expect(await within(dialog).findByRole("button", { name: "Replace" })).toBeInTheDocument();
    // a question, not an error: said under the field, which is not marked wrong
    expect(within(dialog).getByLabelText("Id")).not.toHaveAttribute("aria-invalid");
    expect(dialog.querySelector('[data-skin-refusal="mine"]')).not.toBeNull();
    // and beside Replace, what it overwrites (the id in the code face)
    const note = dialog.querySelector("[data-skin-waits]");
    expect(note).toHaveTextContent("Replace overwrites your skin demo-phone-copy.");
    expect(note?.querySelector("code")).toHaveTextContent("demo-phone-copy");
  });

  it("asks the host's picker for a package's file or its folder", async () => {
    const { h, user } = await library();
    await user.click(within(mineHead()).getByRole("button", { name: "Import…" }));
    await user.click(within(mineHead()).getByRole("button", { name: "Import folder…" }));
    expect(h.deps.picked).toEqual(["skin", "skin-folder"]);
  });

  it("goes back Home from its way back", async () => {
    const { h, user } = await library();
    await user.click(screen.getByRole("button", { name: "All phones" }));
    expect(h.store.getState().route).toBe("home");
  });
});

describe("Home › Skins of a phone still being brought up", () => {
  /** The page where the Release flag `models.early` is `flag`, over a library that holds a built-in skin of such a
   *  phone and a person's own for it: the skins listed under My skins and under Built in. */
  async function listed(flag: "off" | "on") {
    const product = FAMILIES[0]?.table.models[0]?.product ?? "";
    const skin = (id: string, built_in: boolean): SkinPackage => ({
      id,
      title: id,
      built_in,
      skins: [],
      fits: [product],
      findings: [],
      files: [],
      front: null,
    });
    const core = createMockCore({ tickMs: 20 });
    // the models the core lists: today's, and those of the families the flag offers
    const families = offeredFamilies(resolveFlags(`?flag.models.early=${flag}`, null, null), false);
    const firmware = core.firmware.bind(core);
    core.firmware = async () => withFamilies(await firmware(), families);
    const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
    core.on = ((event: CoreEventName, cb: (payload: unknown) => void) =>
      on(event, (payload) => {
        if (event !== "skins") {
          cb(payload);
          return;
        }
        const lib = payload as CoreEvents["skins"];
        cb({ ...lib, packages: [...lib.packages, skin("early-phone", true), skin("early-phone-mine", false)] });
      })) as Core["on"];
    const h = await started({ tickMs: 20 }, core);
    renderIn(h, <App />);
    freeze();
    await screen.findByRole("list", { name: "Phone instances" });
    await person().click(screen.getByRole("button", { name: "Skin editor" }));
    await screen.findByRole("article", { name: "Demo Phone" });
    await waitFor(() => {
      expect(h.store.getState().support).not.toBeNull();
    });
    const ids = (section: string) =>
      [...document.querySelectorAll<HTMLElement>(`[aria-labelledby="${section}"] [data-skin-package]`)].map(
        (e) => e.dataset.skinPackage,
      );
    return { mine: ids("ngfxe-skins-mine"), builtIn: ids("ngfxe-skins-built-in") };
  }

  it("lists no built-in skin of it where Home does not offer it; a person's own stays", async () => {
    expect(await listed("off")).toEqual({ mine: ["early-phone-mine"], builtIn: ["demo-phone"] });
  });

  it("lists its built-in skin where Home offers it", async () => {
    expect(await listed("on")).toEqual({ mine: ["early-phone-mine"], builtIn: ["demo-phone", "early-phone"] });
  });
});

/** A draft's row's line of facts, its dots as words show them. */
function draftWords(id: string): string | undefined {
  return document
    .querySelector(`[data-skin-draft="${id}"] [data-slot="row-meta"]`)
    ?.textContent.replaceAll("\u00a0", " ");
}

/** The app at Home over the demo core in a skins state of its own (`skins`), then its Skins page. */
async function libraryIn(skins: "none" | "draft" | "long" | "svg" | "poses" | "library") {
  const h = await started({ tickMs: 20, skins });
  renderIn(h, <App />);
  freeze();
  await screen.findByRole("list", { name: "Phone instances" });
  const user = person();
  await user.click(screen.getByRole("button", { name: "Skin editor" }));
  await screen.findByRole("heading", { level: 2, name: "Skin editor" });
  return { h, user };
}

describe("Home › Skins in the demo's states of its own", () => {
  it("is empty: no package at all, not even the built-in one", async () => {
    // with the editor's flag off: New skin… (the editor's) is no way in
    editorOff();
    await libraryIn("none");
    expect(await screen.findByText(/No skins of your own yet/)).toBeInTheDocument();
    // no built-in skin to duplicate: the way in by import alone
    expect(document.querySelector('[data-empty="skins"]')?.textContent).toBe(
      "No skins of your own yet. Import a .ngfxe-skin file or its folder.",
    );
    expect(screen.queryByRole("article")).toBeNull();
    expect(screen.queryByText("Drafts")).toBeNull();
    // a section with nothing in it is not shown; My skins keeps its empty card
    expect(screen.queryByText("Built in")).toBeNull();
    expect(screen.getByText("My skins")).toBeInTheDocument();
  });

  it("lists a draft: its title, its phone, when it was changed, and Discard…", async () => {
    editorOff();
    const { user } = await libraryIn("draft");
    expect(await screen.findByText("Drafts")).toBeInTheDocument();
    expect(draftWords("demo-phone-copy")).toBe("Demo Phone (AB-12) · changed 2 hours ago · not saved");
    expect(screen.getByRole("article", { name: "Demo Phone copy" })).toBeInTheDocument();
    // its Resume is the editor's: none with its flag off
    expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
    // discarded after asking: a confirmation, the draft's name in its description; gone from the list
    await user.click(screen.getByRole("button", { name: "Discard…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Discard this draft?" });
    expect(ask.querySelector("[data-skin-asked]")?.textContent).toBe("Demo Phone copy");
    await user.click(within(ask).getByRole("button", { name: "Discard it" }));
    await waitFor(() => {
      expect(screen.queryByText("Drafts")).toBeNull();
    });
  });

  it("lists packages titled a sentence long in full, a title's ' -- ' the page's own dash, over Home's status bar", async () => {
    await libraryIn("long");
    const long = await screen.findByRole("article", { name: /^the Demo Phone: dark grey/ });
    const words =
      "the Demo Phone: dark grey from the front, pink from the front and the back — the demo's own drawings, 2003";
    expect(long.querySelector("[data-skin-title]")?.textContent).toBe(words);
    // its name the words shown, the page's own dash too
    expect(long).toHaveAttribute("aria-label", words);
    // two lines at most on the card, whole in its tooltip and its open button's name
    expect(long.querySelector("[data-skin-title]")).toHaveClass("line-clamp-2");
    expect(long.querySelector("[data-skin-title]")).toHaveAttribute("title", words);
    expect(within(long).getByRole("button", { name: words })).toBeInTheDocument();
    expect(within(long).getByRole("radiogroup", { name: `Looks of ${words}` }).textContent).toBe("Dark greyPink");
    // the page's foot: Home's status bar, the place a development build's mark stands in rather than over a card
    expect(document.querySelector("footer[data-status-bar] [data-diag-slot]")).not.toBeNull();
  });

  it("shows a package's description on its card in two lines, and in full in its Preview, with its picture", async () => {
    editorOff();
    const { user } = await libraryIn("svg");
    const drawn = await screen.findByRole("article", { name: "Demo Phone drawn" });
    const words = "Deep blue, drawn as an SVG picture: sharp at every size, the keys' figures drawn as strokes.";
    const description = drawn.querySelector("[data-skin-description]");
    expect(description?.textContent).toBe(words);
    expect(description).toHaveClass("line-clamp-2");
    expect(description).toHaveAttribute("title", words);
    expect(drawn.querySelector("[data-skin-fits]")?.textContent).toBe("Fits the Demo Phone (AB-12)");
    // its tile its look's picture (an SVG drawing)
    await waitFor(() => {
      expect(drawn.querySelector("[data-skin-tile] img")?.getAttribute("src")).toMatch(/^data:image\/svg\+xml/);
    });
    // a package with no description says none
    expect(card("Demo Phone").querySelector("[data-skin-description]")).toBeNull();
    await user.click(within(drawn).getByRole("button", { name: "Demo Phone drawn" }));
    const preview = await screen.findByRole("dialog", { name: "Demo Phone drawn" });
    // its rows labelled: what it fits, its looks, about it
    expect([...preview.querySelectorAll("dt")].map((t) => t.textContent)).toEqual(["Fits", "Looks", "About"]);
    expect(preview.querySelector("[data-skin-description]")?.textContent).toBe(words);
    expect(preview.querySelector("[data-skin-fits]")?.textContent).toBe("Demo Phone (AB-12)");
    expect(await within(preview).findByRole("img", { name: "Demo Phone drawn, from the front" })).toBeInTheDocument();
    // a built-in package's Preview: Duplicate… its one primary (with the editor's flag off), Close beside it
    const dup = within(preview).getByRole("button", { name: "Duplicate…" });
    expect(dup).toHaveAttribute("data-variant", "default");
    const foot = preview.querySelector('[data-slot="dialog-footer"]');
    if (!(foot instanceof HTMLElement)) throw new Error("no foot");
    expect(within(foot).getByRole("button", { name: "Close" })).toHaveAttribute("data-variant", "outline");
    await user.click(dup);
    expect(await screen.findByRole("dialog", { name: "Duplicate skin" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Demo Phone drawn" })).toBeNull();
  });

  it("fits its Preview's picture to the dialog's room in a short window, read once the dialog's content is in the page", async () => {
    editorOff();
    const { user } = await libraryIn("svg");
    const drawn = await screen.findByRole("article", { name: "Demo Phone drawn" });
    // a phone turned on its side: the frame at most 382 px tall, its head and foot 138, the body padded 16 and 12
    const real = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((el: Element, pseudo?: string | null) => {
      const s = real(el, pseudo);
      const slot = el.getAttribute("data-slot");
      const own: Record<string, string> =
        slot === "dialog-content"
          ? { maxHeight: "382px" }
          : slot === "dialog-body"
            ? { paddingTop: "16px", paddingBottom: "12px" }
            : {};
      return new Proxy(s, {
        get: (style, key): unknown =>
          typeof key === "string" && key in own ? own[key] : (Reflect.get(style, key, style) as unknown),
      });
    });
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.getAttribute("data-slot") === "dialog-content" ? 382 : 0;
    });
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.getAttribute("data-slot") === "dialog-body" ? 244 : 0;
    });
    await user.click(within(drawn).getByRole("button", { name: "Demo Phone drawn" }));
    const preview = await screen.findByRole("dialog", { name: "Demo Phone drawn" });
    // 382 - (382 - 244) - 16 - 12 - 24: the picture 192 px tall, the whole phone in sight without a scroll
    await waitFor(() => {
      expect(preview.querySelector<HTMLElement>("[data-skin-preview-picture] [data-skin-tile]")?.style.height).toBe(
        "192px",
      );
    });
    vi.restoreAllMocks();
  });

  it("lists the library in its sections' order and Home's order of phones, each phone named as Home names it", async () => {
    await libraryIn("library");
    await screen.findByRole("article", { name: "Plain phone" });
    const labels = [...document.querySelectorAll('[data-slot="section-label"]')].map((e) => e.textContent);
    expect(labels).toEqual(["Drafts", "My skins", "Built in"]);
    const ids = (section: string) =>
      [...document.querySelectorAll(`[aria-labelledby="${section}"] [data-skin-package]`)].map(
        (e) => (e as HTMLElement).dataset.skinPackage,
      );
    // by the phone each fits first (the Demo Phone's, then none named: the package this version cannot use names none)
    expect(ids("ngfxe-skins-mine")).toEqual(["demo-phone-copy", "my-colours", "old-skin"]);
    // the plain phone fits every phone: after the Demo Phone's
    expect(ids("ngfxe-skins-built-in")).toEqual(["demo-phone", "demo-colours", "demo-plain"]);
    const fits = (name: string) => card(name).querySelector("[data-skin-fits]")?.textContent;
    // a badge where the state needs saying: none for a built-in package that checks
    const badge = (name: string) => card(name).querySelector("[data-skin-state]")?.textContent ?? null;
    expect(["Demo Phone copy", "My Demo Phone in colour", "old-skin"].map(badge)).toEqual([
      "Checks pass",
      "Checks pass",
      "Can't be used",
    ]);
    expect(["Demo Phone", "Demo Phone in colour", "Plain phone"].map(badge)).toEqual([null, null, null]);
    expect(fits("My Demo Phone in colour")).toBe("Fits the Demo Phone (AB-12) and the ZX-90");
    expect(fits("Plain phone")).toBe("Fits every phone");
    // a designator kept whole on its line
    expect(card("Demo Phone").querySelector("[data-skin-fits] .whitespace-nowrap")?.textContent).toBe("(AB-12)");
    // the draft's row: the phone, when it was changed
    const row = document.querySelector('[data-skin-draft="demo-phone-copy"]');
    if (!(row instanceof HTMLElement)) throw new Error("no draft's row");
    expect(draftWords("demo-phone-copy")).toMatch(/^Demo Phone \(AB-12\) · changed/);
  });

  it("switches the look a card shows by its chips, and opens its Preview on that look", async () => {
    const { user } = await libraryIn("library");
    const colours = await screen.findByRole("article", { name: "Demo Phone in colour" });
    const tile = () => colours.querySelector("[data-skin-tile]");
    const src = () => colours.querySelector("[data-skin-tile] img")?.getAttribute("src") ?? null;
    await waitFor(() => {
      expect(src()).not.toBeNull();
    });
    const graphite = src();
    const group = within(colours).getByRole("radiogroup", { name: "Looks of Demo Phone in colour" });
    expect(
      within(group)
        .getAllByRole("radio")
        .map((r) => r.textContent),
    ).toEqual(["Graphite", "Blue", "Red"]);
    expect(within(group).getByRole("radio", { name: "Graphite" })).toBeChecked();
    // a click: the chip marked, the tile its picture
    await user.click(within(group).getByRole("radio", { name: "Blue" }));
    expect(within(group).getByRole("radio", { name: "Blue" })).toBeChecked();
    expect(within(group).getByRole("radio", { name: "Graphite" })).not.toBeChecked();
    expect(tile()).toHaveAttribute("data-skin-tile", "blue");
    await waitFor(() => {
      expect(src()).not.toBe(graphite);
    });
    // the arrow keys: the next look, the focus with it (one tab stop)
    await user.keyboard("{ArrowRight}");
    expect(within(group).getByRole("radio", { name: "Red" })).toHaveFocus();
    expect(within(group).getByRole("radio", { name: "Red" })).toBeChecked();
    expect(within(group).getByRole("radio", { name: "Red" })).toHaveAttribute("tabindex", "0");
    expect(within(group).getByRole("radio", { name: "Blue" })).toHaveAttribute("tabindex", "-1");
    expect(tile()).toHaveAttribute("data-skin-tile", "red");
    await user.keyboard("{Home}");
    expect(tile()).toHaveAttribute("data-skin-tile", "graphite");
    await user.keyboard("{ArrowLeft}");
    expect(tile()).toHaveAttribute("data-skin-tile", "red");
    // the Preview opens on the look shown, and switches as the card does
    await user.click(within(colours).getByRole("button", { name: "Demo Phone in colour" }));
    const preview = await screen.findByRole("dialog", { name: "Demo Phone in colour" });
    expect(within(preview).getByRole("radio", { name: "Red" })).toBeChecked();
    await user.click(within(preview).getByRole("radio", { name: "Blue" }));
    expect(within(preview).getByRole("radio", { name: "Blue" })).toBeChecked();
    // a generic look: the phone drawn in its colour, no picture
    await user.keyboard("{Escape}");
    const plain = card("Plain phone");
    expect(plain.querySelector("[data-skin-tile] svg")).not.toBeNull();
    expect(plain.querySelector("[data-skin-tile] img")).toBeNull();
  });

  it("badges a package this version cannot use, says why in full, and offers it Export and Delete… alone", async () => {
    const { user } = await libraryIn("library");
    const old = await screen.findByRole("article", { name: "old-skin" });
    expect(old.querySelector('[data-skin-state="unusable"]')?.textContent).toBe("Can't be used");
    // why, whole (it wraps, never cut): a sentence, its code in the code's face, its backticks gone
    const why = old.querySelector("[data-skin-findings]");
    expect(why?.textContent).toBe("Made for an older ngfxe (ngfxe.skin/4). This version reads ngfxe.skin/5 only.");
    expect(why?.className).not.toMatch(/line-clamp|truncate/);
    expect([...(why?.querySelectorAll("code") ?? [])].map((c) => c.textContent)).toEqual([
      "ngfxe.skin/4",
      "ngfxe.skin/5",
    ]);
    expect(within(old).getByRole("button", { name: "old-skin" })).toHaveAccessibleDescription(
      /Can't be used Made for an older ngfxe/,
    );
    // its tile says it cannot be shown; no look to show or switch, no phone it fits said
    expect(old.querySelector("[data-skin-tile-unusable]")?.textContent).toBe("Can't be shown");
    expect(within(old).queryByRole("radiogroup")).toBeNull();
    expect(old.querySelector("[data-skin-fits]")).toBeNull();
    // its two actions as buttons: no menu for one
    expect(within(old).getByRole("button", { name: "Export" })).toBeInTheDocument();
    expect(within(old).queryByRole("button", { name: "More for old-skin" })).toBeNull();
    await user.click(within(old).getByRole("button", { name: "Delete…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Delete this skin?" });
    // a press outside the ask leaves it asking
    fireEvent.pointerDown(document.body);
    fireEvent.click(document.body);
    expect(screen.getByRole("alertdialog", { name: "Delete this skin?" })).toBe(ask);
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    // its Preview: the same words as the card's, its code in the code's face; no action, its × alone closes it
    await user.click(within(old).getByRole("button", { name: "old-skin" }));
    const preview = await screen.findByRole("dialog", { name: "old-skin" });
    expect(preview.querySelector("[data-skin-findings]")?.textContent).toBe(
      "Made for an older ngfxe (ngfxe.skin/4). This version reads ngfxe.skin/5 only.",
    );
    expect(within(preview).queryByRole("button", { name: "Duplicate…" })).toBeNull();
    expect(within(preview).queryByRole("button", { name: "Edit" })).toBeNull();
  });

  it("gives the focus back to the control that asked as a dialog closes, the page's head where its card went", async () => {
    const { user } = await libraryIn("library");
    const colours = await screen.findByRole("article", { name: "Demo Phone in colour" });
    const top = within(colours).getByRole("button", { name: "Demo Phone in colour" });
    await user.click(top);
    await screen.findByRole("dialog", { name: "Demo Phone in colour" });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(top).toHaveFocus();
    });
    // Rename… from a card's menu: the dialog keeps the focus as the menu closes (never taken back to the ⋯), and on
    // Cancel back on its ⋯
    const more = within(card("Demo Phone copy")).getByRole("button", { name: "More for Demo Phone copy" });
    await user.click(more);
    await user.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const rename = await screen.findByRole("dialog", { name: "Rename skin" });
    await waitFor(() => {
      expect(document.querySelector('[role="menu"]')).toBeNull();
    });
    expect(rename.contains(document.activeElement)).toBe(true);
    await user.click(within(rename).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(more).toHaveFocus();
    });
    // its Delete…: the card gone, the page's head
    await user.click(more);
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Delete this skin?" });
    await user.click(within(ask).getByRole("button", { name: "Delete it" }));
    await waitFor(() => {
      expect(screen.queryByRole("article", { name: "Demo Phone copy" })).toBeNull();
      expect(screen.getByRole("heading", { level: 2, name: "Skin editor" })).toHaveFocus();
    });
  });

  it("offers its ways in in My skins' head with mine listed: a package's file or its folder", async () => {
    const { h, user } = await libraryIn("library");
    await screen.findByRole("article", { name: "Demo Phone copy" });
    expect(document.querySelector('[data-empty="skins"]')).toBeNull();
    // the page's head holds its title alone
    const page = screen.getByRole("heading", { level: 2, name: "Skin editor" }).closest("header");
    expect(page?.querySelector("button")).toBeNull();
    await user.click(within(mineHead()).getByRole("button", { name: "Import…" }));
    await user.click(within(mineHead()).getByRole("button", { name: "Import folder…" }));
    expect(h.deps.picked).toEqual(["skin", "skin-folder"]);
  });

  describe("with the editor's flag", () => {
    // the editor's chunk loaded on the host's time, the page then on the tests' clock
    beforeEach(async () => {
      await loadSkinEditor();
    });
    afterEach(() => {
      setPage(null, resolveFlags("", null, null));
    });

    it("offers New skin… first in My skins' head, and says so where there are none", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      await libraryIn("none");
      await screen.findByText(/No skins of your own yet/);
      expect(
        within(mineHead())
          .getAllByRole("button")
          .map((b) => b.getAttribute("aria-label") ?? b.textContent.trim()),
      ).toEqual(["New skin…", "Import…", "Import folder…"]);
      // a ghost as the head's other actions; on a narrow page its short word, New, in sight (a finger has no
      // tooltip), at least an icon's button wide
      const make = within(mineHead()).getByRole("button", { name: "New skin…" });
      expect(make).toHaveAttribute("data-variant", "ghost");
      expect(make).toHaveClass("min-w-control-sm");
      expect([...make.querySelectorAll("span")].map((x) => [x.textContent, x.className])).toEqual([
        ["New skin…", "@max-[27rem]/page:hidden"],
        ["New", "hidden @max-[27rem]/page:inline"],
      ]);
      // on a phone's page the three keep their words without their icons, so the head's row (which never wraps) fits
      // a 360-px window: with their icons it scrolled the page sideways by 4 px
      for (const b of within(mineHead()).getAllByRole("button"))
        expect(b.querySelector("svg")).toHaveClass("@max-[27rem]/page:hidden");
      expect(document.querySelector('[data-empty="skins"]')?.textContent).toBe(
        "No skins of your own yet. Make a new one, or import a .ngfxe-skin file or its folder.",
      );
    });

    it("makes a new skin from a photo: asks its name, its phone and the photo; it is mine and opens in the editor", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { h, user } = await library();
      await user.click(within(mineHead()).getByRole("button", { name: "New skin…" }));
      const dialog = await screen.findByRole("dialog", { name: "New skin" });
      // the phones the core runs, as Home names them; a photo the first way to start
      const phone = within(dialog).getByRole("combobox", { name: "Phone" });
      const names = [...(phone as HTMLSelectElement).options].map((o) => o.textContent);
      expect(names).toContain("Demo Phone (AB-12)");
      expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
      expect(within(dialog).getByRole("radio", { name: /A photo/ })).toBeChecked();
      const create = within(dialog).getByRole("button", { name: "Create" });
      // a name offered from the phone it fits, as Duplicate… offers one: a value, not a placeholder
      const name = within(dialog).getByRole("textbox", { name: "Name" });
      expect(name).toHaveValue(
        `My ${(phone as HTMLSelectElement).selectedOptions[0]?.textContent.replace(/ \([^)]*\)$/, "")}`,
      );
      expect(name).not.toHaveAttribute("placeholder");
      // nothing to make before a photo, and the reason in sight where it is missing and beside Create
      expect(create).toBeDisabled();
      expect(
        within(dialog).getByText("Needed to create it: WebP, PNG or JPEG, or an SVG drawing."),
      ).toBeInTheDocument();
      const waits = () => dialog.querySelector("[data-skin-waits]")?.textContent;
      expect(waits()).toBe("Create needs a photo.");
      // no name: Create waits, and says why under the field and beside it
      await user.clear(name);
      expect(within(dialog).getByText("A skin needs a name.")).toBeInTheDocument();
      expect(name).toHaveAttribute("aria-invalid", "true");
      expect(waits()).toBe("Create needs a name.");
      await user.type(name, "My demo");
      expect(create).toBeDisabled();
      expect(waits()).toBe("Create needs a photo.");
      await user.selectOptions(phone, "AB-12");
      const svg = new File(
        ['<svg xmlns="http://www.w3.org/2000/svg" width="300" height="600" viewBox="0 0 300 600"></svg>'],
        "mine.svg",
        {
          type: "image/svg+xml",
        },
      );
      await user.upload(within(dialog).getByLabelText("Photo", { selector: "input" }), svg);
      expect(await within(dialog).findByText("mine.svg: a drawing, 300 × 600")).toBeInTheDocument();
      expect(create).toBeEnabled();
      expect(waits()).toBeUndefined();
      await user.click(create);
      // the core made it, one of mine, and the editor opens it
      await waitFor(() => {
        expect(h.store.getState().editing).toEqual({ package: "my-demo", door: "library" });
      });
      expect(h.store.getState().route).toBe("skin-editor");
      // the library the core sends after it made it: it may come after the editor's door opened
      const made = await waitFor(() => {
        const listed = h.store.getState().skins?.packages.find((p) => p.id === "my-demo");
        expect(listed).toBeDefined();
        return listed;
      });
      expect(made).toMatchObject({ title: "My demo", built_in: false, fits: ["AB-12"] });
      expect(made?.skins.map((l) => [l.id, l.kind])).toEqual([["photo", "picture"]]);
      await screen.findByRole("application", { name: "Front of My demo" });
    });

    it("makes a new skin in colours alone: no photo asked, and the editor opens on its generic look", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { h, user } = await library();
      await user.click(within(mineHead()).getByRole("button", { name: "New skin…" }));
      const dialog = await screen.findByRole("dialog", { name: "New skin" });
      await user.clear(within(dialog).getByRole("textbox", { name: "Name" }));
      await user.type(within(dialog).getByRole("textbox", { name: "Name" }), "Plain demo");
      await user.click(within(dialog).getByRole("radio", { name: /Colours only/ }));
      expect(within(dialog).queryByLabelText("Photo", { selector: "input" })).toBeNull();
      await user.click(within(dialog).getByRole("button", { name: "Create" }));
      await waitFor(() => {
        expect(h.store.getState().editing?.package).toBe("plain-demo");
      });
      const made = await waitFor(() => {
        const listed = h.store.getState().skins?.packages.find((p) => p.id === "plain-demo");
        expect(listed).toBeDefined();
        return listed;
      });
      expect(made?.skins.map((l) => [l.id, l.kind])).toEqual([["colours", "generic"]]);
      expect(
        await screen.findByText("A generic look is drawn from colours; set them in Properties."),
      ).toBeInTheDocument();
    });

    it("takes an id the library and its drafts have not taken", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { h, user } = await libraryIn("library");
      await screen.findByRole("article", { name: "Demo Phone copy" });
      await user.click(within(mineHead()).getByRole("button", { name: "New skin…" }));
      const dialog = await screen.findByRole("dialog", { name: "New skin" });
      await user.clear(within(dialog).getByRole("textbox", { name: "Name" }));
      await user.type(within(dialog).getByRole("textbox", { name: "Name" }), "Demo Phone copy");
      await user.click(within(dialog).getByRole("radio", { name: /Colours only/ }));
      await user.click(within(dialog).getByRole("button", { name: "Create" }));
      // `demo-phone-copy` is a skin's and a draft's already: the next free id
      await waitFor(() => {
        expect(h.store.getState().editing).toEqual({ package: "demo-phone-copy-2", door: "library" });
      });
      await waitFor(() => {
        expect(h.store.getState().skins?.packages.find((p) => p.id === "demo-phone-copy-2")).toMatchObject({
          title: "Demo Phone copy",
          built_in: false,
        });
      });
    });

    it("says the core's refusal in the dialog and makes nothing", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { h, user } = await libraryIn("none");
      h.core.skinNew = () => Promise.reject(new Error("`x` is not saved while it has errors: the look `colours`"));
      await user.click(within(mineHead()).getByRole("button", { name: "New skin…" }));
      const dialog = await screen.findByRole("dialog", { name: "New skin" });
      await user.clear(within(dialog).getByRole("textbox", { name: "Name" }));
      await user.type(within(dialog).getByRole("textbox", { name: "Name" }), "x");
      await user.click(within(dialog).getByRole("radio", { name: /Colours only/ }));
      await user.click(within(dialog).getByRole("button", { name: "Create" }));
      expect((await within(dialog).findByRole("alert")).textContent).toBe(
        "x is not saved while it has errors: the look colours",
      );
      expect(h.store.getState().route).toBe("skins");
      expect(h.store.getState().editing).toBeNull();
    });

    it("a draft's Resume opens the editor on it", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { h, user } = await libraryIn("draft");
      await screen.findByText("Drafts");
      const row = document.querySelector('[data-skin-draft="demo-phone-copy"]');
      if (!(row instanceof HTMLElement)) throw new Error("no draft's row");
      // the editor's door in the sign Edit has
      expect(within(row).getByRole("button", { name: "Resume" }).querySelector("svg")).toHaveClass("lucide-square-pen");
      await user.click(within(row).getByRole("button", { name: "Resume" }));
      // the draft itself, not asked again
      await screen.findByRole("application", { name: "Front of Demo Phone copy" });
      expect(screen.queryByRole("button", { name: "Open the saved skin" })).toBeNull();
      expect(h.store.getState().editing).toEqual({
        package: "demo-phone-copy",
        door: "library",
        draft: "demo-phone-copy",
      });
      // its changes unsaved, and kept as the draft it is
      expect(screen.getByText("Draft kept", { selector: "[data-skin-unsaved]" })).toBeInTheDocument();
      await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
      expect(screen.getByLabelText("x")).toHaveValue("255");
    });

    it("puts Edit on each card a person can edit, and in its Preview", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { h, user } = await libraryIn("library");
      await screen.findByRole("article", { name: "Plain phone" });
      for (const name of ["Demo Phone", "Demo Phone in colour", "Plain phone", "Demo Phone copy"])
        expect(within(card(name)).getByRole("button", { name: "Edit" })).toBeInTheDocument();
      // its sign the common edit sign, not the menu's Rename…'s pencil
      const edit = within(card("Demo Phone copy")).getByRole("button", { name: "Edit" });
      expect(edit.querySelector("svg")).toHaveClass("lucide-square-pen");
      await user.click(within(card("Demo Phone copy")).getByRole("button", { name: /^More for/ }));
      const rename = await screen.findByRole("menuitem", { name: "Rename…" });
      expect(rename.querySelector("svg")).toHaveClass("lucide-pencil");
      await user.keyboard("{Escape}");
      // none for the package this version cannot use
      expect(within(card("old-skin")).queryByRole("button", { name: "Edit" })).toBeNull();
      await user.click(within(card("Demo Phone in colour")).getByRole("button", { name: "Demo Phone in colour" }));
      const preview = await screen.findByRole("dialog", { name: "Demo Phone in colour" });
      // Edit its one primary, Duplicate… at the foot's start
      expect(within(preview).getByRole("button", { name: "Edit" })).toHaveAttribute("data-variant", "default");
      expect(within(preview).getByRole("button", { name: "Duplicate…" })).toHaveAttribute("data-variant", "outline");
      await user.click(within(preview).getByRole("button", { name: "Edit" }));
      expect(h.store.getState().editing).toEqual({ package: "demo-colours", door: "library" });
    });

    it("gives the focus back to the door the editor was opened by as its way back comes to the library", async () => {
      setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
      const { user } = await libraryIn("library");
      await screen.findByRole("article", { name: "Plain phone" });
      await user.click(within(card("Demo Phone in colour")).getByRole("button", { name: "Edit" }));
      await user.click(await screen.findByRole("button", { name: "Back to Skin editor" }));
      await screen.findByRole("heading", { level: 2, name: "Skin editor" });
      await waitFor(() => {
        expect(within(card("Demo Phone in colour")).getByRole("button", { name: "Edit" })).toHaveFocus();
      });
    });
  });
});

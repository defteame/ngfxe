// SPDX-License-Identifier: MPL-2.0
// The skin editor over the demo core, behind its flag: opening a package (built-in, a person's own, an id the core
// refuses), the canvas, its layers and the breadcrumb (look and view), the checklist, hover and selection, fields as
// one step each, the core's check (the top row's count and the findings' drawer), read-only on a phone-shaped window
// (`phoneShaped`), the way back to Skins, *Save* and *Save a copy…* with their refusals in the core's words, drafts
// (kept a second after a change and at Back, resumed, discarded as one undoable step, taken over from a second tab by a
// Web Lock), and *Export…* (the package as last saved).

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import type { Skin5Package, Skin5Point, SkinDraftKeep, SkinPackage } from "@ngfxe/core";
import { readLayout } from "@ngfxe/ui-kit/layout";

import { App } from "../../app/App";
import { resolveFlags, setPage } from "../../core/flags";
import type { MockOptions } from "../../core/mock";
import type { Core } from "../../core/types";
import { phoneShaped } from "../../shared/layout/shell";
import { advance, freeze, onTestsClock, person } from "../../test/clock";
import { renderIn, started } from "../../test/harness";
import { faceOutline, ringOf } from "../../core/mockOutlines";
import { movedShapes } from "../../model/skin-edit/document";
import { selectTool } from "../../model/skin-edit/tools/select";
import type { Tool } from "../../model/skin-edit/tools/tool";
import { loadSkinEditor } from ".";
import { MACHINES } from "./machines";
import { panelsLaidOut } from "./Panels";
import { editorText } from "./textHook";
import { SAVE_NOTHING } from "./save";
import { shortcutsOn } from "./Shortcuts";
import { EXPORT_SAVED } from "./TopRow";
import { KEEP_AFTER_MS } from "./drafts";
import { fitView, toScreen, type Pair } from "./viewport";

/** The size the canvas is drawn at in a document that lays nothing out (`Canvas.tsx`'s). */
const NOMINAL: Pair = [960, 640];

// the editor's code loaded before the first test, on the host's time: a loaded host takes longer over it than a test
// waits for what it opens
beforeAll(async () => {
  await loadSkinEditor();
});

// the page's timers and clock on the tests' clock once the editor is open (`freeze`), never the host's speed
onTestsClock();

/** A window's media queries answered as a browser of `width` by `height` CSS pixels under a mouse or a finger alone
 *  answers them: a list any of its queries, a query all of its parts; a part of no size, pointer, hover or orientation
 *  left to the test page (`undefined`). */
function mediaOf(width: number, height: number, pointer: "mouse" | "finger"): (q: string) => boolean | undefined {
  const finger = pointer === "finger";
  const part = (p: string): boolean | undefined => {
    const size = /^\((min|max)-(width|height):\s*([\d.]+)px\)$/.exec(p);
    if (size !== null) {
      const v = size[2] === "width" ? width : height;
      return size[1] === "min" ? v >= Number(size[3]) : v <= Number(size[3]);
    }
    const answers: Record<string, boolean> = {
      "(pointer: coarse)": finger,
      "(pointer: fine)": !finger,
      "(any-pointer: coarse)": finger,
      "(any-pointer: fine)": !finger,
      "(hover: hover)": !finger,
      "(hover: none)": finger,
      "(orientation: landscape)": width > height,
      "(orientation: portrait)": width <= height,
    };
    return answers[p];
  };
  return (q) => {
    const lists = q.split(",").map((one) =>
      one
        .trim()
        .split(/\s+and\s+/)
        .map(part),
    );
    if (lists.some((one) => one.some((a) => a === undefined))) return undefined;
    return lists.some((one) => one.every((a) => a === true));
  };
}

/** The test page as a window of `width` by `height` under a mouse or a finger alone (`mediaOf`): its media queries and
 *  its viewport (happy-dom's); the describe's clean-up puts both back. */
function windowOf(width: number, height: number, pointer: "mouse" | "finger"): void {
  const answer = mediaOf(width, height, pointer);
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
    const list = real(q);
    const a = answer(q);
    if (a !== undefined) Object.defineProperty(list, "matches", { get: () => a });
    return list;
  });
  viewport(width, height);
}

/** The test page's viewport (happy-dom's: its own media queries follow it). */
function viewport(width: number, height: number): void {
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({ width, height });
}

/** The app at Home, then its Skins page from Home's bar (the demo core in a state of its own where `opts` say). */
async function library(opts?: MockOptions) {
  const h = await started(opts);
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  const user = person();
  await user.click(screen.getByRole("button", { name: "Skin editor" }));
  await screen.findByRole("article", { name: "Demo Phone" });
  return { h, user };
}

/** The editor opened on the demo's built-in package (`opts`: the demo core's, a desktop host's dialogs). */
async function editor(opts?: MockOptions) {
  const { h, user } = await library(opts);
  await user.click(within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Edit" }));
  const canvas = await screen.findByRole("application", { name: "Front of Demo Phone" });
  freeze();
  return { h, user, canvas };
}

/** One of the person's own packages (the demo's built-in one duplicated in the library) open in the editor, checked;
 *  `prepare` run on the core before it opens. */
async function mineOpen(prepare: (core: Core) => void = () => undefined) {
  const { h, user } = await library();
  prepare(h.core);
  await user.click(
    within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Duplicate…" }),
  );
  const dialog = await screen.findByRole("dialog", { name: "Duplicate skin" });
  await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
  const mine = await screen.findByRole("article", { name: "Demo Phone copy" });
  await user.click(within(mine).getByRole("button", { name: "Edit" }));
  await screen.findByRole("application", { name: "Front of Demo Phone copy" });
  await screen.findByRole("button", { name: "All checks pass" });
  freeze();
  return { h, user };
}

/** Mirror mode turned off where it is on (key 5, on the keypad's axis, is its own mirror image: in mirror mode it
 *  slides along the axis alone). */
/** The view `name` of the look shown, from the top row's breadcrumb, shown on the canvas. */
async function showView(user: ReturnType<typeof userEvent.setup>, name: string) {
  await user.click(screen.getByRole("button", { name: /^View: / }));
  await user.click(screen.getByRole("menuitemradio", { name }));
}

async function mirrorOff(user: ReturnType<typeof userEvent.setup>) {
  const mirror = screen.getByRole("button", { name: "Mirror" });
  if (mirror.getAttribute("aria-pressed") === "true") await user.click(mirror);
}

/** Key 5's x typed in its properties (it selected from the checklist first where it is not), mirror mode off. */
async function keyAt(user: ReturnType<typeof userEvent.setup>, x: number) {
  await mirrorOff(user);
  const row = screen.getByRole("treeitem", { name: "5, placed" });
  if (row.getAttribute("aria-selected") !== "true") await user.click(row);
  await user.clear(screen.getByLabelText("x"));
  await user.type(screen.getByLabelText("x"), `${String(x)}{Enter}`);
  await user.tab();
}

/** *Save a copy…* asked: a built-in package's own button in the top row, else its item in the top row's menu. */
async function askCopy(user: ReturnType<typeof userEvent.setup>) {
  const own = screen.queryByRole("button", { name: "Save a copy…" });
  if (own !== null) {
    await user.click(own);
    return;
  }
  await user.click(screen.getByRole("button", { name: "More for this skin" }));
  await user.click(await screen.findByRole("menuitem", { name: "Save a copy…" }));
}

/** *Save*. */
function saveButton(): HTMLElement {
  return screen.getByRole("button", { name: "Save" });
}

/** The top row's mark of a change not saved, whichever it says by now: *Unsaved changes*, then *Draft kept* once its
 *  draft is kept, a second after the change settles (a test's slower steps on a busy machine may take that long). */
function changedMark(): string | null | undefined {
  return document.querySelector("[data-skin-unsaved]")?.textContent;
}

/** The shapes drawn, by their kind and index. */
function drawn(): string[] {
  return [...document.querySelectorAll("[data-shape]")].map((e) => e.getAttribute("data-shape") ?? "");
}

/** The editor opened on the demo's curved package (`?core=demo&skins=curves`): its front's keys outlined in curves. */
async function curvedEditor() {
  const h = await started({ tickMs: 20, skins: "curves" });
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  const user = person();
  await user.click(screen.getByRole("button", { name: "Skin editor" }));
  const card = await screen.findByRole("article", { name: "Demo curves" });
  await user.click(within(card).getByRole("button", { name: "Edit" }));
  const canvas = await screen.findByRole("application", { name: "Front of Demo curves" });
  freeze();
  return { h, user, canvas };
}

/** The demo's front view in a manifest. */
function frontOf(m: Skin5Package) {
  const look = m.looks[0];
  return look?.kind === "picture" ? look.views[0] : undefined;
}

/** A key's cap on the demo's front as the canvas draws it: its box, its corners rounded as the picture rounds them. */
function cap(x: number, y: number, w: number, h: number): string {
  return faceOutline(ringOf({ rect: [x, y, w, h], r: 18 })).d;
}

/** A key's ring on the demo's front in a manifest. */
function ringOfKey(m: Skin5Package, key: string): readonly Skin5Point[] | undefined {
  return frontOf(m)?.keys?.find((k) => k.key === key)?.outline;
}

/** A ring's least x (its points' own). */
function leastX(ring: readonly Skin5Point[] | undefined): number | undefined {
  if (ring === undefined) return undefined;
  return Math.min(...ring.map((p) => (Array.isArray(p) ? p[0] : p.at[0])));
}

/** Key 5's x in a manifest (the demo's front view): its ring's least. */
function key5x(m: Skin5Package): number | undefined {
  return leastX(ringOfKey(m, "5"));
}

/** The `n`th draft kept (from 0): its id and what was kept. */
function keptCall(spy: { mock: { calls: unknown[][] } }, n: number): [string, SkinDraftKeep] {
  const c = spy.mock.calls[n];
  if (c === undefined) throw new Error(`no keep ${String(n)}`);
  return c as [string, SkinDraftKeep];
}

/** The core's opened packages with every view's picture licensed and sourced (`licence`: a package that may be
 *  exported), or with none licensed (`licence` null: one that may not). */
function licensed(core: Core, licence: string | null = "CC0-1.0"): void {
  const open = core.skinOpen.bind(core);
  vi.spyOn(core, "skinOpen").mockImplementation(async (pkg: SkinPackage) => {
    const o = await open(pkg);
    const m = JSON.parse(o.manifest) as Skin5Package;
    for (const look of m.looks) {
      if (look.kind !== "picture") continue;
      for (const v of look.views) {
        if (licence === null) delete (v.picture as { licence?: string }).licence;
        else Object.assign(v.picture, { licence, sources: [{ url: "https://example.org/demo-phone" }] });
      }
    }
    return { ...o, manifest: JSON.stringify(m) };
  });
}

/** Where the demo front's left soft key is on the fitted canvas, screen pixels: its rectangle's middle (the demo core's
 *  front: the frame (40, 60) 520 × 1280, the key (120, 640) 110 × 50). */
function lskAt(): { clientX: number; clientY: number } {
  const [sx, sy] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), [175, 665], NOMINAL);
  return { clientX: sx, clientY: sy };
}

describe("the skin editor", () => {
  beforeEach(() => {
    setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
  });
  afterEach(() => {
    setPage(null, resolveFlags("", null, null));
    vi.restoreAllMocks();
    viewport(1024, 768);
    MACHINES.select = selectTool;
  });

  it("has no door with its flag off (its kill switch)", async () => {
    setPage(null, resolveFlags("?flag.skins.editor=off", null, null));
    await library();
    expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
  });

  it("opens a built-in package on its front view, its shapes over its picture, its version, Save off with its reason", async () => {
    const { h, canvas, user } = await editor();
    expect(h.store.getState().route).toBe("skin-editor");
    expect(h.store.getState().editing).toEqual({ package: "demo-phone", door: "library" });
    expect(screen.getByText("Demo Phone", { selector: "[data-skin-title]" })).toBeInTheDocument();
    // the look and the view shown in the top row's breadcrumb, the views in its menu
    expect(screen.getByRole("button", { name: "Look: Grey" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "View: Front" }));
    const views = screen.getAllByRole("menuitemradio");
    expect(views.map((t) => t.textContent)).toEqual(["Front20 keys", "Back0 keys", "Left2 keys", "Right1 key"]);
    expect(views[0]).toHaveAttribute("aria-checked", "true");
    await user.keyboard("{Escape}");
    // the picture at its own size (the demo's drawing: 600 × 1400; its frame reaches 560 × 1340), the outlines in its
    // pixels over it
    const picture = canvas.querySelector("[data-picture]");
    expect([picture?.getAttribute("width"), picture?.getAttribute("height")]).toEqual(["600", "1400"]);
    // the front's display, its twenty keys and its four lights, over the frame
    const shapes = drawn();
    expect(shapes.filter((s) => s.startsWith("key:"))).toHaveLength(20);
    expect(shapes.filter((s) => s.startsWith("screen:"))).toEqual(["screen:0"]);
    expect(shapes.filter((s) => s.startsWith("light:"))).toHaveLength(4);
    expect(shapes[0]).toBe("frame:0");
    expect(canvas.querySelector("image")?.getAttribute("href")).toMatch(/^data:image\/svg\+xml/);
    // the checklist, against the phone's face once the core has checked the package
    expect(await screen.findByRole("treeitem", { name: "Keys, 20 of 27" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "5, placed" })).toBeInTheDocument();
    // a built-in package is never changed: its Save is Save a copy…, on; its version shown, nothing changed
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    expect(screen.getByRole("button", { name: "Save a copy…" })).toHaveAttribute("aria-disabled", "false");
    expect(document.querySelector("[data-save-why]")).toBeNull();
    expect(screen.getByText("Version 1", { selector: "[data-skin-version]" })).toBeInTheDocument();
    expect(document.querySelector("[data-skin-unsaved]")).toBeNull();
    expect(screen.queryByText(/Saving comes/)).toBeNull();
    expect(screen.getByRole("button", { name: "Undo" })).toHaveAttribute("aria-disabled", "true");
  });

  it("marks a selected key apart from every other on any picture: a wider line of the points' blue, cased", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    const width = (e: Element | null) => Number(e?.getAttribute("stroke-width") ?? 0);
    const colour = (e: Element | null) =>
      (e?.getAttribute("class") ?? "").split(" ").find((c) => c.startsWith("stroke-")) ?? "";
    const line = canvas.querySelector("[data-selected]");
    const halo = canvas.querySelector("[data-selected-halo]");
    const other = canvas.querySelector('[data-shape="key:0"]');
    // the line: at least twice an unselected key's width, in a colour no layer draws in
    expect(width(line)).toBeGreaterThanOrEqual(2 * width(other));
    expect(colour(line)).not.toBe(colour(other));
    expect(colour(line)).toBe("stroke-edit-point");
    // under it its casing, a dark rim a pixel wider each side, so that the line reads on a light photo and on a dark one
    expect(halo?.getAttribute("d")).toBe(line?.getAttribute("d"));
    expect(width(halo)).toBe(width(line) + 2);
    expect(colour(halo)).toBe("stroke-edit-rim-dark");
  });

  it("lays its rows out so that nothing covers or squeezes another on a narrow window", async () => {
    const { canvas } = await editor();
    // the canvas's foot: the readout and the zoom's bar in one row that wraps upward, never one over the other
    const foot = document.querySelector("[data-canvas-foot]");
    expect(foot?.className).toMatch(/(^| )flex-wrap-reverse( |$)/);
    if (!(foot instanceof HTMLElement)) throw new Error("no foot under the canvas");
    expect(within(foot).getByRole("button", { name: "Zoom in" })).toBeInTheDocument();
    expect(canvas.contains(foot)).toBe(false);
    // the save state in one place, beside Undo and Redo, whatever the width
    expect(document.querySelector("[data-skin-actions] [data-skin-slot]")).not.toBeNull();
    expect(
      document.querySelector("[data-skin-views] [data-skin-slot], [data-skin-package-row] [data-skin-slot]"),
    ).toBeNull();
    // the canvas's focus ring drawn inside it, over the picture; a row of the checklist shrinks to its room (its Place
    // and ⋯ never pushed out), shaded while pressed
    const ring = canvas.querySelector("[data-canvas-focus]")?.getAttribute("class") ?? "";
    expect(ring).toMatch(/(^| )outline-offset-\(--focus-offset-inset\)( |$)/);
    expect(ring).toMatch(/(^| )group-focus-visible:block( |$)/);
    const five = screen.getByRole("treeitem", { name: "5, placed" });
    const line = five.firstElementChild;
    expect(line?.className).toMatch(/(^| )min-w-0( |$)/);
    expect(line?.className).toMatch(/(^| )pressed:overlay-pressed( |$)/);
    // held, by a finger as by a mouse: marked so until let go
    fireEvent.pointerDown(five, { pointerId: 1, pointerType: "touch" });
    expect(line).toHaveAttribute("data-pressed");
    fireEvent.pointerUp(five, { pointerId: 1, pointerType: "touch" });
    expect(line).not.toHaveAttribute("data-pressed");
    // the top row of one shape whatever it says: neither wrapping nor scrolling, its lines the window's to set (the
    // breadcrumb a line of its own below 56rem), the package's title cut short where it has no room
    const row = document.querySelector("[data-skin-top-row]");
    expect(row?.className).toMatch(/(^| )grid( |$)/);
    expect(row?.className).not.toMatch(/flex-wrap|overflow-x-auto/);
    expect(
      screen.getByRole("navigation", { name: "Look and view shown" }).closest("[data-skin-views]")?.className,
    ).toMatch(/@max-\[56rem\]\/page:row-start-2/);
    expect(document.querySelector("[data-skin-title]")?.className).toMatch(/(^| )truncate( |$)/);
    // a built-in package's Save a copy… is on: no reason beside it
    expect(document.querySelector("[data-save-short]")).toBeNull();
  });

  it("keeps a place for each word the first change shows or hides in the top row, so that nothing in it moves", async () => {
    const { user } = await mineOpen();
    const row = document.querySelector("[data-skin-top-row]");
    const slots = () => [...(row?.querySelectorAll("[data-skin-slot]") ?? [])];
    const places = () => slots().map((e) => e.className.replace(/(^| )invisible(?= |$)/, ""));
    // two marks of the package's state: the save state's place and the check's count. Nothing changed: "Unsaved
    // changes" not said, its place kept, hidden from the accessibility tree; Save's reason its tooltip and description
    expect(document.querySelector("[data-skin-unsaved]")).toBeNull();
    expect(slots()).toHaveLength(1);
    expect(slots()[0]).toHaveAttribute("aria-hidden", "true");
    expect(row?.querySelector("button[data-skin-checks]")?.className).toMatch(/(^| )w-30( |$)/);
    expect(document.querySelector("[data-save-why], [data-save-short]")).toBeNull();
    expect(saveButton()).toHaveAccessibleDescription(SAVE_NOTHING);
    const before = places();
    // the first change: said where its place was, every place where it was; once its draft is kept, said so there
    await keyAt(user, 130);
    expect(screen.getByText("Unsaved changes", { selector: "[data-skin-unsaved]" })).toBeInTheDocument();
    expect(places()).toEqual(before);
    await advance(KEEP_AFTER_MS);
    expect(
      await screen.findByText("Draft kept", { selector: '[data-skin-unsaved][data-save-state="kept"]' }),
    ).toBeInTheDocument();
    expect(places()).toEqual(before);
    // each place of a fixed width, its words on one line, cut short where they have no room
    for (const e of slots())
      expect(e.className).toMatch(/(?=.*(^| )w-\S+)(?=.*whitespace-nowrap)(?=.*(^| )truncate( |$))/);
  });

  it("offers Save a copy in its menu, says why Export is off in plain words (a finding a line, the views it holds for together), and Discard only once something changed", async () => {
    // the demo's pictures given no licence
    const { user } = await mineOpen((core) => {
      licensed(core, null);
    });
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    const menu = await screen.findByRole("menu");
    const why = menu.querySelector("[data-export-why]");
    // plain words, not a label of the menu's: a finding a line, in the check's words, the views it holds for named
    // together (the demo core's four views lack the same licence: one line, not four)
    expect(why?.getAttribute("data-slot")).toBeNull();
    const lines = [...(why?.children ?? [])].map((l) => l.textContent);
    expect(lines).toEqual([
      "views `front`, `back`, `left`, `right`: no licence: give it one that allows redistribution, " +
        "one of CC-BY-4.0, CC-BY-SA-4.0, CC0-1.0, CC-BY-3.0, CC-BY-SA-3.0",
    ]);
    // Export… says it of itself, to a screen reader as to the eye: the reason the row's second line
    const exportItem = within(menu).getByRole("menuitem", { name: /^Export…/ });
    expect(exportItem).toContainElement(why as HTMLElement);
    // Save a copy… on; Discard changes not offered with nothing changed
    expect(within(menu).getByRole("menuitem", { name: "Save a copy…" })).not.toHaveAttribute("aria-disabled");
    expect(within(menu).queryByRole("menuitem", { name: "Discard changes" })).toBeNull();
  });

  it("is checked by the core as it opens and as it changes: the count, the findings' drawer, each showing its place", async () => {
    const { user, canvas } = await editor();
    // the demo core's check of its package: the look has no place for four of the face's keys, a note; the line in the
    // count's tooltip and the drawer's head
    const count = await screen.findByRole("button", { name: "All checks pass" });
    expect(count).toHaveAttribute("aria-expanded", "false");
    expect(document.querySelector("[data-findings-drawer]")).toBeNull();
    await user.click(count);
    expect(screen.getByText("All checks pass, 1 note", { selector: "[data-skin-check-line]" })).toBeInTheDocument();
    expect(document.querySelector("[data-findings-drawer]")).not.toBeNull();
    const findings = () => within(screen.getByRole("list", { name: "Findings" })).getAllByRole("button");
    expect(findings().map((b) => b.getAttribute("data-finding"))).toEqual(["note"]);
    // a note of the fit in the app's words: the look by its title, the keys by their names in a sentence, no code
    expect(findings()[0]).toHaveTextContent(
      "Grey has no place for the headset button, charger, headset or SIM card. The phone's menu still offers them.",
    );
    expect(findings()[0]?.querySelector("code")).toBeNull();
    // the key 5 moved past the frame's right edge (mirror mode off: on the axis, it would only slide along it): one to
    // fix, said first
    await keyAt(user, 470);
    expect(await screen.findByRole("button", { name: "1 to fix" })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText("1 to fix, 1 note", { selector: "[data-skin-check-line]" })).toBeInTheDocument();
    expect(findings()[0]).toHaveTextContent("Look grey, view front: the key 5 leaves the frame");
    expect(findings()[0]).toHaveAttribute("data-finding", "error");
    // on the picture: key 5 ringed in the findings' red, its badge numbered 1, solid for an error
    expect(canvas.querySelector('[data-finding-ring="1"]')?.getAttribute("class")).toContain("stroke-edit-finding");
    expect(canvas.querySelector('[data-finding-badge="1"]')).toHaveAttribute("data-finding", "error");
    expect(canvas.querySelector('[data-finding-badge="1"] > span')?.className).toMatch(/(^| )bg-destructive( |$)/);
    // its name as said: the drawer's words, no code marks read out
    expect(canvas.querySelector('[data-finding-badge="1"]')).toHaveAccessibleName(
      "Finding 1: look grey, view front: the key 5 leaves the frame",
    );
    // a finding shows what it is about: from the left view, the error shows the front with its key selected
    await showView(user, "Left");
    await screen.findByRole("application", { name: "Left of Demo Phone" });
    await user.click(
      within(screen.getByRole("list", { name: "Findings" })).getByRole("button", { name: /leaves the frame/ }),
    );
    await screen.findByRole("application", { name: "Front of Demo Phone" });
    expect(screen.getByRole("treeitem", { name: "5, placed" })).toHaveAttribute("aria-selected", "true");
    expect(findings()[0]).toHaveAttribute("aria-current", "true");
    // marked as the structure's chosen row is: the neutral fill, no line and no accent
    expect(findings()[0]?.className).toMatch(/(^| )bg-nav-current( |$)/);
    expect(findings()[0]?.className).not.toMatch(/selected/);
    expect(findings()[1]?.className).not.toMatch(/(^| )bg-nav-current( |$)/);
    // said in plain words, no code marks read out
    expect(document.querySelector("[data-skin-canvas] [aria-live]")?.textContent).toBe(
      "Finding 1 of 2: look grey, view front: the key 5 leaves the frame",
    );
    // brought into view, at 8:1 at most
    expect(Number(canvas.getAttribute("data-zoom"))).toBeLessThanOrEqual(8);
    // F8 and ': the next finding shown, the drawer open or not (Shift: the one before)
    canvas.focus();
    await user.keyboard("{F8}");
    expect(findings()[1]).toHaveAttribute("aria-current", "true");
    await user.keyboard("{Shift>}{F8}{/Shift}");
    expect(findings()[0]).toHaveAttribute("aria-current", "true");
    // the change undone: nothing to fix again, no mark on the picture
    await user.click(screen.getByRole("button", { name: "Undo" }));
    expect(await screen.findByRole("button", { name: "All checks pass" })).toBeInTheDocument();
    // Escape folds the drawer, and the count opens it again; its close button folds it too
    canvas.focus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("list", { name: "Findings" })).toBeNull();
    expect(screen.getByRole("button", { name: "All checks pass" })).toHaveAttribute("aria-expanded", "false");
    await user.click(screen.getByRole("button", { name: "All checks pass" }));
    await user.click(screen.getByRole("button", { name: "Close the findings" }));
    expect(screen.queryByRole("list", { name: "Findings" })).toBeNull();
    // closed, a note is not marked on the picture; ' steps to a finding all the same
    expect(canvas.querySelector("[data-finding-badge]")).toBeNull();
    canvas.focus();
    fireEvent.keyDown(canvas, { key: "'", code: "Quote" });
    expect(screen.getByText(/^Finding \d of \d+: /, { selector: "[aria-live]" })).toBeInTheDocument();
  });

  it("the strip offers the drawing tools with their letters", async () => {
    const { user, canvas } = await editor();
    const strip = screen.getByRole("toolbar", { name: "Tools" });
    expect(
      within(strip)
        .getAllByRole("button")
        .map((b) => [b.getAttribute("aria-label"), b.getAttribute("aria-keyshortcuts")]),
    ).toEqual([
      ["Select", "V"],
      ["Points", "A"],
      ["Reshape", "W"],
      ["Pen", "P"],
      ["Box", "R"],
      ["Rounded box", "U"],
      ["Ellipse", "E"],
      ["Frame", null],
      ["Scale", null],
      ["Hand", "H"],
    ]);
    // each letter in its tool's tooltip under a mouse (on a small button it would touch the icon), and the letter
    // takes it anywhere in the editor but a field
    expect(within(strip).getByRole("button", { name: "Box" }).querySelector("[data-tool-letter]")).toBeNull();
    canvas.focus();
    for (const [letter, name] of [
      ["p", "Pen"],
      ["r", "Box"],
      ["u", "Rounded box"],
      ["e", "Ellipse"],
    ] as const) {
      await user.keyboard(letter);
      expect(within(strip).getByRole("button", { name })).toHaveAttribute("aria-pressed", "true");
    }
  });

  it("Place on volup arms the Pen; the outline drawn is volup, the next unplaced key armed; Escape ends it", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    const strip = screen.getByRole("toolbar", { name: "Tools" });
    const hint = () => document.querySelector("[data-skin-hint]")?.textContent ?? "";
    // the view's axis as the session holds it: its line on the canvas and its words, held through the draw
    const axis = () => [
      canvas.querySelector("[data-axis]")?.outerHTML ?? "",
      document.querySelector("[data-axis-words]")?.textContent ?? "",
    ];
    const axisBefore = axis();
    await user.click(screen.getByRole("button", { name: "Place volup" }));
    expect(within(strip).getByRole("button", { name: "Pen" })).toHaveAttribute("aria-pressed", "true");
    // the chip names the row; the hint says how to draw it, not the row again
    expect(document.querySelector("[data-placing-words]")).toHaveTextContent(/^Placing volup · /);
    expect(hint()).toMatch(/^Pen · .* · Escape: stop placing$/);
    // drawn by four clicks on the canvas, (60, 250) to (90, 330), and a click on the first point closing it
    const at = (p: Pair) => {
      const [x, y] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), p, NOMINAL);
      return { clientX: x, clientY: y };
    };
    const click = (p: Pair) => {
      fireEvent.pointerMove(canvas, { ...at(p), pointerId: 1, buttons: 0 });
      fireEvent.pointerDown(canvas, { ...at(p), pointerId: 1, button: 0, buttons: 1, detail: 1 });
      fireEvent.pointerUp(canvas, { ...at(p), pointerId: 1, button: 0, detail: 1 });
    };
    for (const p of [
      [60, 250],
      [90, 250],
      [90, 330],
      [60, 330],
    ] as const) {
      click(p);
    }
    // while it is drawn: its sides so far, its points, the band to the pointer
    expect(canvas.querySelector('[data-drawing="open"]')).not.toBeNull();
    expect(canvas.querySelectorAll('[data-handles="drawing"] [data-handle^="point:"]')).toHaveLength(4);
    click([60, 250]);
    expect(await screen.findByRole("treeitem", { name: "volup, placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "Keys, 21 of 27" })).toBeInTheDocument();
    expect(canvas.querySelector('[data-drawing="open"]')).toBeNull();
    // the axis where it was: a key drawn counts toward the axis found at the next open, never mid-session
    expect(axis()).toEqual(axisBefore);
    // on to the next key the view leaves out, what was placed said with how to edit it
    expect(hint()).toBe("Key volup placed · next: voldown · A: edit it");
    expect(screen.queryByRole("button", { name: "Place volup" })).toBeNull();
    // Escape: placing ended, back to Select
    canvas.focus();
    await user.keyboard("{Escape}");
    expect(hint()).not.toMatch(/^Placing/);
    expect(within(strip).getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
  });

  it("offers Place on a display the view leaves out, which arms the screen tool; drawn, the chain ends with the displays", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    const strip = screen.getByRole("toolbar", { name: "Tools" });
    const hint = () => document.querySelector("[data-skin-hint]")?.textContent ?? "";
    await user.click(screen.getByRole("treeitem", { name: "main, placed" }));
    canvas.focus();
    await user.keyboard("{Delete}");
    await user.click(await screen.findByRole("button", { name: "Place main" }));
    // the screen tool, in a slot of its own while it is in hand
    expect(within(strip).getByRole("button", { name: "Screen" })).toHaveAttribute("aria-pressed", "true");
    expect(document.querySelector("[data-placing-words]")).toHaveTextContent(/^Placing main · /);
    expect(hint()).toMatch(/ · Escape: stop placing$/);
    // drawn by a drag on the canvas: the display placed, no display left to place
    const at = (p: Pair) => {
      const [x, y] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), p, NOMINAL);
      return { clientX: x, clientY: y };
    };
    fireEvent.pointerDown(canvas, { ...at([120, 200]), pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerMove(canvas, { ...at([400, 420]), pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { ...at([400, 420]), pointerId: 1, button: 0, detail: 1 });
    expect(await screen.findByRole("treeitem", { name: "main, placed" })).toBeInTheDocument();
    expect(screen.getByText("All displays placed")).toBeInTheDocument();
    expect(within(strip).queryByRole("button", { name: "Screen" })).toBeNull();
  });

  it("offers a placed row's ⋯: Zoom to brings it into view, Redraw draws it again in its place, Delete outline takes it out", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    const hint = () => document.querySelector("[data-skin-hint]")?.textContent ?? "";
    const more = async (name: string, item: string) => {
      await user.click(screen.getByRole("button", { name: `More for ${name}` }));
      await user.click(await screen.findByRole("menuitem", { name: new RegExp(`^${item}`) }));
    };
    // Zoom to: key 5 selected and brought into view
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    await more("5", "Zoom to");
    expect(canvas).not.toHaveAttribute("data-zoom", "fit");
    expect(screen.getByRole("treeitem", { name: "5, placed" })).toHaveAttribute("aria-selected", "true");
    canvas.focus();
    await user.keyboard("0");
    // Redraw: the Pen armed for key 5 again; four clicks and a close, its outline written in its place
    const keys = () => [...canvas.querySelectorAll('[data-shape^="key:"]')].map((e) => e.getAttribute("data-shape"));
    const before = keys();
    await more("5", "Redraw");
    expect(document.querySelector("[data-placing-words]")).toHaveTextContent(/^Placing 5 again · /);
    expect(hint()).toMatch(/ · Escape: stop placing$/);
    const at = (p: Pair) => {
      const [x, y] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), p, NOMINAL);
      return { clientX: x, clientY: y };
    };
    const click = (p: Pair) => {
      fireEvent.pointerMove(canvas, { ...at(p), pointerId: 1, buttons: 0 });
      fireEvent.pointerDown(canvas, { ...at(p), pointerId: 1, button: 0, buttons: 1, detail: 1 });
      fireEvent.pointerUp(canvas, { ...at(p), pointerId: 1, button: 0, detail: 1 });
    };
    for (const p of [
      [60, 250],
      [90, 250],
      [90, 330],
      [60, 330],
      [60, 250],
    ] as const) {
      click(p);
    }
    expect(await screen.findByText("Key 5 drawn again")).toBeInTheDocument();
    expect(keys()).toEqual(before);
    expect(screen.getByRole("button", { name: "Undo" })).toHaveAttribute("data-step", "redraw key 5");
    // Remove outline: taken out as Delete takes it, its row offering Place
    await more("5", "Delete outline");
    expect(await screen.findByRole("button", { name: "Place 5" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "5, not placed" })).toBeInTheDocument();
  });

  it("on a phone that opens: the breadcrumb names a view by its pose and side, and its moves by the pose they lead to", async () => {
    const { user } = await library({ skins: "poses" });
    const card = await screen.findByRole("article", { name: "Demo two-pose phone" });
    await user.click(within(card).getByRole("button", { name: "Edit" }));
    await screen.findByRole("navigation", { name: "Look and view shown" });
    // the breadcrumb names the view by its pose and side
    expect(screen.getByRole("button", { name: "View: Closed · Front" })).toBeInTheDocument();
    // the closed front's move, named by the pose it leads to
    expect(await screen.findByRole("treeitem", { name: /^to open, / })).toBeInTheDocument();
  });

  it("Place under the mirror, a pair both taken out, brings the keypad's place for the key into view", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    expect(screen.getByRole("button", { name: "Mirror" })).toHaveAttribute("aria-pressed", "true");
    // 4 taken out, and 6, its partner, with it
    await user.click(screen.getByRole("button", { name: "More for 4" }));
    await user.click(await screen.findByRole("menuitem", { name: /^Delete outline/ }));
    await screen.findByRole("button", { name: "Place 6" });
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    await user.click(screen.getByRole("button", { name: "Place 4" }));
    // zoomed in to where the keypad's grid puts 4
    expect(canvas).not.toHaveAttribute("data-zoom", "fit");
    expect(Number(canvas.getAttribute("data-zoom"))).toBeGreaterThan(1);
  });

  it("Place brings where the key is expected into view: its partner's mirror image across the axis", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    // mirror mode off, key 1 taken out alone: its partner, key 3, stays
    await user.click(screen.getByRole("button", { name: "Mirror" }));
    await user.click(screen.getByRole("button", { name: "More for 1" }));
    await user.click(await screen.findByRole("menuitem", { name: /^Delete outline/ }));
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    await user.click(await screen.findByRole("button", { name: "Place 1" }));
    // zoomed in to it: key 1 a key's size on the screen, not the fit's
    expect(canvas).not.toHaveAttribute("data-zoom", "fit");
    expect(Number(canvas.getAttribute("data-zoom"))).toBeGreaterThan(1);
  });

  it("while a row is placed: its chip says how, N or Skip skips it, Ctrl+D repeats the last outline at its spot, Stop ends", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    const chip = () => document.querySelector("[data-placing-chip]");
    const said = () => document.querySelector("[data-skin-canvas] [aria-live]")?.textContent ?? "";
    // mirror mode off, keys 1 and 4 taken out alone: their partners, 3 and 6, stay
    await user.click(screen.getByRole("button", { name: "Mirror" }));
    for (const name of ["1", "4"]) {
      await user.click(screen.getByRole("button", { name: `More for ${name}` }));
      await user.click(await screen.findByRole("menuitem", { name: /^Delete outline/ }));
    }
    expect(chip()).toBeNull();
    await user.click(await screen.findByRole("button", { name: "Place 1" }));
    expect(chip()).toHaveTextContent("Placing 1 · Pen · Sharp corners");
    // one of the canvas foot's clusters, its height and type theirs, its buttons theirs
    expect(chip()).toHaveAttribute("data-slot", "control-cluster");
    expect(within(chip() as HTMLElement).getByRole("button", { name: "Stop" })).toHaveAttribute(
      "data-slot",
      "cluster-button",
    );
    // Ctrl+D with nothing drawn yet: refused, said why
    canvas.focus();
    await user.keyboard("{Control>}d{/Control}");
    expect(document.querySelector("[data-skin-hint]")).toHaveTextContent("Nothing to repeat: draw 1 first");
    // key 1 drawn by four clicks and a close: the chain on to 4
    // Place framed where 1 is expected (3's mirror image): zoomed in from the fit
    expect(canvas).not.toHaveAttribute("data-zoom", "fit");
    const box = canvas.getBoundingClientRect();
    const mid = { clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 };
    const click = (dx: number, dy: number) => {
      const at = { clientX: mid.clientX + dx, clientY: mid.clientY + dy };
      fireEvent.pointerMove(canvas, { ...at, pointerId: 1, buttons: 0 });
      fireEvent.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 1 });
      fireEvent.pointerUp(canvas, { ...at, pointerId: 1, button: 0, detail: 1 });
    };
    for (const [dx, dy] of [
      [-40, -30],
      [40, -30],
      [40, 30],
      [-40, 30],
      [-40, -30],
    ] as const) {
      click(dx, dy);
    }
    expect(await screen.findByRole("treeitem", { name: "1, placed" })).toBeInTheDocument();
    expect(chip()).toHaveTextContent("Placing 4");
    // Ctrl+D: key 1's outline placed for 4, where 6's mirror image says it goes; one step, named as a drawing
    await user.keyboard("{Control>}d{/Control}");
    expect(await screen.findByRole("treeitem", { name: "4, placed" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Undo" })).toHaveAttribute("data-step", "draw key 4");
    expect(said()).toMatch(/^Key 4 placed as the last outline · Placing /);
    // N: the row placed skipped, the chain on; Skip does the same
    const before = chip()?.textContent ?? "";
    await user.keyboard("n");
    expect(said()).toMatch(/ skipped · Placing /);
    expect(chip()?.textContent).not.toBe(before);
    const skip = within(chip() as HTMLElement).getByRole("button", { name: "Skip" });
    expect(skip).toHaveAttribute("aria-keyshortcuts", "N");
    // Stop: placing ended, back to Select
    await user.click(within(chip() as HTMLElement).getByRole("button", { name: "Stop" }));
    expect(chip()).toBeNull();
    expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
  });

  it("walks the view's rows as a tree, the selection following the row, and filters its rows", async () => {
    const { user } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    await user.click(screen.getByRole("treeitem", { name: "1, placed" }));
    await user.keyboard("{ArrowDown}");
    const two = screen.getByRole("treeitem", { name: "2, placed" });
    expect(two).toHaveFocus();
    expect(two).toHaveAttribute("aria-selected", "true");
    // Left: to its list's row, which Left folds and Right opens again; Down back to the first key
    await user.keyboard("{ArrowLeft}");
    const keys = screen.getByRole("treeitem", { name: "Keys, 20 of 27" });
    expect(keys).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(keys).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("treeitem", { name: "2, placed" })).toBeNull();
    await user.keyboard("{ArrowRight}");
    expect(keys).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{ArrowRight}");
    expect(keys.querySelector('[role="treeitem"]')).toHaveFocus();
    // Shift+F10: the row's ⋯ menu
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(await screen.findByRole("menuitem", { name: /^Zoom to/ })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    // the filter: the rows whose name holds what is typed; none, said; Escape clears it
    const filter = screen.getByRole("searchbox", { name: "Filter the rows" });
    // never squeezed by a long list: its own height whole
    expect(filter.closest('[data-slot="search-field"]')?.parentElement?.className).toMatch(/(^| )shrink-0( |$)/);
    await user.type(filter, "lsk");
    expect(screen.getByRole("treeitem", { name: "lsk, placed" })).toBeInTheDocument();
    expect(screen.queryByRole("treeitem", { name: "5, placed" })).toBeNull();
    await user.clear(filter);
    await user.type(filter, "zzz");
    expect(screen.getByText("No row matches “zzz”.")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(filter).toHaveValue("");
    expect(screen.getByRole("treeitem", { name: "5, placed" })).toBeInTheDocument();
  });

  it("brings the row of a shape selected on the canvas into sight, its list opened again, the focus left on the canvas", async () => {
    const { user, canvas } = await editor();
    // what the rows are asked to scroll into sight
    const brought: Element[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      brought.push(this);
    });
    // the Keys list folded from the tree (key 1 chosen there, Left to its list, Left folds it)
    await user.click(await screen.findByRole("treeitem", { name: "1, placed" }));
    await user.keyboard("{ArrowLeft}{ArrowLeft}");
    const keys = screen.getByRole("treeitem", { name: "Keys, 20 of 27" });
    expect(keys).toHaveAttribute("aria-expanded", "false");
    brought.length = 0;
    // lsk clicked on the canvas: its list open again, its row selected and brought into sight, the canvas keeping the
    // focus
    canvas.focus();
    fireEvent.pointerDown(canvas, { ...lskAt(), pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerUp(canvas, { ...lskAt(), pointerId: 1, button: 0, buttons: 0, detail: 1 });
    expect(keys).toHaveAttribute("aria-expanded", "true");
    const lsk = await screen.findByRole("treeitem", { name: "lsk, placed" });
    expect(lsk).toHaveAttribute("aria-selected", "true");
    expect(lsk).toHaveAttribute("data-node", "shape:key:0");
    expect(brought).toContain(lsk);
    expect(canvas).toHaveFocus();
  });

  it("leaves the keys a structure's tree takes to the tree while it has the focus; the canvas's own keys act on the canvas", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    const shape = () => canvas.querySelector("[data-selected]")?.getAttribute("d") ?? null;
    const was = shape();
    // a tree of the structure, focused (its own keys are its; the canvas does not also act on them)
    const tree = document.createElement("div");
    tree.setAttribute("role", "tree");
    tree.tabIndex = 0;
    document.querySelector("[data-skin-editing]")?.appendChild(tree);
    tree.focus();
    await user.keyboard("{ArrowRight}{Delete}{F2}{Control>}d{/Control}{Shift>}{F10}{/Shift}");
    expect(shape()).toBe(was);
    expect(screen.getByRole("treeitem", { name: "5, placed" })).toBeInTheDocument();
    expect(document.querySelector("[data-skin-hint]")?.textContent ?? "").not.toMatch(/Ctrl\+D/);
    // a tool's letter still acts from the tree
    await user.keyboard("a");
    expect(screen.getByRole("button", { name: "Points" })).toHaveAttribute("aria-pressed", "true");
    // on the canvas, Delete takes the selection out
    await user.keyboard("v");
    canvas.focus();
    await user.keyboard("{Delete}");
    expect(await screen.findByRole("treeitem", { name: "5, not placed" })).toBeInTheDocument();
    tree.remove();
  });

  it("says each step in its own words: a run of nudges of a point said once let go, a Delete after it as a Delete", async () => {
    const { user, canvas } = await editor();
    const said = () => document.querySelector("[data-skin-canvas] [aria-live]")?.textContent ?? "";
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    canvas.focus();
    // the points tool, key 5's first point, nudged; let go of the point, then the key taken out
    await user.keyboard("a{Tab}{ArrowRight}");
    expect(said()).toBe("key 5 reshaped, set by hand");
    await user.keyboard("{Escape}{Delete}");
    expect(said()).toBe("delete key 5");
    await user.keyboard("{Control>}z{/Control}");
    // a nudge whose key is still held when Delete comes: the Delete said in its own words
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    canvas.focus();
    await user.keyboard("a{Tab}{ArrowRight>}");
    await user.keyboard("{Escape}{Delete}{/ArrowRight}");
    expect(said()).toBe("delete key 5");
  });

  it("says a key taken out by its step, its partner with it in mirror mode; undone and redone, never said reshaped", async () => {
    const { user, canvas } = await editor();
    await screen.findByRole("treeitem", { name: "Keys, 20 of 27" });
    // what the canvas says is never a shape reshaped or moved: the one taken out, or the one now in its place
    const wrongWords = () => screen.queryByText(/ (reshaped|moved)\b/);
    await user.click(screen.getByRole("treeitem", { name: "4, placed" }));
    canvas.focus();
    await user.keyboard("{Delete}");
    expect(screen.getByText("delete 4 and 6")).toBeInTheDocument();
    expect(wrongWords()).toBeNull();
    // the hint offers the way back, and no longer once it is taken
    const hint = () => document.querySelector("[data-skin-hint]")?.textContent ?? "";
    expect(hint()).toBe("Delete 4 and 6 · Undo: Ctrl+Z");
    // the mirror on: 4 taken out with its partner 6
    expect(screen.getByRole("button", { name: "Mirror" })).toHaveAttribute("aria-pressed", "true");
    expect(await screen.findByRole("treeitem", { name: "4, not placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "6, not placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "Keys, 18 of 27" })).toBeInTheDocument();
    // undone: both back, 4 selected; redone: out again; neither said as a reshape or a move
    await user.keyboard("{Control>}z{/Control}");
    expect(await screen.findByRole("treeitem", { name: "4, placed" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("treeitem", { name: "6, placed" })).toBeInTheDocument();
    expect(wrongWords()).toBeNull();
    expect(hint()).not.toMatch(/Undo/);
    await user.keyboard("{Control>}y{/Control}");
    expect(await screen.findByRole("treeitem", { name: "4, not placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "6, not placed" })).toBeInTheDocument();
    expect(wrongWords()).toBeNull();
    // mirror mode off: 4 alone taken out, 6 kept
    await user.keyboard("{Control>}z{/Control}");
    await mirrorOff(user);
    await user.click(await screen.findByRole("treeitem", { name: "4, placed" }));
    canvas.focus();
    await user.keyboard("{Delete}");
    expect(screen.getByText("delete key 4")).toBeInTheDocument();
    expect(await screen.findByRole("treeitem", { name: "4, not placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "6, placed" })).toBeInTheDocument();
  });

  it("lists the view against the phone's face: what it leaves out, and a name the phone lacks", async () => {
    const { user } = await editor();
    // the front against the demo board's face: twenty of its keys placed, the rest not, each said; the keypad's light
    // too, the grips' placed
    expect(await screen.findByRole("treeitem", { name: "Keys, 20 of 27" })).toBeInTheDocument();
    // what the list is, behind the head's ⓘ
    await user.click(screen.getByRole("button", { name: "About this list" }));
    expect(screen.getByText("What this view places, by the phone's names (ab12-0100).")).toBeInTheDocument();
    const volup = screen.getByRole("treeitem", { name: "volup, not placed" });
    expect(volup).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByRole("treeitem", { name: "keypad, not placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "side.upper-left, placed" })).toBeInTheDocument();
    // a name the phone lacks: key 5 renamed x, said not on this phone, and the face's 5 not placed
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    const name = screen.getByLabelText("Key (the phone's name)");
    await user.clear(name);
    await user.type(name, "x");
    await user.tab();
    const x = await screen.findByRole("treeitem", { name: "x, not on this phone" });
    expect(screen.getByRole("treeitem", { name: "5, not placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "Keys, 19 of 27" })).toBeInTheDocument();
    // the row selects its outline
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    await user.click(x);
    expect(x).toHaveAttribute("aria-selected", "true");
    // the left view: its own rows, the volume keys placed there
    await showView(user, "Left");
    expect(await screen.findByRole("treeitem", { name: "volup, placed" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: "Keys, 2 of 27" })).toBeInTheDocument();
  });

  it("lists the view's frame first, its row selecting it, and says at its foot what a press would take", async () => {
    const { user, canvas } = await editor();
    const row = screen.getByRole("treeitem", { name: "the frame, placed" });
    expect(document.querySelector('[role="treeitem"][data-row]')).toBe(row);
    await user.click(row);
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "frame:0");
    // the hint line: the tool's words, then what the pointer is over
    const hint = () => document.querySelector("[data-skin-hint]")?.textContent ?? "";
    expect(hint()).toMatch(/^Select: /);
    fireEvent.pointerMove(canvas, { ...lskAt(), pointerId: 1, buttons: 0 });
    expect(hint()).toMatch(/^key lsk: drag to move it/);
    fireEvent.pointerLeave(canvas);
    expect(hint()).toMatch(/^Select: /);
  });

  it("checks the package once a drag is let go, not while it is under way", async () => {
    const { h, canvas } = await editor();
    await screen.findByRole("button", { name: "All checks pass" });
    const checks = vi.spyOn(h.core, "skinCheck");
    const lsk = lskAt();
    fireEvent.pointerDown(canvas, { ...lsk, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerMove(canvas, { ...lsk, clientX: lsk.clientX + 20, pointerId: 1, buttons: 1 });
    // past the rest a change waits for before it is checked: none while the key is held
    await advance(450);
    expect(checks).not.toHaveBeenCalled();
    fireEvent.pointerUp(canvas, { ...lsk, clientX: lsk.clientX + 20, pointerId: 1, button: 0 });
    await waitFor(() => {
      expect(checks).toHaveBeenCalledTimes(1);
    });
  });

  it("says when the core did not check the package, in the core's words", async () => {
    const { h, user } = await library();
    vi.spyOn(h.core, "skinCheck").mockRejectedValue(new Error("the core was ended"));
    await user.click(within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Edit" }));
    const count = await screen.findByRole("button", { name: "Not checked" });
    await user.click(count);
    expect(screen.getByText("Not checked: the core was ended", { selector: "[data-skin-check-line]" })).toBeVisible();
  });

  it("zooms in steps to 64:1 and fits again, hides a layer and shows another view fitted", async () => {
    const { user, canvas } = await editor();
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    await user.click(screen.getByRole("button", { name: "Zoom in" }));
    expect(canvas.getAttribute("data-zoom")).not.toBe("fit");
    for (let i = 0; i < 24; i++) await user.click(screen.getByRole("button", { name: "Zoom in" }));
    expect(canvas).toHaveAttribute("data-zoom", "64.000");
    expect(screen.getByText("64:1")).toBeInTheDocument();
    // the demo's picture is a drawing (an SVG): never ruled, never drawn as squares, sharp at 64:1
    expect(canvas.querySelector("[data-pixel-grid]")).toBeNull();
    expect(canvas.querySelector("image")?.getAttribute("style")).toContain("auto");
    canvas.focus();
    await user.keyboard("0");
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    // the keys' layer hidden from the view's menu: no key drawn; the moves' layer there too
    await user.click(screen.getByRole("button", { name: "View" }));
    const layer = (name: string) => screen.getByRole("menuitemcheckbox", { name });
    expect(layer("Moves")).toBeInTheDocument();
    await user.click(layer("Keys"));
    expect(layer("Keys")).toHaveAttribute("aria-checked", "false");
    expect(drawn().filter((s) => s.startsWith("key:"))).toEqual([]);
    // the left side: its two volume keys
    await user.click(layer("Keys"));
    await user.keyboard("{Escape}");
    await showView(user, "Left");
    await screen.findByRole("application", { name: "Left of Demo Phone" });
    expect(drawn().filter((s) => s.startsWith("key:"))).toEqual(["key:0", "key:1"]);
  });

  it("steps through the shapes by the page keys, showing each, and brings the selection into view at 8:1 at most", async () => {
    const { user, canvas } = await editor();
    canvas.focus();
    // Page Down from nothing: the view's first shape (its frame), then the next, each said
    await user.keyboard("{PageDown}");
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "frame:0");
    await user.keyboard("{PageDown}");
    const first = canvas.querySelector("[data-selected]")?.getAttribute("data-selected");
    expect(first).toMatch(/^screen:|^key:/);
    // Page Up: back to the frame; once more: round to the last
    await user.keyboard("{PageUp}");
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "frame:0");
    // key 5 picked, Shift+2: in view, never past 8:1
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    canvas.focus();
    await user.keyboard("{Shift>}@{/Shift}");
    expect(Number(canvas.getAttribute("data-zoom"))).toBeGreaterThan(1);
    expect(Number(canvas.getAttribute("data-zoom"))).toBeLessThanOrEqual(8);
  });

  it("says where the pointer is on the picture, in its pixels and millimetres, at the canvas's foot", async () => {
    const { canvas } = await editor();
    const lsk = lskAt();
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1, buttons: 0 });
    // the demo's views: 10 pixels a millimetre
    expect(document.querySelector("[data-pointer-readout]")?.textContent).toBe("x 175.0, y 665.0 px · 17.5, 66.5 mm");
    fireEvent.pointerLeave(canvas, { pointerId: 1 });
    expect(document.querySelector("[data-pointer-readout]")?.textContent).toBe("");
  });

  it("previews a key under the pointer as the phone shades it, hovered and held, and a click selects it", async () => {
    const { canvas } = await editor();
    const lsk = lskAt();
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1 });
    expect(canvas.querySelector("[data-preview]")).toHaveAttribute("data-preview", "hover");
    expect(canvas.querySelector("[data-preview]")).toHaveAttribute("data-preview-of", "key:0");
    fireEvent.pointerDown(canvas, { ...lsk, pointerId: 1, button: 0 });
    expect(canvas.querySelector("[data-preview]")).toHaveAttribute("data-preview", "held");
    fireEvent.pointerUp(canvas, { ...lsk, pointerId: 1, button: 0 });
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "key:0");
    expect(screen.getByRole("treeitem", { name: "lsk, placed" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("heading", { name: "Key lsk" })).toBeInTheDocument();
    // Escape lets it go
    canvas.focus();
    fireEvent.keyDown(canvas, { key: "Escape" });
    expect(canvas.querySelector("[data-selected]")).toBeNull();
    fireEvent.pointerLeave(canvas);
    expect(canvas.querySelector("[data-preview]")).toBeNull();
  });

  it("lets a hover's ring go when the document changes under it with no press: a key, Undo", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    const lsk = lskAt();
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1, buttons: 0 });
    expect(canvas.querySelector('[data-preview="hover"]')).not.toBeNull();
    // a nudge moves what the ring was round: the ring goes until the pointer moves again
    canvas.focus();
    await user.keyboard("{ArrowRight}");
    expect(canvas.querySelector('[data-preview="hover"]')).toBeNull();
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1, buttons: 0 });
    expect(canvas.querySelector('[data-preview="hover"]')).not.toBeNull();
    await user.keyboard("{Control>}z{/Control}");
    expect(canvas.querySelector('[data-preview="hover"]')).toBeNull();
  });

  it("takes a tool by its letter, pans with the hand and two fingers, and lets the tool go with Escape", async () => {
    const { user, canvas } = await editor();
    canvas.focus();
    await user.keyboard("h");
    expect(screen.getByRole("button", { name: "Hand" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.pointerDown(canvas, { clientX: 100, clientY: 100, pointerId: 1, button: 0, buttons: 1 });
    fireEvent.pointerMove(canvas, { clientX: 140, clientY: 100, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { clientX: 140, clientY: 100, pointerId: 1, button: 0 });
    // panned: no longer the fit, at the fit's zoom ((640 − 48) / 1280)
    expect(canvas).toHaveAttribute("data-zoom", "0.463");
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
    // two fingers spread twice as far apart: twice the zoom
    await user.keyboard("0");
    const finger = { pointerType: "touch", button: 0 };
    fireEvent.pointerDown(canvas, { ...finger, pointerId: 5, clientX: 400, clientY: 300 });
    fireEvent.pointerDown(canvas, { ...finger, pointerId: 6, clientX: 500, clientY: 300 });
    fireEvent.pointerMove(canvas, { ...finger, pointerId: 6, clientX: 600, clientY: 300 });
    fireEvent.pointerUp(canvas, { ...finger, pointerId: 6, clientX: 600, clientY: 300 });
    fireEvent.pointerUp(canvas, { ...finger, pointerId: 5, clientX: 400, clientY: 300 });
    expect(canvas).toHaveAttribute("data-zoom", "0.925");
    expect(canvas.querySelector("[data-selected]")).toBeNull();
    // the mirror by its letter: on as the package opened (its keys link), off
    expect(screen.getByRole("button", { name: "Mirror" })).toHaveAttribute("aria-pressed", "true");
    await user.keyboard("m");
    expect(screen.getByRole("button", { name: "Mirror" })).toHaveAttribute("aria-pressed", "false");
  });

  it("reaches each bar over the canvas at one stop of Tab, its controls by the arrows; the letters still act", async () => {
    const { user, canvas } = await editor();
    const tools = screen.getByRole("toolbar", { name: "Tools" });
    const bar = screen.getByRole("toolbar", { name: "Snap, mirror and view" });
    const stops = (t: HTMLElement) =>
      within(t)
        .getAllByRole("button")
        .filter((b) => b.tabIndex === 0);
    expect(stops(tools)).toHaveLength(1);
    expect(stops(bar)).toHaveLength(1);
    // the strip down its column, the bar along its row: Snap, its ▾, Mirror
    const [first, second] = within(tools).getAllByRole("button");
    first?.focus();
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(second);
    within(bar).getByRole("button", { name: "Snap" }).focus();
    await user.keyboard("{ArrowRight}{ArrowRight}");
    expect(document.activeElement).toBe(within(bar).getByRole("button", { name: "Mirror" }));
    // Mirror's options from the keyboard
    await user.keyboard("{ArrowRight}{Enter}");
    expect(await screen.findByRole("dialog", { name: "Mirror" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    // a tool's letter on the canvas
    canvas.focus();
    await user.keyboard("a");
    expect(within(tools).getByRole("button", { name: "Points" })).toHaveAttribute("aria-pressed", "true");
  });

  it("shows a package title's ' -- ' as a dash, and keeps it as typed in its field", async () => {
    const { user } = await editor();
    await user.click(screen.getByRole("treeitem", { name: /^Demo Phone, the skin/ }));
    const field = screen.getByLabelText("Title");
    await user.clear(field);
    await user.type(field, "Demo -- Phone");
    await user.tab();
    expect(screen.getByText("Demo — Phone", { selector: "[data-skin-title]" })).toBeInTheDocument();
    expect(screen.getByRole("treeitem", { name: /^Demo — Phone, the skin/ })).toBeInTheDocument();
    expect(screen.getByLabelText("Title")).toHaveValue("Demo -- Phone");
  });

  it("takes a field typed into as one step, undone and redone by the keys, and refuses what the field does not take", async () => {
    const { user, canvas } = await editor();
    const title = () => screen.getByText(/Demo Phone/, { selector: "[data-skin-title]" }).textContent;
    // the package selected in the structure: its details in the properties
    await user.click(screen.getByRole("treeitem", { name: /^Demo Phone, the skin/ }));
    const field = screen.getByLabelText("Title");
    await user.type(field, " silver");
    await user.tab();
    expect(title()).toBe("Demo Phone silver");
    expect(screen.getByRole("button", { name: "Undo" })).toHaveAttribute("aria-disabled", "false");
    canvas.focus();
    // the whole of what was typed is one step
    await user.keyboard("{Control>}z{/Control}");
    expect(title()).toBe("Demo Phone");
    await user.keyboard("{Control>}{Shift>}z{/Shift}{/Control}");
    expect(title()).toBe("Demo Phone silver");
    // a number its field does not take is said under it, and not taken
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    await user.clear(screen.getByLabelText("w"));
    await user.type(screen.getByLabelText("w"), "0{Enter}");
    expect(screen.getByText("Pixels above 0, e.g. 110.5.")).toBeInTheDocument();
    expect(screen.getByLabelText("w")).toHaveAttribute("aria-invalid", "true");
    // Escape: the value as it was
    await user.keyboard("{Escape}");
    expect(screen.getByLabelText("w")).toHaveValue("110");
  });

  it("reshapes a key by its typed numbers and nudges it by the arrows, each said, a run of nudges one step", async () => {
    const { user, canvas } = await editor();
    await mirrorOff(user);
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    const shape = () => canvas.querySelector('[data-selected^="key:"]')?.getAttribute("d");
    expect(shape()).toBe(cap(245, 935, 110, 75));
    const x = screen.getByLabelText("x");
    await user.clear(x);
    await user.type(x, "200");
    await user.tab();
    expect(shape()).toBe(cap(200, 935, 110, 75));
    // its width typed: stretched from its left side
    await user.clear(screen.getByLabelText("w"));
    await user.type(screen.getByLabelText("w"), "120{Enter}");
    expect(shape()).toBe(cap(200, 935, 120, 75));
    canvas.focus();
    await user.keyboard("{Control>}z{/Control}");
    expect(shape()).toBe(cap(200, 935, 110, 75));
    // the arrows, the canvas focused: a pixel right, ten down, each said
    canvas.focus();
    await user.keyboard("{ArrowRight}");
    expect(shape()).toBe(cap(201, 935, 110, 75));
    expect(screen.getByText("key 5 moved 1 pixel right")).toBeInTheDocument();
    await user.keyboard("{Shift>}{ArrowDown}{/Shift}");
    expect(shape()).toBe(cap(201, 945, 110, 75));
    expect(screen.getByText("key 5 moved 10 pixels down")).toBeInTheDocument();
    // a run of nudges within a second one step, undone at once; then the typed move
    await user.keyboard("{Control>}z{/Control}");
    expect(shape()).toBe(cap(200, 935, 110, 75));
    await user.keyboard("{Control>}z{/Control}");
    expect(shape()).toBe(cap(245, 935, 110, 75));
  });

  it("walks the shapes by Tab once one is selected, and moves on by Tab once Escape lets it go", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    canvas.focus();
    await user.tab();
    expect(canvas).toHaveFocus();
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "key:1");
    await user.keyboard("{Escape}");
    expect(canvas.querySelector("[data-selected]")).toBeNull();
    await user.tab();
    expect(canvas).not.toHaveFocus();
  });

  it("enters a shape's points by a double click: its marks drawn", async () => {
    const { canvas } = await editor();
    const lsk = lskAt();
    for (const detail of [1, 2]) {
      fireEvent.pointerDown(canvas, { ...lsk, pointerId: 1, button: 0, detail });
      fireEvent.pointerUp(canvas, { ...lsk, pointerId: 1, button: 0, detail });
    }
    const handles = canvas.querySelector('[data-handles="key:0"]');
    expect([...(handles?.querySelectorAll("[data-handle]") ?? [])].map((h) => h.getAttribute("data-handle"))).toEqual([
      "point:0",
      "point:1",
      "point:2",
      "point:3",
    ]);
  });

  it("counts a double tap of a finger 20 px apart, and not a mouse's double click as far apart", async () => {
    const { canvas } = await editor();
    // the display's screen, its middle: far from the handles round it once it is selected (a finger reaches 22 px)
    const [mx, my] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), [300, 428], NOMINAL);
    // each press at a time of its own (the event's `timeStamp`, which the canvas counts a second press by), not the
    // host's: a loaded host's render between two presses changes nothing
    const press = (kind: string, dx: number, at: number) => {
      const where = { clientX: mx + dx, clientY: my };
      for (const type of ["pointerdown", "pointerup"]) {
        const e = new PointerEvent(type, {
          ...where,
          pointerId: 1,
          pointerType: kind,
          button: 0,
          detail: 1,
          bubbles: true,
          cancelable: true,
        });
        Object.defineProperty(e, "timeStamp", { value: at });
        fireEvent(canvas, e);
      }
    };
    // a mouse: two clicks 20 px apart are two clicks (6 px at most for a double), however soon
    press("mouse", 0, 10_000);
    press("mouse", 20, 10_050);
    expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
    // a finger, 600 ms on: two taps 20 px apart are a double tap (24 px at most), the screen's points entered
    press("touch", 0, 10_650);
    press("touch", 20, 10_700);
    expect(screen.getByRole("button", { name: "Points" })).toHaveAttribute("aria-pressed", "true");
  });

  it("adds a point to a curved key by a double-click on its side, and Delete takes it out, the outline as it was", async () => {
    const { user, canvas } = await curvedEditor();
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    canvas.focus();
    await user.keyboard("a");
    const shape = () => canvas.querySelector('[data-selected="key:0"]')?.getAttribute("d");
    const points = () =>
      canvas.querySelectorAll(
        '[data-handles="key:0"] [data-handle^="point:"], [data-handles="key:0"] [data-handle^="round:"]',
      ).length;
    const was = shape();
    // lsk: four lines and four fillets, four rounded corners
    expect(points()).toBe(4);
    // its top side, (175, 640), clicked twice
    const [x, y] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), [175, 640], NOMINAL);
    for (const detail of [1, 2]) {
      fireEvent.pointerDown(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, detail });
      fireEvent.pointerUp(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, detail });
    }
    expect(points()).toBe(5);
    expect(shape()).not.toBe(was);
    // the point added selected: Delete takes it out, the outline as it was
    await user.keyboard("{Delete}");
    expect(points()).toBe(4);
    expect(shape()).toBe(was);
  });

  it("moves a curved key's rounded corner and saves it as a copy: its four radii as they were", async () => {
    const { h, user, canvas } = await curvedEditor();
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    canvas.focus();
    await user.keyboard("a");
    // lsk's top right corner, (230, 640), dragged 8 screen pixels right at the fit's zoom
    const [x, y] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), [230, 640], NOMINAL);
    fireEvent.pointerDown(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerMove(canvas, { clientX: x + 8, clientY: y, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { clientX: x + 8, clientY: y, pointerId: 1, button: 0 });
    await askCopy(user);
    const dialog = await screen.findByRole("dialog", { name: "Save a copy" });
    const sent = vi.spyOn(h.core, "skinSaveCopy");
    await user.click(within(dialog).getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const [, text] = sent.mock.calls[0] ?? [null, "{}"];
    const m = JSON.parse(text) as Skin5Package;
    const lsk = ringOfKey(m, "lsk") ?? [];
    expect(lsk.map((p) => (Array.isArray(p) ? p[2] : undefined))).toEqual([8, 8, 8, 8]);
    expect(leastX(lsk)).toBe(120);
    expect(Math.max(...lsk.map((p) => (Array.isArray(p) ? p[0] : p.at[0])))).toBeGreaterThan(230);
  });

  it("reshapes a key with the points tool: the key picked from the list, its corner dragged at the fit's zoom, one step undone and redone", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    canvas.focus();
    await user.keyboard("a");
    expect(screen.getByRole("button", { name: "Points" })).toHaveAttribute("aria-pressed", "true");
    expect(canvas.querySelectorAll('[data-handles="key:0"] [data-handle]')).toHaveLength(4);
    const shape = () => canvas.querySelector('[data-selected="key:0"]')?.getAttribute("d");
    expect(shape()).toBe(cap(120, 640, 110, 50));
    // the south-east corner, (230, 690), dragged 10 screen pixels right and down at the fit's zoom
    const [x, y] = toScreen(fitView([40, 60, 520, 1280], NOMINAL), [230, 690], NOMINAL);
    fireEvent.pointerDown(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerMove(canvas, { clientX: x + 10, clientY: y + 10, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { clientX: x + 10, clientY: y + 10, pointerId: 1, button: 0 });
    const reshaped = shape();
    expect(reshaped).not.toBe(cap(120, 640, 110, 50));
    // the corner out right and down (snapped where an edge is near), its radius and the other three kept
    const lsk = ringOfKey(JSON.parse(editorText() ?? "{}") as Skin5Package, "lsk") ?? [];
    const [nw, ne, se, sw] = lsk.map((p) => (Array.isArray(p) ? [...(p as readonly number[])] : []));
    expect([nw, ne, sw]).toEqual([
      [120, 640, 18],
      [230, 640, 18],
      [120, 690, 18],
    ]);
    expect(se?.[0]).toBeGreaterThan(240);
    expect(se?.[1]).toBeGreaterThan(700);
    expect(se?.[2]).toBe(18);
    // mirror mode on as the package opens: rsk, lsk's partner, changed with it and said with it
    expect(screen.getByText("key lsk and key rsk reshaped, set by hand")).toBeInTheDocument();
    // one step: undone, and made again
    await user.keyboard("{Control>}z{/Control}");
    expect(shape()).toBe(cap(120, 640, 110, 50));
    await user.keyboard("{Control>}{Shift>}z{/Shift}{/Control}");
    expect(shape()).toBe(reshaped);
  });

  it("sets the view's scale from two points and the millimetres asked", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("button", { name: "Scale" }));
    const fit = fitView([40, 60, 520, 1280], NOMINAL);
    for (const p of [
      [100, 200],
      [100, 400],
    ] as const) {
      const [x, y] = toScreen(fit, p, NOMINAL);
      fireEvent.pointerDown(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, detail: 1 });
      fireEvent.pointerUp(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0 });
    }
    const ask = await screen.findByRole("dialog", { name: "The view's scale" });
    const apart = Number(/The points are (\d+) px apart in the picture/.exec(ask.textContent)?.[1]);
    expect(apart).toBeGreaterThan(150);
    await user.type(within(ask).getByLabelText("Distance (mm)"), "25");
    await user.click(within(ask).getByRole("button", { name: "Set the scale" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "The view's scale" })).toBeNull();
    });
    // the pixels apart over 25 millimetres, to hundredths (the demo's views were drawn at 10 a millimetre)
    expect(screen.getByLabelText("Scale (pixels per mm)")).toHaveValue(String(Math.round((apart / 25) * 100) / 100));
    // measured once: the tool goes back to Select
    expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
  });

  it("Frame and Scale go back to Select: the frame dragged once, then a press selects again", async () => {
    const { user, canvas } = await editor();
    const frameTool = within(screen.getByRole("toolbar", { name: "Tools" })).getByRole("button", { name: "Frame" });
    await user.click(frameTool);
    expect(frameTool).toHaveAttribute("aria-pressed", "true");
    const fit = fitView([40, 60, 520, 1280], NOMINAL);
    const [ax, ay] = toScreen(fit, [50, 70], NOMINAL);
    const [bx, by] = toScreen(fit, [550, 1330], NOMINAL);
    fireEvent.pointerDown(canvas, { clientX: ax, clientY: ay, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerMove(canvas, { clientX: bx, clientY: by, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { clientX: bx, clientY: by, pointerId: 1, button: 0 });
    expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Undo" })).toHaveAttribute("aria-disabled", "false");
    // a press on a key now selects it, the frame as it was set
    const lsk = lskAt();
    fireEvent.pointerDown(canvas, { ...lsk, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerUp(canvas, { ...lsk, pointerId: 1, button: 0 });
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "key:0");
  });

  it("Space-drag pans right after a click on Mirror, the pointer over the canvas", async () => {
    const { user, canvas } = await editor();
    const mirror = screen.getByRole("button", { name: "Mirror" });
    // on as the package opened (its keys link): the click turns it off
    await user.click(mirror);
    expect(mirror).toHaveAttribute("aria-pressed", "false");
    expect(mirror).toHaveFocus();
    const lsk = lskAt();
    const shape = () => canvas.querySelector('[data-shape="key:0"]')?.getAttribute("d");
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1, buttons: 0 });
    await user.keyboard("[Space>]");
    fireEvent.pointerDown(canvas, { ...lsk, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    fireEvent.pointerMove(canvas, { ...lsk, clientX: lsk.clientX + 40, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { ...lsk, clientX: lsk.clientX + 40, pointerId: 1, button: 0 });
    await user.keyboard("[/Space]");
    // panned, the key where it was, the toggle not pressed by the Space
    expect(canvas.getAttribute("data-zoom")).not.toBe("fit");
    expect(shape()).toBe(cap(120, 640, 110, 50));
    expect(mirror).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByRole("button", { name: "Undo" })).toHaveAttribute("aria-disabled", "true");
  });

  it("zooms, fits and nudges by the keys wherever the focus is in the editor; Escape backs out one level", async () => {
    const { user, canvas } = await editor();
    const mirror = screen.getByRole("button", { name: "Mirror" });
    mirror.focus();
    await user.keyboard("+");
    expect(canvas.getAttribute("data-zoom")).not.toBe("fit");
    await user.keyboard("0");
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    // Shift+0: the picture's pixels 1:1; Shift+1: the frame fitted again
    await user.keyboard("{Shift>})");
    await user.keyboard("{/Shift}");
    expect(canvas).toHaveAttribute("data-zoom", "1.000");
    await user.keyboard("{Shift>}!{/Shift}");
    expect(canvas).toHaveAttribute("data-zoom", "fit");
    // the left soft key picked from the list; Shift+2 brings it into view from the list's row; the arrows are the row's
    // there (they walk the list), and nudge it once the canvas has the focus
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    await user.keyboard("{Shift>}@{/Shift}");
    expect(Number(canvas.getAttribute("data-zoom"))).toBeGreaterThan(1);
    const shape = () => canvas.querySelector('[data-selected="key:0"]')?.getAttribute("d");
    await user.keyboard("{ArrowRight}");
    expect(shape()).toBe(cap(120, 640, 110, 50));
    canvas.focus();
    await user.keyboard("{ArrowRight}");
    expect(shape()).toBe(cap(121, 640, 110, 50));
    // Escape: the nodes' tool back to Select, then the selection let go, each said
    await user.keyboard("a");
    expect(screen.getByRole("button", { name: "Points" })).toHaveAttribute("aria-pressed", "true");
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
    expect(canvas.querySelector("[data-selected]")).toHaveAttribute("data-selected", "key:0");
    await user.keyboard("{Escape}");
    expect(canvas.querySelector("[data-selected]")).toBeNull();
    expect(screen.getByText("Nothing selected")).toBeInTheDocument();
  });

  it("keeps Space a focused control's where the keyboard focused it, or where the pointer is off the canvas", async () => {
    const { user, canvas } = await editor();
    const mirror = screen.getByRole("button", { name: "Mirror" });
    const lsk = lskAt();
    // the pointer over the canvas, the Mirror switch focused by the keyboard: Space presses it
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1, buttons: 0 });
    mirror.focus();
    await user.keyboard(" ");
    expect(mirror).toHaveAttribute("aria-pressed", "false");
    // the pointer off the canvas, the canvas focused: Space pans nothing (the canvas's cursor never a hand)
    fireEvent.pointerLeave(canvas, { pointerId: 1 });
    canvas.focus();
    await user.keyboard("[Space>]");
    expect(canvas.className).not.toMatch(/cursor-grab/);
    await user.keyboard("[/Space]");
    // over it again: the hand
    fireEvent.pointerMove(canvas, { ...lsk, pointerId: 1, buttons: 0 });
    await user.keyboard("[Space>]");
    expect(canvas.className).toMatch(/cursor-grab/);
    await user.keyboard("[/Space]");
    expect(canvas.className).not.toMatch(/cursor-grab/);
  });

  it("arms a tool by its letter on any layout, never with Shift, and says what a letter with Ctrl would have done", async () => {
    const { user } = await editor();
    const pressed = (name: string) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
    // Shift+P: no tool (Shift with a letter is its other command, or nothing)
    await user.keyboard("{Shift>}P{/Shift}");
    expect(pressed("Select")).toBe("true");
    // a Cyrillic layout's з, on the P key: the Pen
    fireEvent.keyDown(document.body, { key: "з", code: "KeyP" });
    expect(pressed("Pen")).toBe("true");
    fireEvent.keyDown(document.body, { key: "м", code: "KeyV" });
    expect(pressed("Select")).toBe("true");
    // Ctrl+E: nothing armed, the browser's own search kept from it, and why said in the hint line and the live region
    const e = fireEvent.keyDown(document.body, { key: "e", code: "KeyE", ctrlKey: true });
    expect(e).toBe(false);
    expect(pressed("Select")).toBe("true");
    const words = /^Release (Ctrl|⌘) to use the Ellipse \(E\)$/;
    expect(document.querySelector("[data-skin-hint]")?.textContent).toMatch(words);
    expect(document.querySelector("[data-skin-hint]")).toHaveAttribute("data-refused");
    expect(screen.getByText(words, { selector: "[aria-live]" })).toBeInTheDocument();
    // Ctrl+Z is a command, never refused: with nothing to undo, said so in the live region, the hint line as it was
    fireEvent.keyDown(document.body, { key: "z", code: "KeyZ", ctrlKey: true });
    expect(document.querySelector("[data-skin-hint]")?.textContent).toMatch(words);
    expect(screen.getByText("Nothing to undo", { selector: "[aria-live]" })).toBeInTheDocument();
  });

  it("takes Ctrl+A from the browser: every shape of the view selected, said", async () => {
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    // from the list's row (the focus on it), and on the page
    const e = fireEvent.keyDown(screen.getByRole("treeitem", { name: "5, placed" }), {
      key: "a",
      code: "KeyA",
      ctrlKey: true,
    });
    expect(e).toBe(false);
    const shapes = canvas.querySelectorAll("[data-shape]").length;
    const selected = canvas.querySelectorAll("[data-selected]").length;
    // every shape but the frame
    expect(selected).toBe(shapes - 1);
    expect(screen.getByText(`${String(selected)} shapes selected`)).toBeInTheDocument();
  });

  it("hands the keys to the canvas from a pointer's press on a tool or on Place, says a row's selection, and keeps the hint two lines high", async () => {
    const { user, canvas } = await editor();
    // a row's selection said in the live region
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    expect(screen.getByText("key 5 selected", { selector: "[aria-live]" })).toBeInTheDocument();
    // the Pen pressed on the strip: the canvas has the keys; from the keyboard, the strip keeps them
    await user.click(screen.getByRole("button", { name: "Pen" }));
    expect(canvas).toHaveFocus();
    screen.getByRole("button", { name: "Select" }).focus();
    await user.keyboard("{Enter}");
    expect(screen.getByRole("button", { name: "Select" })).toHaveFocus();
    // Place pressed: the canvas has the keys
    await user.click(screen.getByRole("button", { name: "Place volup" }));
    expect(canvas).toHaveFocus();
    // the hint line: two lines' room whatever it says, its words cut at the second
    const line = document.querySelector("[data-skin-hint-line]");
    expect(line?.querySelector('[aria-hidden="true"]')?.querySelectorAll("br")).toHaveLength(1);
    expect(line?.querySelector("[data-skin-hint]")?.className).toMatch(/line-clamp-2/);
    // broken only between its pairs: each pair whole, the dot after it
    const hint = line?.querySelector("[data-skin-hint]");
    const pairs = [...(hint?.querySelectorAll(":scope > span") ?? [])];
    expect(pairs.length).toBe((hint?.textContent ?? "").split(" · ").length);
    expect(pairs.every((p) => p.className.includes("whitespace-nowrap"))).toBe(true);
    expect(pairs[0]?.textContent).toMatch(/ ·$/);
    // its first line and the bar's statuses on one baseline, the statuses punctuated alike (no full stop)
    const bar = document.querySelector("[data-skin-foot-bar]");
    expect(bar?.className).toMatch(/(^| )items-baseline( |$)/);
    expect(within(bar as HTMLElement).getByText("Fits AB-12")).toBeInTheDocument();
  });

  it("carries the marks a page's scenes read: the tool in hand, each shape's name, the steps Undo and Redo take", async () => {
    const { user, canvas } = await editor();
    // its bar gives way as the Skin editor page's does: the palette a field from 1024 px only, its crumb a title
    expect(document.querySelector("[data-top-bar] [data-palette-hint]")?.className).toContain("@5xl/page:w-56");
    expect(canvas).toHaveAttribute("data-tool", "select");
    await user.keyboard("a");
    expect(canvas).toHaveAttribute("data-tool", "points");
    await user.keyboard("u");
    expect(canvas).toHaveAttribute("data-tool", "box");
    await user.keyboard("v");
    // each outline named as the phone names it
    expect(canvas.querySelector('[data-name="5"]')).toHaveAttribute("data-shape");
    expect(canvas.querySelector('[data-name="lsk"]')).toHaveAttribute("data-shape", "key:0");
    expect(canvas.querySelector('[data-name="frame"]')).toHaveAttribute("data-shape", "frame:0");
    // Undo and Redo: the step each would take, empty where there is none
    const undo = screen.getByRole("button", { name: "Undo" });
    const redo = screen.getByRole("button", { name: "Redo" });
    expect(undo).toHaveAttribute("data-step", "");
    await keyAt(user, 200);
    await waitFor(() => {
      expect(undo.getAttribute("data-step")).not.toBe("");
    });
    const step = undo.getAttribute("data-step");
    await user.click(undo);
    expect(redo).toHaveAttribute("data-step", step);
    expect(undo).toHaveAttribute("data-step", "");
  });

  it("Ctrl+S saves an own package and opens Save a copy on a built-in", async () => {
    const { user } = await mineOpen();
    await keyAt(user, 130);
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    await user.keyboard("{Control>}s{/Control}");
    expect(await screen.findByText("Version 2", { selector: "[data-skin-version]" })).toBeInTheDocument();
    // a built-in one: the copy asked for, its title and id offered
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    await user.click(
      within(await screen.findByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Edit" }),
    );
    await screen.findByRole("application", { name: "Front of Demo Phone" });
    await user.keyboard("{Control>}s{/Control}");
    const dialog = await screen.findByRole("dialog", { name: "Save a copy" });
    expect(within(dialog).getByLabelText("Title")).toHaveValue("Demo Phone copy");
  });

  it("imports the view's outlines from an SVG drawing through the core, one step, and exports them as one", async () => {
    const { h, user } = await editor();
    const read = vi.spyOn(h.core, "skinImportSvg");
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    await user.click(await screen.findByRole("menuitem", { name: "Import outlines from SVG…" }));
    const dialog = await screen.findByRole("dialog", { name: "Import outlines from SVG" });
    // key 5 drawn as a rectangle at (250, 940), 100 × 70
    const svg =
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 1400">\n' +
      '  <rect id="key-5" x="250" y="940" width="100" height="70"/>\n</svg>\n';
    await user.upload(
      within(dialog).getByLabelText("SVG drawing"),
      new File([svg], "front.svg", { type: "image/svg+xml" }),
    );
    // the core asked with the view as it names it and the picture's size (the demo's drawing: its viewBox)
    expect(read).toHaveBeenCalledWith(expect.any(String), "grey/front", svg, [600, 1400]);
    expect(await within(dialog).findByRole("heading", { name: "Replaced (1)" })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Import" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Import outlines from SVG" })).toBeNull();
    });
    const key5 = () => document.querySelector('[data-shape="key:12"]')?.getAttribute("d");
    expect(key5()).toBe("M 250 940 L 350 940 L 350 1010 L 250 1010 Z");
    // an import is not the person's hand: key 5 is not set by hand
    expect(editorText()).not.toMatch(/"key": "5",\s+"pinned": true/);
    // one step, undone and redone, each said in the canvas's live region
    const live = () => document.querySelector("[data-skin-canvas] [aria-live]")?.textContent;
    expect(screen.getByRole("button", { name: /^Undo/ })).toHaveAttribute("aria-disabled", "false");
    await user.click(screen.getByRole("button", { name: /^Undo/ }));
    expect(key5()).toBe(cap(245, 935, 110, 75));
    expect(live()).toBe("Undone: import outlines from SVG");
    await user.click(screen.getByRole("button", { name: /^Redo/ }));
    expect(key5()).toBe("M 250 940 L 350 940 L 350 1010 L 250 1010 Z");
    expect(live()).toBe("Redone: import outlines from SVG");
    // the document's text as Save would write it: canonical, a newline at its end
    const text = editorText() ?? "";
    expect(text.startsWith('{\n  "schema": "ngfxe.skin/5",\n')).toBe(true);
    expect(text.endsWith("}\n")).toBe(true);
    await user.click(screen.getByRole("button", { name: /^Undo/ }));
    // exported: the core asked for the view's drawing, saved as a file
    const sent = vi.spyOn(h.core, "skinExportSvg");
    const saved = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:outlines");
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    await user.click(await screen.findByRole("menuitem", { name: "Export outlines as SVG…" }));
    await waitFor(() => {
      expect(saved).toHaveBeenCalledTimes(1);
    });
    expect(sent).toHaveBeenCalledWith(expect.any(String), "grey/front", [600, 1400]);
  });

  it("exports the outlines where a host's own save dialog says, and says the folder and the name", async () => {
    const { h, user } = await editor({ desktop: true });
    // the host's save dialog: the drawing put in the Downloads folder, then a second export cancelled
    const answers: (string | null)[] = [String.raw`C:\Users\me\Downloads\demo-phone-grey-front.svg`, null];
    const saveText = vi.fn((_name: string, _text: string) => Promise.resolve(answers.shift() ?? null));
    h.core.saveText = saveText;
    const download = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:outlines");
    // said in sight: a save's toast (the dialog has closed; nothing else shows where the file went)
    const said = () => h.store.getState().filesSaid?.text;
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    await user.click(await screen.findByRole("menuitem", { name: "Export outlines as SVG…" }));
    await waitFor(() => {
      expect(said()).toBe(String.raw`Saved to C:\Users\me\Downloads as demo-phone-grey-front.svg`);
    });
    // the drawing the core made, under the view's own name
    expect(saveText).toHaveBeenCalledWith("demo-phone-grey-front.svg", expect.stringContaining("<svg"));
    h.store.setState({ filesSaid: null });
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    await user.click(await screen.findByRole("menuitem", { name: "Export outlines as SVG…" }));
    await waitFor(() => {
      expect(saveText).toHaveBeenCalledTimes(2);
    });
    // cancelled: nothing said, and never the browser's download
    expect(said()).toBeUndefined();
    expect(download).not.toHaveBeenCalled();
  });

  it("runs a tool's machine: its pointer in the picture's pixels, its change a step, said when its gesture ends", async () => {
    // a machine standing in for the editing model's: a drag moves the selection by whole pixels, one step a drag
    type Drag = { from: readonly [number, number] | null };
    const drag: Tool<Drag> = {
      id: "select",
      words: "A drag moves the selection",
      start: () => ({ from: null }),
      pointer(state, e, ctx) {
        if (e.type === "down") return { state: { from: e.at } };
        if (state.from === null) return { state };
        const by = [Math.round(e.at[0] - state.from[0]), Math.round(e.at[1] - state.from[1])] as const;
        if (e.type === "up") return { state: { from: null }, close: true };
        return {
          state: { from: [state.from[0] + by[0], state.from[1] + by[1]] },
          doc: movedShapes(ctx.doc, ctx.selection.shapes, by),
          step: { label: "Move", group: "drag" },
        };
      },
      key: (state) => ({ state }),
    };
    MACHINES.select = drag;
    const { user, canvas } = await editor();
    await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
    const shape = () => canvas.querySelector('[data-selected^="key:"]')?.getAttribute("d");
    expect(shape()).toBe(cap(120, 640, 110, 50));
    // a drag of 10 screen pixels at the fit's zoom ((640 − 48) / 1280): about 22 picture pixels right
    const at = lskAt();
    fireEvent.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1 });
    fireEvent.pointerMove(canvas, { ...at, clientX: at.clientX + 5, pointerId: 1, buttons: 1 });
    fireEvent.pointerMove(canvas, { ...at, clientX: at.clientX + 10, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(canvas, { ...at, clientX: at.clientX + 10, pointerId: 1, button: 0 });
    expect(shape()).toBe(cap(142, 640, 110, 50));
    expect(screen.getByText("key lsk moved 22 pixels right, set by hand")).toBeInTheDocument();
    // the drag one step
    canvas.focus();
    await user.keyboard("{Control>}z{/Control}");
    expect(shape()).toBe(cap(120, 640, 110, 50));
  });

  it("shows the skin read-only on a phone's window, 390 px wide", async () => {
    windowOf(390, 844, "finger");
    await editor();
    // the canvas first, the checklist under it in a little less than half the room, no filter over its rows
    expect(document.querySelector("[data-skin-checklist]")?.closest(".grid")?.className).toMatch(/minmax\(0,45fr\)/);
    expect(screen.queryByRole("searchbox", { name: "Filter the rows" })).toBeNull();
    expect(screen.getByText("Editing needs a larger window.")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Properties" })).toBeNull();
    expect(screen.getByRole("tree", { name: "Grey · Front" })).toBeInTheDocument();
    expect(screen.getByText("Read-only")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    expect(screen.queryByRole("toolbar", { name: "Snap, mirror and view" })).toBeNull();
    // the row has no room for the version, and nothing is edited here
    expect(document.querySelector("[data-skin-version]")).toBeNull();
  });

  it("is read-only on the app's phone-shaped window: under 640 px wide, or under 500 px tall under a finger", () => {
    const shaped = (width: number, height: number, pointer: "mouse" | "finger") =>
      phoneShaped(
        readLayout({
          matchMedia: (q: string) => ({ matches: mediaOf(width, height, pointer)(q) === true }) as MediaQueryList,
        }),
      );
    // a phone's, upright under either pointer, turned on its side under a finger
    expect(shaped(390, 844, "finger")).toBe(true);
    expect(shaped(390, 844, "mouse")).toBe(true);
    expect(shaped(639, 1024, "mouse")).toBe(true);
    expect(shaped(844, 390, "finger")).toBe(true);
    // a laptop's short window, under a mouse or a finger (a touch laptop): 768 px less the taskbar and the browser's
    // bars, or 1080 at 150 %; and a short window under a mouse alone
    for (const height of [650, 600, 590]) {
      expect(shaped(1366, height, "mouse")).toBe(false);
      expect(shaped(1366, height, "finger")).toBe(false);
    }
    expect(shaped(1280, 590, "mouse")).toBe(false);
    expect(shaped(844, 390, "mouse")).toBe(false);
    // a tablet's and a laptop's
    expect(shaped(820, 1180, "finger")).toBe(false);
    expect(shaped(1024, 768, "mouse")).toBe(false);
  });

  it("shows the skin read-only on a phone turned on its side, a window of 844 by 390 under a finger", async () => {
    windowOf(844, 390, "finger");
    await editor();
    expect(document.querySelector("[data-read-only]")).not.toBeNull();
    expect(screen.getByText("Editing needs a larger window.")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Properties" })).toBeNull();
    expect(screen.getByText("Read-only")).toBeInTheDocument();
    expect(screen.queryByRole("toolbar", { name: "Snap, mirror and view" })).toBeNull();
    // the select tool and the hand alone, no nodes, no mirror
    expect(screen.queryByRole("button", { name: "Points" })).toBeNull();
    expect(screen.getByRole("button", { name: "Select" })).toBeInTheDocument();
    // its width used: the view's rows beside the canvas, the top row one line, the canvas the height between them
    const aside = document.querySelector<HTMLElement>("[data-read-only] aside");
    expect(aside?.className).toMatch(/(^| )border-l( |$)/);
    expect(aside?.parentElement?.className).toMatch(/grid-cols-\[minmax\(0,55fr\)_minmax\(0,45fr\)\]/);
    expect(document.querySelector("[data-skin-top-row]")?.className).not.toMatch(/@max-\[56rem\]/);
  });

  for (const pointer of ["mouse", "finger"] as const)
    it(`edits on a laptop's short window, 1366 by 650, under ${pointer === "mouse" ? "a mouse" : "a finger (a touch laptop)"}`, async () => {
      windowOf(1366, 650, pointer);
      await editor();
      expect(document.querySelector("[data-read-only]")).toBeNull();
      expect(screen.queryByText("Read-only")).toBeNull();
      expect(screen.getByRole("heading", { name: "Properties" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Points" })).toBeInTheDocument();
    });

  it("opens its menus as a finger's action sheets, and shows no tool's letter under a finger", async () => {
    // a tablet held upright: under a finger on a window under 1024 px a menu is a sheet (from 1024 px the kit's
    // dropdown with a finger's rows)
    windowOf(820, 1180, "finger");
    const { user } = await editor();
    for (const name of ["More for this skin", "Look: Grey", "View: Front", "What snaps", "View", "More for 5"]) {
      await user.click(screen.getByRole("button", { name }));
      const menu = await screen.findByRole("menu");
      expect(menu.closest('[data-slot="menu-sheet"]'), name).not.toBeNull();
      await user.click(screen.getByRole("button", { name: "Cancel" }));
      await waitFor(() => {
        expect(screen.queryByRole("menu")).toBeNull();
      });
    }
    expect(document.querySelector("[data-tool-letter]")).toBeNull();
  });

  it("offers a finger the latches for the keys it cannot hold, and steps from point to point", async () => {
    windowOf(1024, 1366, "finger");
    const { user, canvas } = await editor();
    // the hint as a finger does it: a tap, the latches, the fingers' pan and pinch
    expect(document.querySelector("[data-skin-hint]")?.textContent).toBe(
      "Select: tap to select, drag to move · Constrain + tap: add or remove · two fingers: pan · pinch: zoom",
    );
    // the latches and the steps at the canvas's foot, beside the placing chip: the bar beside the strip one row
    const bar = document.querySelector<HTMLElement>("[data-touch-latches]");
    if (bar === null) throw new Error("no latches at the canvas's foot");
    expect(bar.closest("[data-canvas-foot]")).not.toBeNull();
    const noSnap = within(bar).getByRole("button", { name: "No snap" });
    const constrain = within(bar).getByRole("button", { name: "Constrain" });
    expect(noSnap).toHaveAttribute("aria-pressed", "false");
    // every control a finger's size, 44 px each way at least: the clusters' parts by their hit area (the kit's), the
    // others by their size: a row, its ⋯, Undo and Redo, a tool, the breadcrumb
    const target = /(^| )min-h-target( |$)/;
    for (const name of ["No snap", "Constrain", "Previous point", "Next point"])
      expect(within(bar).getByRole("button", { name })).toHaveAttribute("data-slot", "cluster-button");
    const top = screen.getByRole("toolbar", { name: "Snap, mirror and view" });
    for (const name of ["Snap", "Mirror", "View"])
      expect(within(top).getByRole("button", { name })).toHaveAttribute("data-slot", "cluster-button");
    expect(screen.getByRole("button", { name: "Zoom in" })).toHaveAttribute("data-slot", "cluster-button");
    for (const name of ["Undo", "Redo", "Select", "View: Front", "Look: Grey"])
      expect(screen.getByRole("button", { name }).className).toMatch(target);
    // a row's ⋯ the small control's size, its hit area the rest of a finger's 44 px (the kit's button)
    expect(screen.getByRole("button", { name: "More for 5" })).toHaveAttribute("data-size", "icon-xs");
    // a row of the structure a finger's height, the package part a third and a bit of the panel at most (a share, no
    // fixed height: a tall window shows its rows whole) so that the view part keeps its rows in sight
    expect(screen.getByRole("treeitem", { name: "5, placed" }).firstElementChild?.className).toMatch(target);
    expect(document.querySelector("[data-skin-package-part]")?.className).toMatch(/(^| )max-h-1\/3( |$)/);
    // a row's name on two lines under a finger, then cut
    expect(screen.getByRole("treeitem", { name: "5, placed" }).querySelector(".line-clamp-2")).not.toBeNull();
    // each a switch, on until pressed again (what each does to a drag: the canvas's tests)
    await user.click(constrain);
    expect(constrain).toHaveAttribute("aria-pressed", "true");
    await user.click(noSnap);
    expect(noSnap).toHaveAttribute("aria-pressed", "true");
    await user.click(noSnap);
    expect(noSnap).toHaveAttribute("aria-pressed", "false");
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    // the steps from point to point: the nodes of the shape selected walked as Tab walks them
    await user.keyboard("a");
    await user.click(within(bar).getByRole("button", { name: "Next point" }));
    expect(canvas.querySelector('[data-handles^="key:"] [data-on]')).not.toBeNull();
    const first = canvas.querySelector('[data-handles^="key:"] [data-on]')?.getAttribute("data-handle");
    await user.click(within(bar).getByRole("button", { name: "Next point" }));
    expect(canvas.querySelector('[data-handles^="key:"] [data-on]')?.getAttribute("data-handle")).not.toBe(first);
    await user.click(within(bar).getByRole("button", { name: "Previous point" }));
    expect(canvas.querySelector('[data-handles^="key:"] [data-on]')?.getAttribute("data-handle")).toBe(first);
  });

  it("stands both panels beside the canvas wherever it keeps 480 px; where not, the properties show over it with the structure on its rail, and the structure takes its column back", async () => {
    // laid out: both open at 1440, 1180 and 1024; at 820 the checklist, the properties on their rail (or the properties
    // where the checklist is folded); at 600 both on their rails
    const both = { left: true, right: true };
    for (const w of [1440, 1180, 1024]) expect(panelsLaidOut(w, both)).toEqual({ left: "column", right: "column" });
    expect(panelsLaidOut(820, both)).toEqual({ left: "column", right: "rail" });
    expect(panelsLaidOut(820, { left: false, right: true })).toEqual({ left: "rail", right: "column" });
    expect(panelsLaidOut(600, both)).toEqual({ left: "rail", right: "rail" });
    // the editor laid out 820 px wide
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.hasAttribute("data-skin-editing") ? 820 : 0;
      },
    });
    try {
      const { h, user } = await editor();
      expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "one");
      expect(screen.getByRole("tree", { name: "Grey · Front" })).toBeInTheDocument();
      // a rail's top edge drawn where it meets the top row
      expect(document.querySelector('[data-rail="right"]')?.className).toMatch(/(^| )border-t( |$)/);
      // the properties from their rail: over the canvas, with their own Close, the structure on its rail while they
      // stand there, so that the canvas is not left a strip between them
      const viewList = () => document.querySelector<HTMLElement>('[data-skin-checklist] [role="tree"]');
      const list = viewList();
      if (list === null) throw new Error("no view list");
      list.scrollTop = 120;
      const showProps = screen.getByRole("button", { name: "Show the properties" });
      await user.click(showProps);
      expect(showProps).toHaveAttribute("aria-expanded", "true");
      expect(document.querySelector('[data-panel-over="right"]')).not.toBeNull();
      expect(document.querySelector('[data-panel="left"]')).toBeNull();
      expect(document.querySelector('[data-rail="left"]')).not.toBeNull();
      // the focus in the panel opened, so the keys go on there (on the panel itself: no tooltip of its Close shown at
      // once); Escape closes it, the focus back on its rail's button
      expect(document.querySelector('[data-panel-over="right"]')?.contains(document.activeElement)).toBe(true);
      expect(screen.queryByRole("tooltip")).toBeNull();
      await user.keyboard("{Escape}");
      expect(document.querySelector('[data-panel-over="right"]')).toBeNull();
      expect(showProps).toHaveFocus();
      // closed: the structure back in its column, its view list where it stood
      expect(screen.getByRole("tree", { name: "Grey · Front" })).toBeInTheDocument();
      expect(viewList()?.scrollTop).toBe(120);
      // Escape on its rail's button closes it too
      await user.click(showProps);
      act(() => {
        showProps.focus();
      });
      await user.keyboard("{Escape}");
      expect(document.querySelector('[data-panel-over="right"]')).toBeNull();
      await user.click(showProps);
      await user.click(screen.getByRole("button", { name: "Close the properties" }));
      expect(document.querySelector('[data-panel-over="right"]')).toBeNull();
      // the structure shown from its rail while the properties stand over the canvas: its column back, theirs closed
      await user.click(showProps);
      await user.click(screen.getByRole("button", { name: "Show the structure" }));
      expect(document.querySelector('[data-panel="left"]')).not.toBeNull();
      expect(document.querySelector('[data-panel-over="right"]')).toBeNull();
      // the checklist folded (kept): the properties stand in their column in its room
      viewList()?.scrollTo({ top: 120 });
      await user.click(screen.getByRole("button", { name: "Fold the structure" }));
      expect(h.deps.prefs.get("ngfxe.skin-editor.checklist")).toBe("folded");
      expect(document.querySelector('[data-panel="right"]')).not.toBeNull();
      // folded by a pointer: the focus left be, no tooltip
      expect(screen.getByRole("button", { name: "Show the structure" })).not.toHaveFocus();
      expect(screen.queryByRole("tooltip")).toBeNull();
      // the structure shown from its rail: its column back, the structure first, and the properties on their rail, said
      await user.click(screen.getByRole("button", { name: "Show the structure" }));
      expect(document.querySelector('[data-panel="left"]')).not.toBeNull();
      expect(document.querySelector('[data-panel-over="left"]')).toBeNull();
      expect(document.querySelector('[data-rail="right"]')).not.toBeNull();
      expect(h.deps.prefs.get("ngfxe.skin-editor.checklist")).toBe("open");
      expect(document.querySelector("[data-skin-canvas] [aria-live]")).toHaveTextContent(
        "Structure shown; properties on their rail",
      );
      // folded and shown again by hand: its lists start at their top; shown by a pointer, the focus left be
      expect(viewList()?.scrollTop).toBe(0);
      expect(screen.getByRole("button", { name: "Fold the structure" })).not.toHaveFocus();
      expect(screen.queryByRole("tooltip")).toBeNull();
      // from the keyboard: folded, the focus on Show the structure in its place; shown, on Fold the structure
      act(() => {
        screen.getByRole("button", { name: "Fold the structure" }).focus();
      });
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(screen.getByRole("button", { name: "Show the structure" })).toHaveFocus();
      });
      await user.keyboard("{Enter}");
      await waitFor(() => {
        expect(screen.getByRole("button", { name: "Fold the structure" })).toHaveFocus();
      });
    } finally {
      if (width !== undefined) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    }
  });

  it("shows the structure over the canvas where it cannot stand even alone, and closes it by Escape or a row pressed", async () => {
    // the editor laid out 700 px wide: the structure's column and the properties' rail leave the canvas under 480 px
    expect(panelsLaidOut(700, { left: true, right: true })).toEqual({ left: "rail", right: "rail" });
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.hasAttribute("data-skin-editing") ? 700 : 0;
      },
    });
    try {
      const { user } = await editor();
      expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "folded");
      // from its rail: over the canvas, the focus in it; Escape closes it
      const show = screen.getByRole("button", { name: "Show the structure" });
      await user.click(show);
      const over = () => document.querySelector<HTMLElement>('[data-panel-over="left"]');
      const panel = over();
      if (panel === null) throw new Error("no structure over the canvas");
      expect(panel.contains(document.activeElement)).toBe(true);
      within(panel).getByRole("treeitem", { name: "5, placed" }).focus();
      await user.keyboard("{Escape}");
      expect(over()).toBeNull();
      expect(show).toHaveFocus();
      // a row pressed in it: selected, and it closes again
      await user.click(show);
      const opened = over();
      if (opened === null) throw new Error("no structure from its rail");
      await user.click(within(opened).getByRole("treeitem", { name: "5, placed" }));
      expect(over()).toBeNull();
      expect(show).toHaveAttribute("aria-expanded", "false");
    } finally {
      if (width !== undefined) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    }
  });

  it("resizes each panel and the structure's skin part by a splitter, keeps the size, and puts the editor's own back on a double-click", async () => {
    // the editor laid out 1440 px wide, the structure 600 px tall and its skin part 150
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    const height = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientHeight");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.hasAttribute("data-skin-editing") ? 1440 : 0;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return this.hasAttribute("data-skin-structure") ? 600 : this.hasAttribute("data-skin-package-part") ? 150 : 0;
      },
    });
    try {
      const { h, user } = await editor();
      const panel = (side: "left" | "right") => document.querySelector<HTMLElement>(`[data-panel="${side}"]`);
      const structure = screen.getByRole("separator", { name: "Resize the structure" });
      const props = screen.getByRole("separator", { name: "Resize the properties" });
      // the editor's own widths at 1440; each splitter's most leaves the canvas its 480 px beside the other column
      expect(structure).toHaveAttribute("aria-orientation", "vertical");
      expect(structure).toHaveAttribute("aria-valuenow", "288");
      expect(structure).toHaveAttribute("aria-valuemin", "200");
      expect(structure).toHaveAttribute("aria-valuemax", "512");
      expect(props).toHaveAttribute("aria-valuenow", "304");
      // the keys: a step, then the most; kept in this browser
      act(() => {
        structure.focus();
      });
      await user.keyboard("{ArrowRight}");
      expect(panel("left")?.style.width).toBe("304px");
      expect(h.deps.prefs.get("ngfxe.skin-editor.structure-width")).toBe("304");
      await user.keyboard("{End}");
      expect(panel("left")?.style.width).toBe("512px");
      expect(props).toHaveAttribute("aria-valuemax", String(1440 - 480 - 512));
      // the arrows moved the splitter alone: nothing selected on the canvas moved
      expect(screen.getByRole("button", { name: /^Undo/ })).toHaveAttribute("aria-disabled", "true");
      // dragged: the properties widen as their splitter moves left, held to their most
      fireEvent.pointerDown(props, { pointerId: 1, button: 0, clientX: 1100, clientY: 300 });
      fireEvent.pointerMove(props, { pointerId: 1, clientX: 1060, clientY: 300 });
      expect(panel("right")?.style.width).toBe("344px");
      fireEvent.pointerMove(props, { pointerId: 1, clientX: 700, clientY: 300 });
      fireEvent.pointerUp(props, { pointerId: 1, clientX: 700, clientY: 300 });
      expect(panel("right")?.style.width).toBe(`${String(1440 - 480 - 512)}px`);
      expect(h.deps.prefs.get("ngfxe.skin-editor.properties-width")).toBe(String(1440 - 480 - 512));
      // a double-click: the editor's own width again, nothing kept
      fireEvent.doubleClick(structure);
      expect(panel("left")?.style.width).toBe("288px");
      expect(h.deps.prefs.get("ngfxe.skin-editor.structure-width")).toBe("");
      // the skin part's height: its least, and what leaves the view part its least
      const part = screen.getByRole("separator", { name: "Resize the skin part" });
      const skin = () => document.querySelector<HTMLElement>("[data-skin-package-part]");
      expect(part).toHaveAttribute("aria-orientation", "horizontal");
      expect(part).toHaveAttribute("aria-valuenow", "150");
      expect(part).toHaveAttribute("aria-valuemin", "64");
      expect(part).toHaveAttribute("aria-valuemax", "440");
      act(() => {
        part.focus();
      });
      await user.keyboard("{ArrowDown}");
      expect(skin()?.style.height).toBe("166px");
      expect(h.deps.prefs.get("ngfxe.skin-editor.skin-part-height")).toBe("166");
      await user.keyboard("{Home}");
      expect(skin()?.style.height).toBe("64px");
      fireEvent.doubleClick(part);
      expect(skin()?.style.height).toBe("");
      expect(h.deps.prefs.get("ngfxe.skin-editor.skin-part-height")).toBe("");
    } finally {
      if (width !== undefined) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
      if (height !== undefined) Object.defineProperty(HTMLElement.prototype, "clientHeight", height);
    }
  });

  it("shows the structure's splitter in its column beside the properties on their rail, and none over the canvas", async () => {
    // 820 px: the structure in its column, the properties on their rail
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.hasAttribute("data-skin-editing") ? 820 : 0;
      },
    });
    try {
      const { user } = await editor();
      expect(screen.getByRole("separator", { name: "Resize the structure" })).toBeInTheDocument();
      expect(screen.queryByRole("separator", { name: "Resize the properties" })).toBeNull();
      // the properties over the canvas: the structure on its rail, no splitter anywhere
      await user.click(screen.getByRole("button", { name: "Show the properties" }));
      expect(document.querySelector('[data-panel-over="right"]')).not.toBeNull();
      expect(screen.queryAllByRole("separator", { name: /^Resize/ })).toEqual([]);
    } finally {
      if (width !== undefined) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    }
  });

  it("shows no splitter where both panels are on their rails, nor in the structure over the canvas", async () => {
    // 700 px: both on their rails
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.hasAttribute("data-skin-editing") ? 700 : 0;
      },
    });
    try {
      const { user } = await editor();
      expect(screen.queryAllByRole("separator", { name: /^Resize/ })).toEqual([]);
      // the structure over the canvas: neither its splitter nor its skin part's
      await user.click(screen.getByRole("button", { name: "Show the structure" }));
      expect(document.querySelector('[data-panel-over="left"]')).not.toBeNull();
      expect(screen.queryAllByRole("separator", { name: /^Resize/ })).toEqual([]);
      // its skin part drawn apart by its own line there
      expect(document.querySelector("[data-skin-package-part]")?.className).toMatch(/(^| )border-b( |$)/);
    } finally {
      if (width !== undefined) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    }
  });

  it("folds each panel by its own button, both by Ctrl+\\, and keeps what the person left", async () => {
    const { h, user } = await editor();
    expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "open");
    await user.click(screen.getByRole("button", { name: "Fold the properties" }));
    expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "one");
    expect(h.deps.prefs.get("ngfxe.skin-editor.properties")).toBe("folded");
    // opened again: as it was left
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    await user.click(
      within(await screen.findByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Edit" }),
    );
    await screen.findByRole("application", { name: "Front of Demo Phone" });
    expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "one");
    expect(document.querySelector('[data-rail="right"]')).not.toBeNull();
    // Ctrl+\: both folded, then both back in their columns
    fireEvent.keyDown(document.body, { key: "\\", code: "Backslash", ctrlKey: true });
    expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "folded");
    fireEvent.keyDown(document.body, { key: "\\", code: "Backslash", ctrlKey: true });
    expect(document.querySelector("[data-panels]")).toHaveAttribute("data-panels", "open");
    expect(screen.getByRole("tree", { name: "Grey · Front" })).toBeInTheDocument();
  });

  it("shows its keys and its marks' legend by ?, and turns the single-key shortcuts off by its switch", async () => {
    const { user, canvas } = await editor();
    try {
      await user.keyboard("?");
      const sheet = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
      expect(within(sheet).getByRole("region", { name: "Tools" })).toHaveTextContent("Pen");
      expect(within(sheet).getByRole("region", { name: "Tools" })).toHaveTextContent("Reshape");
      expect(within(sheet).getByRole("region", { name: "Placing" })).toHaveTextContent("Skip the row being placed");
      expect(within(sheet).getByRole("region", { name: "Points" })).toHaveTextContent("Shift+L");
      expect(within(sheet).getByRole("region", { name: "Edit" })).toHaveTextContent("Ctrl+C · Ctrl+X · Ctrl+V");
      expect(within(sheet).getByRole("region", { name: "Structure" })).toHaveTextContent("Alt+Up · Alt+Down");
      expect(within(sheet).getByRole("region", { name: "The marks" })).toHaveTextContent(
        "a handle that shapes a curve",
      );
      // the single-key shortcuts off: a letter, ? and a digit do nothing; Ctrl's keys and the named keys still act
      await user.click(within(sheet).getByRole("switch", { name: "Single-key shortcuts" }));
      await user.keyboard("{Escape}");
      await waitFor(() => {
        expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).toBeNull();
      });
      await user.keyboard("p");
      expect(screen.getByRole("button", { name: "Select" })).toHaveAttribute("aria-pressed", "true");
      await user.keyboard("?");
      expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).toBeNull();
      canvas.focus();
      await user.keyboard("+");
      expect(canvas).toHaveAttribute("data-zoom", "fit");
      await user.click(screen.getByRole("treeitem", { name: "lsk, placed" }));
      canvas.focus();
      await user.keyboard("{ArrowRight}");
      expect(canvas.querySelector('[data-selected="key:0"]')?.getAttribute("d")).toBe(cap(121, 640, 110, 50));
      // the sheet from the top row's menu all the same
      await user.click(screen.getByRole("button", { name: "More for this skin" }));
      await user.click(await screen.findByRole("menuitem", { name: "Keyboard shortcuts…" }));
      const again = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
      expect(within(again).getByRole("switch", { name: "Single-key shortcuts" })).toHaveAttribute(
        "aria-checked",
        "false",
      );
    } finally {
      shortcutsOn.setState({ single: true, open: false });
    }
  });

  it("goes back to Skins from its way back", async () => {
    const { h, user } = await editor();
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    await screen.findByRole("article", { name: "Demo Phone" });
    expect(h.store.getState()).toMatchObject({ route: "skins", editing: null });
  });

  it("opens a person's own package from its card's Edit, as the core reads it", async () => {
    const { h, user } = await library();
    const card = screen.getByRole("article", { name: "Demo Phone" });
    await user.click(within(card).getByRole("button", { name: "Duplicate…" }));
    const dialog = await screen.findByRole("dialog", { name: "Duplicate skin" });
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    const mine = await screen.findByRole("article", { name: "Demo Phone copy" });
    await user.click(within(mine).getByRole("button", { name: "Edit" }));
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    expect(h.store.getState().editing).toEqual({ package: "demo-phone-copy", door: "library" });
    expect(screen.getByText("Demo Phone copy", { selector: "[data-skin-title]" })).toBeInTheDocument();
  });

  it("saves a person's own package in place: off until it changes, then a version up, its mark cleared, off naming an error", async () => {
    const { h, user } = await mineOpen();
    expect(saveButton()).toHaveAttribute("aria-disabled", "true");
    expect(saveButton()).toHaveAccessibleDescription(SAVE_NOTHING);
    expect(screen.getByText("Version 1", { selector: "[data-skin-version]" })).toBeInTheDocument();
    // a key moved within the frame: changed, Save on
    await keyAt(user, 130);
    expect(await screen.findByText("Unsaved changes", { selector: "[data-skin-unsaved]" })).toBeInTheDocument();
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    const sent = vi.spyOn(h.core, "skinSave");
    await user.click(saveButton());
    // saved a version up: the version shown, the mark gone, the foot saying it, nothing to save
    expect(await screen.findByText("Version 2", { selector: "[data-skin-version]" })).toBeInTheDocument();
    expect(document.querySelector("[data-skin-unsaved]")).toBeNull();
    expect(screen.getByText("Saved: version 2.", { selector: "[data-skin-foot]" })).toBeInTheDocument();
    expect(saveButton()).toHaveAccessibleDescription(SAVE_NOTHING);
    // what was sent: the package's id, the version it was opened at, the key where it was moved
    expect(sent).toHaveBeenCalledTimes(1);
    const [id, text] = sent.mock.calls[0] ?? ["", "{}"];
    expect(id).toBe("demo-phone-copy");
    const m = JSON.parse(text) as Skin5Package;
    expect([m.id, m.version]).toEqual(["demo-phone-copy", 1]);
    expect(key5x(m)).toBe(130);
    // the key moved past the frame: off, the first error named
    await keyAt(user, 470);
    await screen.findByRole("button", { name: "1 to fix" });
    expect(saveButton()).toHaveAttribute("aria-disabled", "true");
    expect(saveButton()).toHaveAccessibleDescription(
      "Fix this first: look grey, view front: the key 5 leaves the frame; kept as a draft meanwhile",
    );
    // undone: the package as saved, nothing to save
    await user.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => {
      expect(saveButton()).toHaveAccessibleDescription(SAVE_NOTHING);
    });
  });

  it("saves a replaced picture with its bytes, once: the next save brings only what came after", async () => {
    const { h, user } = await mineOpen();
    await user.click(screen.getByRole("button", { name: "Replace picture…" }));
    const dialog = await screen.findByRole("dialog", { name: /^Replace/ });
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="600" height="1400" viewBox="0 0 600 1400"></svg>';
    await user.upload(
      within(dialog).getByLabelText("Picture"),
      new File([svg], "drawn.svg", { type: "image/svg+xml" }),
    );
    await within(dialog).findByRole("status");
    await user.type(within(dialog).getByLabelText("Credit"), "Me, 2026");
    await user.click(within(dialog).getByRole("button", { name: "Replace" }));
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    const sent = vi.spyOn(h.core, "skinSave");
    await user.click(saveButton());
    expect(await screen.findByText("Version 2", { selector: "[data-skin-version]" })).toBeInTheDocument();
    // the new picture by the name the view gives it, its bytes with it; no copy
    const [, text, more] = sent.mock.calls[0] ?? ["", "{}", undefined];
    const file = frontOf(JSON.parse(text) as Skin5Package)?.picture.file;
    expect(file).toMatch(/\.svg$/);
    expect(more?.files?.map((f) => f.name)).toEqual([file]);
    expect(await more?.files?.[0]?.file.text()).toBe(svg);
    expect(more?.copies).toEqual([]);
    // the package holds it now: a key moved and saved again brings nothing
    await keyAt(user, 130);
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    await user.click(saveButton());
    expect(await screen.findByText("Version 3", { selector: "[data-skin-version]" })).toBeInTheDocument();
    expect(sent.mock.calls[1]?.[2]).toEqual({ files: [], copies: [] });
  });

  it("says a save the core refuses in its words, the change kept to save again", async () => {
    const { h, user } = await mineOpen();
    const words = "`demo-phone-copy` was saved as version 2 since this one, version 1, was opened: open it again";
    vi.spyOn(h.core, "skinSave").mockRejectedValue(new Error(words));
    await keyAt(user, 130);
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    await user.click(saveButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(`Not saved: ${words}`);
    expect(changedMark()).toMatch(/^(Unsaved changes|Draft kept)$/);
    expect(screen.getByText("Version 1", { selector: "[data-skin-version]" })).toBeInTheDocument();
    expect(saveButton()).toHaveAttribute("aria-disabled", "false");
  });

  it("saves a built-in package as a copy of the person's own, the core's refusal said, and goes on with the copy", async () => {
    const { h, user } = await editor();
    await screen.findByRole("button", { name: "All checks pass" });
    await keyAt(user, 130);
    await askCopy(user);
    const dialog = await screen.findByRole("dialog", { name: "Save a copy" });
    // its title and id offered, as Duplicate offers them
    expect(within(dialog).getByLabelText("Title")).toHaveValue("Demo Phone copy");
    const id = within(dialog).getByLabelText("Id");
    expect(id).toHaveValue("demo-phone-copy");
    // the id it is copied from: refused in the core's words as the id's own error (the id in the code's face), the
    // dialog kept
    await user.clear(id);
    await user.type(id, "demo-phone");
    const sent = vi.spyOn(h.core, "skinSaveCopy");
    await user.click(within(dialog).getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(id).toHaveAttribute("aria-invalid", "true");
    });
    const error = dialog.querySelector('[data-slot="form-field-error"]');
    expect(error).toHaveTextContent("demo-phone is the skin it is copied from: a copy needs an id of its own");
    expect(error?.querySelector("code")).toHaveTextContent("demo-phone");
    await user.clear(id);
    await user.type(id, "my-phone");
    await user.click(within(dialog).getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // what was sent: the document as the editor holds it (the key moved) under the copy's id and title
    const [from, text] = sent.mock.calls[1] ?? [null, "{}"];
    expect(from?.id).toBe("demo-phone");
    const m = JSON.parse(text) as Skin5Package;
    expect([m.id, m.title]).toEqual(["my-phone", "Demo Phone copy"]);
    expect(key5x(m)).toBe(130);
    // the editor goes on with the copy: one of the person's own, nothing to save, the foot saying so
    expect(h.store.getState().editing).toEqual({ package: "my-phone", door: "library" });
    expect(screen.getByText("Demo Phone copy", { selector: "[data-skin-title]" })).toBeInTheDocument();
    expect(saveButton()).toHaveAccessibleDescription(SAVE_NOTHING);
    expect(
      screen.getByText("Saved as your copy my-phone (version 1).", { selector: "[data-skin-foot]" }),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(h.store.getState().skins?.packages.some((p) => p.id === "my-phone" && !p.built_in)).toBe(true);
    });
    expect(screen.getByRole("application", { name: "Front of Demo Phone copy" })).toBeInTheDocument();
    // and is saved in place from there, a version up
    await keyAt(user, 140);
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    await user.click(saveButton());
    expect(await screen.findByText("Version 2", { selector: "[data-skin-version]" })).toBeInTheDocument();
  });

  it("asks to replace one of the person's own packages a copy is saved over", async () => {
    const { h, user } = await library();
    await user.click(
      within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Duplicate…" }),
    );
    await user.click(
      within(await screen.findByRole("dialog", { name: "Duplicate skin" })).getByRole("button", { name: "Duplicate" }),
    );
    await screen.findByRole("article", { name: "Demo Phone copy" });
    await user.click(within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Edit" }));
    await screen.findByRole("button", { name: "All checks pass" });
    await askCopy(user);
    const dialog = await screen.findByRole("dialog", { name: "Save a copy" });
    // an id free offered; one of the person's own typed: refused, then replaced when asked
    const id = within(dialog).getByLabelText("Id");
    expect(id).toHaveValue("demo-phone-copy-2");
    await user.clear(id);
    await user.type(id, "demo-phone-copy");
    await user.click(within(dialog).getByRole("button", { name: "Save a copy" }));
    expect(
      await within(dialog).findByText("is one of your skins already: replace it, or give the new one another id"),
    ).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Replace" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().editing).toEqual({ package: "demo-phone-copy", door: "library" });
  });

  it("is refused in the core's words where no package has the id", async () => {
    const { h } = await library();
    vi.spyOn(h.core, "skinOpen").mockRejectedValue(new Error("no skin `demo-phone` is built in or imported"));
    h.store.getState().editSkin("demo-phone", "library");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("no skin `demo-phone` is built in or imported");
    await waitFor(() => {
      expect(screen.queryByRole("application")).toBeNull();
    });
  });

  it("sets the axis by its x and its angle in the mirror's popover, a plain reflection by hand; locked, it holds", async () => {
    const { user } = await editor();
    expect(screen.getByRole("button", { name: "Mirror" })).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Mirror options" }));
    const panel = within(await screen.findByRole("region", { name: "Mirror" }));
    expect(panel.getByRole("switch", { name: "Mirror mode" })).toHaveAttribute("aria-checked", "true");
    const x = panel.getByLabelText("Axis x");
    const angle = panel.getByLabelText("Angle (°)");
    const valueOf = (label: string) => Number(panel.getByLabelText<HTMLInputElement>(label).value);
    const was = valueOf("Axis x");
    // its x moved 10 px right: set by hand, its lean kept
    await user.clear(x);
    await user.type(x, `${String(was + 10)}{Enter}`);
    expect(document.querySelector("[data-axis-words]")).toHaveTextContent("The axis: set by hand, a plain reflection.");
    expect(valueOf("Axis x")).toBeCloseTo(was + 10, 2);
    // a lean past 45° refused, said under the field; 2° taken
    await user.clear(angle);
    await user.type(angle, "50{Enter}");
    expect(panel.getByText("The axis leans 45° at most either way.")).toBeInTheDocument();
    await user.clear(angle);
    await user.type(angle, "2{Enter}");
    expect(valueOf("Angle (°)")).toBeCloseTo(2, 2);
    expect(valueOf("Axis x")).toBeCloseTo(was + 10, 2);
    // locked: the fields hold it
    await user.click(panel.getByRole("switch", { name: "Lock the axis" }));
    await user.clear(x);
    await user.type(x, `${String(was)}{Enter}`);
    expect(panel.getByText("Unlock the axis first.")).toBeInTheDocument();
  });

  it("a pair that does not mirror says why, and Make the mirror links it", async () => {
    const { user } = await editor();
    // with the mirror off, key 6 moved 10 px right on its own
    await user.click(screen.getByRole("button", { name: "Mirror" }));
    expect(screen.getByRole("button", { name: "Mirror" })).toHaveAttribute("aria-pressed", "false");
    await user.click(screen.getByRole("treeitem", { name: "6, placed" }));
    const x = screen.getByLabelText("x");
    const was = Number((x as HTMLInputElement).value);
    await user.clear(x);
    await user.type(x, String(was + 10));
    await user.tab();
    // on again (its button: the focus is in a field), key 4 selected: 6 does not answer it, said in the foot's line,
    // and in the mirror's popover with its fix
    await user.click(screen.getByRole("button", { name: "Mirror" }));
    await user.click(screen.getByRole("treeitem", { name: "4, placed" }));
    expect(document.querySelector("[data-mirror-line]")).toHaveAttribute("data-mirror-link", "not");
    await user.click(screen.getByRole("button", { name: "Mirror options" }));
    const panel = within(await screen.findByRole("region", { name: "Mirror" }));
    expect(panel.getByRole("status")).toHaveTextContent("6 is 10.0 px off 4's mirror");
    await user.click(panel.getByRole("button", { name: "Make 6 the mirror of 4" }));
    expect(panel.getByRole("status")).toHaveTextContent("4 ⇋ 6");
    // one step: undone (the popover shut first: a press outside it only shuts it), 6 off again
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Undo" }));
    expect(document.querySelector("[data-mirror-line]")).toHaveAttribute("data-mirror-link", "not");
    await user.click(screen.getByRole("button", { name: "Mirror options" }));
    expect(within(await screen.findByRole("region", { name: "Mirror" })).getByRole("status")).toHaveTextContent(
      "6 is 10.0 px off 4's mirror",
    );
  });
});

/** Web Locks as another tab holds them: `elsewhere` names the locks held there; `steal` takes one from this tab, as
 *  another tab's *Take it over here* does. */
function otherTab(elsewhere: string[]) {
  const there = new Set(elsewhere);
  const here = new Map<string, (e: unknown) => void>();
  const locks = {
    request(
      name: string,
      opts: { ifAvailable?: boolean; steal?: boolean },
      cb: (lock: { name: string } | null) => Promise<unknown>,
    ): Promise<unknown> {
      if (opts.steal === true) there.delete(name);
      if (there.has(name) || here.has(name)) return Promise.resolve(cb(null));
      return new Promise((ok, no) => {
        here.set(name, no);
        void Promise.resolve(cb({ name })).then(
          (v) => {
            here.delete(name);
            ok(v);
          },
          (e: unknown) => {
            here.delete(name);
            no(e instanceof Error ? e : new Error(String(e)));
          },
        );
      });
    },
  };
  Object.defineProperty(navigator, "locks", { configurable: true, value: locks });
  return {
    held: (name: string) => here.has(name),
    steal(name: string) {
      const no = here.get(name);
      here.delete(name);
      there.add(name);
      no?.(new DOMException("taken over", "AbortError"));
    },
  };
}

describe("the skin editor's drafts", () => {
  beforeEach(() => {
    setPage(null, resolveFlags("?flag.skins.editor=on", null, null));
  });
  afterEach(() => {
    setPage(null, resolveFlags("", null, null));
    vi.restoreAllMocks();
    Reflect.deleteProperty(navigator, "locks");
  });

  it("a change is kept a second after it, errors or not", async () => {
    const { h, user } = await mineOpen();
    const kept = vi.spyOn(h.core, "skinKeepDraft");
    await keyAt(user, 130);
    // not at once: a second after the change settles
    await advance(KEEP_AFTER_MS - 1);
    expect(kept).not.toHaveBeenCalled();
    await advance(1);
    await waitFor(() => {
      expect(kept).toHaveBeenCalledTimes(1);
    });
    const [id, draft] = keptCall(kept, 0);
    expect([id, draft.package]).toEqual(["demo-phone-copy", "demo-phone-copy"]);
    expect(key5x(JSON.parse(draft.manifest) as Skin5Package)).toBe(130);
    await waitFor(() => {
      expect(h.store.getState().skins?.drafts.map((d) => d.id)).toEqual(["demo-phone-copy"]);
    });
    // an error standing: kept all the same, and Save off says so
    await keyAt(user, 470);
    await screen.findByRole("button", { name: "1 to fix" });
    await advance(KEEP_AFTER_MS);
    await waitFor(() => {
      expect(kept).toHaveBeenCalledTimes(2);
    });
    expect(key5x(JSON.parse(keptCall(kept, 1)[1].manifest) as Skin5Package)).toBe(470);
    expect(saveButton()).toHaveAccessibleDescription(
      "Fix this first: look grey, view front: the key 5 leaves the frame; kept as a draft meanwhile",
    );
    // fixed, and saved by Ctrl+S: the draft goes with the save
    await keyAt(user, 140);
    await waitFor(() => {
      expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    });
    screen.getByRole("application", { name: "Front of Demo Phone copy" }).focus();
    await user.keyboard("{Control>}s{/Control}");
    expect(await screen.findByText("Version 2", { selector: "[data-skin-version]" })).toBeInTheDocument();
    await waitFor(() => {
      expect(h.store.getState().skins?.drafts).toEqual([]);
    });
  });

  it("opening a package with a draft asks to resume it, and Resume shows the draft", async () => {
    const { h, user } = await library({ tickMs: 20, skins: "draft" });
    const edit = async () => {
      const mine = await screen.findByRole("article", { name: "Demo Phone copy" });
      await user.click(within(mine).getByRole("button", { name: "Edit" }));
    };
    await edit();
    // asked first: the draft's time, or the package as saved; nothing shown to edit yet
    // (its day too, past midnight)
    const resume = await screen.findByRole("button", { name: /^Resume the draft \(from (\d+ \w{3}, )?\d\d:\d\d\)$/ });
    expect(screen.getByRole("button", { name: "Open the saved skin" })).toBeInTheDocument();
    expect(screen.queryByRole("application")).toBeNull();
    const read = vi.spyOn(h.core, "skinReadDraft");
    await user.click(resume);
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    expect(read).toHaveBeenCalledWith("demo-phone-copy");
    // the draft: key 5 where it was moved, a change since the package was saved
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    expect(screen.getByLabelText("x")).toHaveValue("255");
    // a change since the package was saved, kept as the draft it opened from
    expect(screen.getByText("Draft kept", { selector: "[data-skin-unsaved]" })).toBeInTheDocument();
    // one step over the package as saved: undone, the package as it was saved (an undo goes back to where its step was
    // made: nothing selected as the draft opened)
    await user.click(screen.getByRole("button", { name: "Undo" }));
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    expect(screen.getByLabelText("x")).toHaveValue("245");
    expect(document.querySelector("[data-skin-unsaved]")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Redo" }));
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    expect(screen.getByLabelText("x")).toHaveValue("255");
    // back, and opened again: asked again, and the package as saved opened
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    await edit();
    await user.click(await screen.findByRole("button", { name: "Open the saved skin" }));
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    await user.click(screen.getByRole("treeitem", { name: "5, placed" }));
    expect(screen.getByLabelText("x")).toHaveValue("245");
    expect(document.querySelector("[data-skin-unsaved]")).toBeNull();
    // the draft stays until a change is kept over it
    expect(h.store.getState().skins?.drafts.map((d) => d.id)).toEqual(["demo-phone-copy"]);
  });

  it("a draft resumed brings its new pictures and its copies again: its next keep sends them", async () => {
    const { h, user } = await library({ tickMs: 20, skins: "draft" });
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="600" height="1400" viewBox="0 0 600 1400"></svg>';
    const real = h.core.skinReadDraft.bind(h.core);
    let from = "";
    // the draft as the core reads it back: its front a new drawing, its back a copy of the package's front
    vi.spyOn(h.core, "skinReadDraft").mockImplementation(async (id) => {
      const d = await real(id);
      const m = JSON.parse(d.manifest) as Skin5Package;
      const look = m.looks[0];
      const front = look?.kind === "picture" ? look.views[0] : undefined;
      if (look?.kind !== "picture" || front === undefined) throw new Error("no front");
      from = front.picture.file;
      const back = { ...front, side: "back" as const, picture: { ...front.picture, file: "grey-back.svg" } };
      look.views = [{ ...front, picture: { ...front.picture, file: "drawn.svg" } }, back];
      return {
        ...d,
        manifest: JSON.stringify(m),
        pictures: { "drawn.svg": `data:image/svg+xml,${encodeURIComponent(svg)}` },
        copies: [{ name: "grey-back.svg", from }],
      };
    });
    const mine = await screen.findByRole("article", { name: "Demo Phone copy" });
    await user.click(within(mine).getByRole("button", { name: "Edit" }));
    await user.click(await screen.findByRole("button", { name: /^Resume the draft/ }));
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    // a change kept: the drawing's bytes and the copy with it, the package having neither
    freeze();
    const kept = vi.spyOn(h.core, "skinKeepDraft");
    await keyAt(user, 130);
    await advance(KEEP_AFTER_MS);
    await waitFor(() => {
      expect(kept).toHaveBeenCalledTimes(1);
    });
    const [, draft] = keptCall(kept, 0);
    expect(draft.files?.map((f) => f.name)).toEqual(["drawn.svg"]);
    expect(await draft.files?.[0]?.file.text()).toBe(svg);
    expect(draft.copies).toEqual([{ name: "grey-back.svg", from }]);
  });

  it("Back keeps a draft and says so", async () => {
    const { h, user } = await mineOpen();
    const kept = vi.spyOn(h.core, "skinKeepDraft");
    // nothing changed: nothing kept, nothing said
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    const mine = await screen.findByRole("article", { name: "Demo Phone copy" });
    expect(kept).not.toHaveBeenCalled();
    expect(h.store.getState().skinKept).toBeNull();
    await user.click(within(mine).getByRole("button", { name: "Edit" }));
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    // a change, and Back at once: kept then, not a second later, and said
    await keyAt(user, 130);
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    // (a toast: the page's toasts outlive a test, so the store's word says which)
    expect(await screen.findByText("Kept as a draft")).toBeInTheDocument();
    expect(h.store.getState().skinKept).toEqual({ title: "Demo Phone copy" });
    expect(kept).toHaveBeenCalledTimes(1);
    expect(key5x(JSON.parse(keptCall(kept, 0)[1].manifest) as Skin5Package)).toBe(130);
    expect(h.store.getState()).toMatchObject({ route: "skins", editing: null });
    await waitFor(() => {
      expect(document.querySelector('[data-skin-draft="demo-phone-copy"]')).not.toBeNull();
    });
    // and nothing kept after it
    await advance(KEEP_AFTER_MS + 300);
    expect(kept).toHaveBeenCalledTimes(1);
  });

  it("Android's Back leads to the skins as the editor's own way does, a change kept", async () => {
    const shell = { said: [] as string[], onmessage: null as ((ev: { data: unknown }) => void) | null };
    vi.stubGlobal("ngfxeShell", Object.assign(shell, { postMessage: (word: string) => shell.said.push(word) }));
    try {
      const { h, user } = await mineOpen();
      const kept = vi.spyOn(h.core, "skinKeepDraft");
      expect(shell.said.filter((w) => w.startsWith("!back")).at(-1)).toBe("!back page");
      await keyAt(user, 130);
      act(() => {
        shell.onmessage?.({ data: "!back" });
      });
      await screen.findByRole("article", { name: "Demo Phone copy" });
      expect(h.store.getState()).toMatchObject({ route: "skins", editing: null });
      expect(kept).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("Discard changes goes back to the saved package, and Undo brings the changes back", async () => {
    const { user } = await mineOpen();
    await keyAt(user, 130);
    await screen.findByText("Unsaved changes", { selector: "[data-skin-unsaved]" });
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    await user.click(await screen.findByRole("menuitem", { name: "Discard changes" }));
    await waitFor(() => {
      expect(document.querySelector("[data-skin-unsaved]")).toBeNull();
    });
    expect(screen.getByLabelText("x")).toHaveValue("245");
    expect(saveButton()).toHaveAccessibleDescription(SAVE_NOTHING);
    // one step: undone, the changes back
    await user.click(screen.getByRole("button", { name: "Undo" }));
    expect(screen.getByLabelText("x")).toHaveValue("130");
    expect(screen.getByText("Unsaved changes", { selector: "[data-skin-unsaved]" })).toBeInTheDocument();
  });

  it("Ctrl+S on a built-in offers demo-phone-copy", async () => {
    const { h, user, canvas } = await editor();
    await screen.findByRole("button", { name: "All checks pass" });
    const kept = vi.spyOn(h.core, "skinKeepDraft");
    await keyAt(user, 130);
    // its first change starts a draft of its copy, under the id its copy is offered
    await advance(KEEP_AFTER_MS);
    await waitFor(() => {
      expect(kept).toHaveBeenCalledTimes(1);
    });
    const [id, draft] = keptCall(kept, 0);
    expect([id, draft.package]).toEqual(["demo-phone-copy", "demo-phone"]);
    canvas.focus();
    await user.keyboard("{Control>}s{/Control}");
    const dialog = await screen.findByRole("dialog", { name: "Save a copy" });
    expect(within(dialog).getByLabelText("Id")).toHaveValue("demo-phone-copy");
    expect(within(dialog).getByLabelText("Title")).toHaveValue("Demo Phone copy");
    // saved: the copy one of the person's own, its draft gone with the save
    await user.click(within(dialog).getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(h.store.getState().editing).toEqual({ package: "demo-phone-copy", door: "library" });
    });
    await waitFor(() => {
      expect(h.store.getState().skins?.drafts).toEqual([]);
    });
  });

  it("a copy saved while its change's keep falls due leaves no draft behind it", async () => {
    const { h, user, canvas } = await editor();
    await screen.findByRole("button", { name: "All checks pass" });
    // the core saves at once, its answer a while coming: the change's keep falls due meanwhile
    const real = h.core.skinSaveCopy.bind(h.core);
    vi.spyOn(h.core, "skinSaveCopy").mockImplementation(async (from, manifest, replace) => {
      const saved = await real(from, manifest, replace);
      await new Promise((ok) => setTimeout(ok, KEEP_AFTER_MS + 500));
      return saved;
    });
    await keyAt(user, 130);
    canvas.focus();
    await user.keyboard("{Control>}s{/Control}");
    const dialog = await screen.findByRole("dialog", { name: "Save a copy" });
    await user.click(within(dialog).getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(h.store.getState().editing).toEqual({ package: "demo-phone-copy", door: "library" });
    });
    // a second and more after it: the copy saved, no draft of it kept behind the save
    await advance(KEEP_AFTER_MS + 500);
    expect(h.store.getState().skins?.drafts).toEqual([]);
  });

  it("Export from a built-in skin exports it as it ships, and says so once it has changes", async () => {
    const { h, user } = await editor();
    await screen.findByRole("button", { name: "All checks pass" });
    const sent = vi.spyOn(h.core, "skinExport");
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    const item = await screen.findByRole("menuitem", { name: "Export…" });
    expect(item).not.toHaveAttribute("data-disabled");
    expect(item.querySelector("[data-export-why]")).toBeNull();
    await user.click(item);
    expect(sent).toHaveBeenCalledWith(expect.objectContaining({ id: "demo-phone", built_in: true }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toContain("demo-phone.ngfxe-skin");
    });
    // a change: still on, the skin as it ships exported, said under it
    await keyAt(user, 130);
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    expect(await screen.findByRole("menuitem", { name: /^Export…/ })).toHaveTextContent(EXPORT_SAVED);
  });

  it("Export from the editor exports the package as last saved", async () => {
    const { h, user } = await library();
    licensed(h.core);
    await user.click(
      within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Duplicate…" }),
    );
    await user.click(
      within(await screen.findByRole("dialog", { name: "Duplicate skin" })).getByRole("button", { name: "Duplicate" }),
    );
    await user.click(
      within(await screen.findByRole("article", { name: "Demo Phone copy" })).getByRole("button", { name: "Edit" }),
    );
    await screen.findByRole("button", { name: "All checks pass" });
    await keyAt(user, 130);
    const sent = vi.spyOn(h.core, "skinExport");
    await user.click(screen.getByRole("button", { name: "More for this skin" }));
    const item = await screen.findByRole("menuitem", { name: /^Export…/ });
    expect(item).not.toHaveAttribute("data-disabled");
    expect(item).toHaveTextContent(EXPORT_SAVED);
    await user.click(item);
    expect(sent).toHaveBeenCalledWith(expect.objectContaining({ id: "demo-phone-copy" }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toContain("demo-phone-copy.ngfxe-skin");
    });
    // the change is still the editor's, to save: Save on, the top row's mark there
    expect(saveButton()).toHaveAttribute("aria-disabled", "false");
    expect(changedMark()).toMatch(/^(Unsaved changes|Draft kept)$/);
  });

  it("a second tab asks to take the draft over, and the first lets it go", async () => {
    const tab = otherTab(["ngfxe.skin-draft.demo-phone-copy"]);
    const { h, user } = await library();
    await user.click(
      within(screen.getByRole("article", { name: "Demo Phone" })).getByRole("button", { name: "Duplicate…" }),
    );
    await user.click(
      within(await screen.findByRole("dialog", { name: "Duplicate skin" })).getByRole("button", { name: "Duplicate" }),
    );
    await user.click(
      within(await screen.findByRole("article", { name: "Demo Phone copy" })).getByRole("button", { name: "Edit" }),
    );
    // open in another tab: asked first, nothing to edit here
    expect(await screen.findByRole("dialog", { name: "This skin is open in another tab" })).toBeInTheDocument();
    expect(screen.queryByRole("application")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Take it over here" }));
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    expect(tab.held("ngfxe.skin-draft.demo-phone-copy")).toBe(true);
    // a change, then the other tab takes it back: this one lets it go, and keeps nothing over the other's
    freeze();
    const kept = vi.spyOn(h.core, "skinKeepDraft");
    await keyAt(user, 130);
    act(() => {
      tab.steal("ngfxe.skin-draft.demo-phone-copy");
    });
    expect(await screen.findByRole("dialog", { name: "This skin was taken over in another tab" })).toBeInTheDocument();
    expect(screen.queryByRole("application")).toBeNull();
    await advance(KEEP_AFTER_MS + 300);
    expect(kept).not.toHaveBeenCalled();
  });

  it("a draft resumed brings mirror mode and the axis's lock back", async () => {
    const { user } = await mineOpen();
    const mirror = () => screen.getByRole("button", { name: "Mirror" });
    // a change (mirror mode off for it), the axis locked with mirror mode on, then mirror mode off again
    await keyAt(user, 130);
    await user.click(mirror());
    await user.click(screen.getByRole("button", { name: "Mirror options" }));
    await user.click(
      within(await screen.findByRole("region", { name: "Mirror" })).getByRole("switch", { name: "Lock the axis" }),
    );
    await user.keyboard("{Escape}");
    await user.click(mirror());
    expect(mirror()).toHaveAttribute("aria-pressed", "false");
    // back (kept as a draft), opened again and resumed: mirror mode off, as it was left (the package's keys would
    // turn it on as it opens), and its axis locked
    await user.click(screen.getByRole("button", { name: "Back to Skin editor" }));
    await user.click(
      within(await screen.findByRole("article", { name: "Demo Phone copy" })).getByRole("button", { name: "Edit" }),
    );
    await user.click(await screen.findByRole("button", { name: /^Resume the draft/ }));
    await screen.findByRole("application", { name: "Front of Demo Phone copy" });
    expect(mirror()).toHaveAttribute("aria-pressed", "false");
    await user.click(mirror());
    await user.click(screen.getByRole("button", { name: "Mirror options" }));
    expect(
      within(await screen.findByRole("region", { name: "Mirror" })).getByRole("switch", { name: "Lock the axis" }),
    ).toHaveAttribute("aria-checked", "true");
  });
});

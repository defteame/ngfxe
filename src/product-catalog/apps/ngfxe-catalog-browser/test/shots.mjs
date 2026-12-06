// SPDX-License-Identifier: MPL-2.0
// Screenshots of the catalog browser's views for review: every view at the widths asked, in the dark and the light
// mode, with a mouse or a finger (one pointer a run: Chrome takes its pointer from its command line). Headless Chrome
// over the DevTools Protocol (`tools/browser/cdp.mjs`: a fresh profile, removed after), never a person's browser. By
// default it shoots a server that is already running (`npm start`, `--url`) and leaves it running; `--problems` names a
// second one over a catalog with problems, for `problems-some`. With `--fixture` it serves the test catalog with the
// worked examples in this process and shoots the views its product types have, with no Nokia picture.
//
//   node test/shots.mjs --url http://127.0.0.1:8460 --out shots [--pointer mouse|finger] [--widths 390,1440]
//                       [--modes dark,light] [--only NAME,…] [--problems URL]
//   node test/shots.mjs --fixture [--fixture-dir DIR] --out shots [same options]
//
// A view opens an address, may act first (a press, a scroll), then waits until the page shows its subject. A `tall`
// view takes the whole page, the window grown until nothing scrolls. A view whose control the page lacks at that size,
// or whose content it lacks, is noted and shot as it is. The mouse is parked off the page before each picture, but for
// a `hover` view's, which puts it on a row. A `strip` view shoots one control in its states instead (the shot matrix's
// `stripOf`: at rest, under the pointer, with the keyboard's focus, focused by a press where it is a field, and held),
// its findings in a JSON beside it. Each picture is `<view>__<width>__<pointer>__<mode>.png`; `shots.jsonl` gets a
// line a picture. `shoot()` takes a function to run on each page before its picture, for checks made outside the
// repository.
//
// With `--fixture` the test catalog is written to one folder every run (`FIXTURE_DIR`, `--fixture-dir`; never the
// temporary folder, whose path holds the account's name) and read with the clock stood at `READ_AT`, and the page's
// time zone is UTC: the status bar's folder and time are the same in every picture of every run. One run at a time.
import { appendFileSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join, parse } from "node:path";
import { parseArgs } from "node:util";

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { stripFor } from "../../../../../tools/browser/strips.mjs";

/** The test catalog's folder with `--fixture`: one name every run, outside the account's folders. */
export const FIXTURE_DIR =
  process.platform === "win32" ? join(parse(process.cwd()).root, "ngfxe-catalog-shots") : "/tmp/ngfxe-catalog-shots";

/** When the test catalog is read with `--fixture` (the status bar's "Read …"): noon, 1 January 2026, UTC. */
export const READ_AT = Date.UTC(2026, 0, 1, 12, 0, 0);

/** `f()` run with the clock stood at `at` (`Date.now()`, `new Date()`; a date given is as it was), and back after. */
export async function atTime(at, f) {
  const Real = globalThis.Date;
  class Pinned extends Real {
    constructor(...given) {
      super(...(given.length === 0 ? [at] : given));
    }
    static now() {
      return at;
    }
  }
  globalThis.Date = Pinned;
  try {
    return await f();
  } finally {
    globalThis.Date = Real;
  }
}

/** The window's height at each width shot: a phone, a tablet, a laptop and a wide screen. */
const HEIGHT = { 390: 844, 820: 1180, 1280: 720, 1440: 900, 1920: 1080 };

const POINTERS = {
  mouse: "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2",
  finger: "--blink-settings=primaryPointerType=2,availablePointerTypes=2,primaryHoverType=1,availableHoverTypes=1",
};

const q = (s) => JSON.stringify(s);
const button = (words) => `[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === ${q(words)})`;
const LIST_READY = `document.querySelectorAll("[data-row], [data-card]").length > 0 || document.querySelector("[data-testid=count]") !== null`;
const CARDS = (n) => `document.querySelectorAll("[data-card] img").length > ${n}`;
const ROWS = (n) => `document.querySelectorAll("[data-row]").length > ${n}`;
const OVERVIEW_READY = `document.querySelectorAll("a[href^='/products?f.']").length > 10`;
const PHONE_READY = `(document.querySelector("[data-testid=spec]") !== null || document.querySelector("[data-testid=unwritten]") !== null)`;
const VIEWER_READY = `(() => { const i = document.querySelector("[data-testid=viewer] img"); return i !== null && i.complete && i.naturalWidth > 0; })()`;
const IMGS_DONE = `[...document.images].filter((i) => { const r = i.getBoundingClientRect(); return r.bottom > 0 && r.top < innerHeight; }).every((i) => i.complete)`;
/** Scrolls a product type's page to its tabs, so the picture shows the tab's content. */
const TO_TABS = `document.querySelector("[role=tablist]")?.scrollIntoView()`;
const COMPARE_READY = `document.querySelectorAll("[data-spec]").length > 10 && ![...document.querySelectorAll("[data-spec] td")].some((t) => t.textContent === "…")`;
const CHIPS = `/products?view=gallery&q=has:photo&f.family=upp&f.ui=${encodeURIComponent("S40 1st")}&r.year=2002..2006&group=year`;

/** The most the page or any of its scrollers holds past its box, CSS px: what a window grown for the whole page lacks. */
const OVERFLOW = `Math.max(document.documentElement.scrollHeight - innerHeight, ...[...document.querySelectorAll("main, main *")].filter((e) => { const o = getComputedStyle(e).overflowY; return o === "auto" || o === "scroll"; }).map((e) => e.scrollHeight - e.clientHeight))`;

/** The tallest window a `tall` view is grown to, CSS px. */
const TALLEST = 12000;

/** Presses the control a narrow list folds under Options, opening them first. */
const unfolded = (expression) => async (page, ctx) => {
  const folded = `(() => { const b = ${button("Options")}; return !!b && b.offsetWidth > 0 && b.getAttribute("aria-expanded") === "false"; })()`;
  if (await page.eval(folded)) await ctx.press(button("Options"));
  await sleep(500);
  return ctx.press(expression);
};

/**
 * The views: a name, an address, what shows it is ready, and optionally an action (`run`, false where its control is
 * not on screen), what shows it took (`after`), a script before the picture (`act`), the whole page (`tall`), a wait
 * (`settle`), the problems' server (`problems`), the index refused (`block`) or held (`hold`), a request answered with
 * 500 (`fail`), tables that must fit their box (`fits`: the view fails where one scrolls across), whether the test
 * catalog has what it shows (`fixture`), the mouse left on an element (`hover`: an expression; none under a finger),
 * and one control's strip in place of the window (`strip`: its selector, the words its label or text holds).
 */
export const VIEWS = [
  { name: "overview", path: "/", ready: OVERVIEW_READY, tall: true },
  { name: "products-default", path: "/products", ready: CARDS(1), fixture: true },
  { name: "products-table", path: "/products?view=table", ready: ROWS(5) },
  {
    name: "products-filtered",
    path: "/products?f.family=upp&f.census=joined&x.category=car-phone&r.year=2003..2005&sort=year,-builds",
    ready: ROWS(5),
  },
  {
    name: "products-query",
    path: `/products?q=${encodeURIComponent('family:upp soc:"UPP8M v3*" has:camera -category:car-phone year>=2003')}&cols=designator,model,main_asic,pmic,hw.rf,hw.camera,year,builds,parts.display`,
    ready: ROWS(2),
  },
  {
    name: "products-completion",
    path: "/products?q=family:upp%20rf:",
    ready: LIST_READY,
    // the completions are those at the caret
    run: async (page, ctx) => {
      const ok = await ctx.press(`document.querySelector("input[role=combobox]")`);
      for (const down of [true, false]) await page.key({ key: "End", code: "End", windowsVirtualKeyCode: 35 }, down);
      return ok;
    },
    after: `document.querySelectorAll("[role=option]").length > 1`,
  },
  { name: "products-grouped", path: "/products?group=family,hw.soc&f.generation=dct4&sort=year", ready: ROWS(5) },
  {
    name: "products-folded",
    path: "/products?q=has:variants&sort=model",
    ready: `document.querySelectorAll("[data-row][data-model]").length > 0`,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("[data-row][data-model] button[aria-expanded]")`),
    after: `document.querySelector("[data-row][data-member]") !== null`,
  },
  { name: "gallery", path: "/products?view=gallery&q=has:photo&sort=year", ready: CARDS(4), settle: 1200 },
  { name: "gallery-grouped", path: "/products?view=gallery&q=has:photo&group=year", ready: CARDS(4), settle: 1200 },
  { name: "gallery-s", path: "/products?view=gallery&q=has:photo&thumb=s", ready: CARDS(4), settle: 1200 },
  { name: "gallery-xl", path: "/products?view=gallery&q=has:photo&thumb=xl", ready: CARDS(2), settle: 1200 },
  {
    name: "table-pictures",
    path: "/products?q=has:photo&thumb=xl&pictures=1",
    ready: `document.querySelectorAll("[data-row] img").length > 2`,
    settle: 1200,
  },
  ...["photo-only", "compact", "full"].map((preset) => ({
    name: `details-${preset}`,
    path: `/products?view=gallery&q=has:photo&details.gallery=${preset}`,
    ready: CARDS(2),
    settle: 1200,
  })),
  {
    name: "details-spec",
    path: "/products?view=gallery&details.gallery=spec&sort=-weight_g",
    ready: `document.querySelectorAll("[data-card]").length > 3`,
    fixture: true,
    settle: 1200,
  },
  {
    name: "timeline",
    path: "/products?view=timeline&group=family&q=has:photo",
    ready: `document.querySelectorAll("[data-testid=timeline] [data-card]").length > 3`,
    settle: 1200,
  },
  {
    name: "timeline-line",
    path: "/products?view=timeline&axis=announced&group=line&details.timeline=compact",
    ready: `document.querySelectorAll("[data-testid=timeline] [data-card]").length > 3`,
    fixture: true,
    settle: 1200,
  },
  {
    name: "search",
    path: `/products?view=search&q=${encodeURIComponent('"FM radio"')}`,
    ready: `document.querySelector("[data-testid=search]") !== null && document.querySelector("[data-testid=search]").textContent.indexOf("Looking for the words") < 0`,
    fixture: true,
    settle: 800,
  },
  {
    name: "search-facts",
    path: `/products?view=search&q=${encodeURIComponent('"FM radio"')}&in=account,notable,spec,facts`,
    ready: `document.querySelectorAll("[data-hits]").length > 0`,
    fixture: true,
    settle: 800,
  },
  {
    name: "empty-list",
    path: "/products?q=zzzz-nothing-matches",
    ready: `document.querySelector("[data-testid=count]") !== null`,
    fixture: true,
    settle: 800,
  },
  {
    name: "chips",
    path: CHIPS,
    ready: `document.querySelectorAll("[data-testid=filters] [data-chip]").length === 4`,
    fixture: true,
    settle: 1000,
  },
  {
    name: "panel",
    path: "/products?open=RM-37",
    ready: `document.querySelectorAll("[data-testid=panel] [data-cell]").length > 10`,
    settle: 1000,
  },
  {
    name: "panel-timeline",
    path: "/products?view=timeline&group=family&q=has:photo&open=RM-37",
    ready: `document.querySelectorAll("[data-testid=panel] [data-cell]").length > 10 && document.querySelectorAll("[data-testid=timeline] [data-card]").length > 3`,
    settle: 1200,
  },
  {
    name: "select",
    path: "/products",
    ready: CARDS(1),
    fixture: true,
    run: async (page, ctx) => {
      if (!(await unfolded(`document.querySelector("[data-testid=select-bar] button[aria-pressed]")`)(page, ctx)))
        return false;
      await sleep(300);
      for (const i of [0, 1]) await ctx.press(`document.querySelectorAll("[data-card] a")[${i}]`);
      if (ctx.pointer === "mouse") await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 });
      return true;
    },
    after: `document.querySelector("[data-testid=selected]")?.textContent.startsWith("2 selected") === true`,
  },
  {
    name: "facets",
    path: "/products?view=table&f.family=upp",
    ready: ROWS(3),
    // docked where there is room; else the Filters button opens them as a sheet
    run: async (page, ctx) =>
      (await page.eval(`document.querySelector("[data-testid=facets]") !== null`)) ||
      ctx.press(`[...document.querySelectorAll("button")].find((b) => b.textContent.trim().startsWith("Filters"))`),
    after: `document.querySelectorAll("[data-facet] [data-value]").length > 3`,
    settle: 700,
  },
  {
    name: "columns",
    path: "/products?view=table",
    ready: ROWS(3),
    fixture: true,
    run: unfolded(button("Columns…")),
    after: `document.querySelector("[data-testid=fields-dialog]") !== null`,
    settle: 700,
  },
  {
    name: "menu-details",
    path: "/products?view=gallery&q=has:photo",
    ready: CARDS(1),
    fixture: true,
    run: unfolded(`document.querySelector("button[data-menu=details]")`),
    after: `document.querySelector("[role=menu], [role=dialog]") !== null`,
  },
  {
    name: "menu-views",
    path: "/products",
    ready: CARDS(1),
    fixture: true,
    run: unfolded(`document.querySelector("button[data-menu=views]")`),
    after: `document.querySelector("[role=menu], [role=dialog]") !== null`,
  },
  {
    name: "menu-settings",
    path: "/",
    ready: OVERVIEW_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("button[aria-label='Settings']")`),
    after: `document.querySelector("[role=menu]") !== null`,
  },
  {
    name: "palette",
    path: "/",
    ready: OVERVIEW_READY,
    fixture: true,
    run: async (page) => {
      for (const down of [true, false])
        await page.key({ key: "k", code: "KeyK", windowsVirtualKeyCode: 75, modifiers: 2 }, down);
      return true;
    },
    after: `document.querySelector("[role=dialog]") !== null`,
  },
  {
    name: "dialog-filter-help",
    path: "/products",
    ready: LIST_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("button[aria-label='Writing a filter']")`),
    after: `document.querySelector("[role=dialog]") !== null`,
  },
  {
    name: "product",
    path: "/products/RM-37",
    ready: `document.querySelectorAll("[data-cell]").length > 10`,
    settle: 800,
    tall: true,
  },
  {
    name: "product-facts-open",
    path: "/products/RM-37",
    ready: `document.querySelectorAll("[data-cell]").length > 10`,
    run: (page, ctx) => ctx.press(button("Unfold all")),
    after: `[...document.querySelectorAll("details[data-section]")].every((d) => d.open)`,
    settle: 800,
    tall: true,
  },
  {
    name: "product-hardware",
    path: "/products/RM-37?tab=hardware",
    ready: `document.querySelectorAll("[data-item]").length > 3`,
    act: TO_TABS,
  },
  {
    name: "product-builds",
    path: "/products/RM-37?tab=builds",
    ready: `document.querySelectorAll("[data-testid=builds] tbody tr").length > 2`,
    act: TO_TABS,
  },
  {
    name: "product-relations",
    path: "/products/RM-37?tab=relations",
    ready: `document.querySelectorAll("[data-testid=nearest] tbody tr").length > 2`,
    act: TO_TABS,
  },
  {
    name: "product-sources",
    path: "/products/RM-37?tab=sources",
    ready: `document.querySelector("[data-testid=folder-path]") !== null`,
    act: TO_TABS,
  },
  { name: "phone", path: "/products/RH-20", ready: PHONE_READY, fixture: true, settle: 900, tall: true },
  {
    // under a finger, markers side by side are one target: their sources' menu
    name: "phone-markers",
    path: "/products/RH-20",
    ready: PHONE_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("button[data-markers]")`),
    after: `document.querySelector("[role=menu]") !== null`,
  },
  {
    name: "phone-differs",
    path: "/products/RH-20",
    ready: PHONE_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("[data-spec][data-differs] button[aria-expanded]")`),
    after: `document.querySelector("[data-testid=statements]") !== null`,
    settle: 500,
  },
  {
    name: "phone-viewer",
    path: "/products/RH-20",
    ready: PHONE_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("[data-testid=gallery-lead]")`),
    after: VIEWER_READY,
    settle: 700,
  },
  {
    name: "phone-photos",
    path: "/products/NHL-4J?tab=photos",
    ready: `document.querySelector("[data-testid=photo-grid]") !== null`,
    fixture: true,
    act: TO_TABS,
    settle: 1200,
  },
  {
    name: "phone-sources",
    path: "/products/RH-20?tab=sources",
    ready: `document.querySelector("[data-testid=web-sources]") !== null`,
    fixture: true,
    act: TO_TABS,
    settle: 500,
  },
  { name: "phone-variant", path: "/products/RM-417", ready: PHONE_READY, fixture: true, settle: 900, tall: true },
  { name: "phone-unwritten", path: "/products/NHL-4J", ready: PHONE_READY, fixture: true, settle: 900 },
  {
    name: "family",
    path: "/products/RM-417/family",
    ready: `document.querySelectorAll("[data-testid=types] [data-type]").length > 1`,
    fixture: true,
    settle: 1000,
    tall: true,
    fits: "[data-testid=same-engine]",
  },
  {
    name: "compare-hardware",
    path: "/compare?ids=RM-37,NHL-4JX,NHL-4J&part=hardware",
    ready: `document.querySelectorAll("[data-field]").length > 10`,
    settle: 800,
  },
  {
    name: "compare-spec",
    path: "/compare?ids=RH-20,RM-409,RM-417",
    ready: COMPARE_READY,
    fixture: true,
    settle: 900,
    tall: true,
  },
  {
    name: "compare-menu",
    path: "/compare?ids=RH-20,RM-409,RM-417",
    ready: COMPARE_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("button[data-handle='RM-409']")`),
    after: `document.querySelector("[role=menu]") !== null`,
  },
  {
    name: "compare-empty",
    path: "/compare",
    ready: `document.querySelector("main") !== null`,
    fixture: true,
    settle: 700,
  },
  { name: "hardware", path: "/hardware?group=kind&sort=-product_count", ready: ROWS(5) },
  {
    name: "hardware-kinds",
    path: "/hardware?part=kinds",
    ready: `document.querySelectorAll("[data-kind]").length > 3`,
  },
  {
    name: "hardware-item",
    path: "/hardware/hlga618a",
    ready: `document.querySelectorAll("[data-testid=carriers] [data-row]").length > 2`,
    settle: 800,
  },
  {
    name: "sources",
    path: "/sources",
    ready: `document.querySelectorAll("main [data-source]").length > 5`,
    settle: 800,
    tall: true,
  },
  { name: "problems-none", path: "/problems", ready: `document.querySelector("[data-testid=problems]") !== null` },
  {
    name: "problems-some",
    problems: true,
    path: "/problems",
    ready: `document.querySelector("[data-testid=problems]") !== null`,
    settle: 700,
  },
  {
    name: "not-found-product",
    path: "/products/NOPE-1",
    ready: `document.querySelector("main") !== null`,
    fixture: true,
    settle: 900,
  },
  {
    name: "not-found-item",
    path: "/hardware/nothing-here",
    ready: `document.querySelector("main") !== null`,
    fixture: true,
    settle: 900,
  },
  {
    name: "not-found-page",
    path: "/nowhere",
    ready: `document.querySelector("main") !== null`,
    fixture: true,
    settle: 900,
  },
  // the states a read can be in: the index refused or on its way, a column or a product type failed, a query waiting
  {
    name: "error-unreachable",
    path: "/",
    block: true,
    ready: `document.querySelector("[data-testid=start-failed]") !== null`,
    fixture: true,
    settle: 600,
  },
  {
    name: "starting",
    path: "/products",
    hold: /\/api\/catalog/,
    ready: `document.querySelector("[data-testid=starting]") !== null`,
    fixture: true,
    settle: 600,
  },
  {
    name: "start-again",
    path: "/products",
    block: true,
    ready: `document.querySelector("[data-testid=start-failed]") !== null`,
    fixture: true,
    thenHold: /\/api\/catalog/,
    run: (page, ctx) =>
      ctx.press(`[...document.querySelectorAll("button")].find((b) => b.textContent.includes("Try again"))`),
    after: `document.querySelector("[data-testid=starting]") !== null`,
    settle: 600,
  },
  {
    name: "failed-cell",
    path: "/products?view=table&cols=designator,model,parts.display,year&variants=apart",
    fail: /\/api\/cells\//,
    ready: `document.querySelector("[role=alert]") !== null`,
    fixture: true,
    settle: 600,
  },
  {
    name: "failed-product",
    path: "/products/RM-37",
    fail: /\/api\/products\/RM-37/,
    ready: `document.querySelector("[role=alert]") !== null`,
    settle: 600,
  },
  {
    name: "query-waits",
    path: "/products?view=table&q=parts.display~colour",
    hold: /\/api\/cells\//,
    ready: `document.querySelector("[data-testid=query-waits]") !== null`,
    fixture: true,
    settle: 600,
  },
  {
    name: "failed-query",
    path: "/products?view=table&q=parts.display~colour",
    fail: /\/api\/cells\//,
    ready: `document.querySelector("[data-testid=query-waits] [role=alert]") !== null`,
    fixture: true,
    settle: 600,
  },
  {
    name: "failed-search",
    path: `/products?view=search&q=${encodeURIComponent("parts.display~colour radio")}`,
    fail: /\/api\/cells\//,
    ready: `document.querySelector("[data-testid=search] [role=alert]") !== null`,
    fixture: true,
    settle: 600,
  },
  // the pointer on a menu's row, and the page's own controls in their states
  {
    name: "menu-settings-hover",
    path: "/",
    ready: OVERVIEW_READY,
    fixture: true,
    run: (page, ctx) => ctx.press(`document.querySelector("button[aria-label='Settings']")`),
    after: `document.querySelector("[role=menu]") !== null`,
    hover: `[...document.querySelectorAll("[role=menu] [role^=menuitem]")][1]`,
  },
  {
    name: "strip-settings",
    path: "/",
    ready: OVERVIEW_READY,
    fixture: true,
    strip: { sel: "button[aria-label='Settings']" },
  },
  {
    name: "strip-page-link",
    path: "/",
    ready: OVERVIEW_READY,
    fixture: true,
    strip: { sel: "nav[aria-label='Pages'] a:not([aria-current])", text: "Products" },
  },
  {
    name: "strip-pages-menu",
    path: "/",
    ready: OVERVIEW_READY,
    fixture: true,
    strip: { sel: "button", text: "Pages" },
  },
  { name: "strip-query", path: "/products", ready: LIST_READY, fixture: true, strip: { sel: "input[role=combobox]" } },
  {
    name: "strip-filters",
    path: "/products?view=table",
    ready: ROWS(3),
    fixture: true,
    strip: { sel: "button", text: "Filters" },
  },
  {
    name: "strip-view-segment",
    path: "/products",
    ready: CARDS(1),
    fixture: true,
    strip: { sel: "[data-view-choice=table]" },
  },
  {
    name: "strip-card",
    path: "/products",
    ready: CARDS(1),
    fixture: true,
    settle: 1200,
    strip: { sel: "[data-card] a" },
  },
  { name: "strip-row", path: "/products?view=table", ready: ROWS(3), fixture: true, strip: { sel: "[data-row] a" } },
  {
    // a primary button: the Columns dialog's Done
    name: "strip-done",
    path: "/products?view=table",
    ready: ROWS(3),
    fixture: true,
    run: unfolded(button("Columns…")),
    after: `document.querySelector("[data-testid=fields-dialog]") !== null`,
    settle: 700,
    strip: { sel: "[role=dialog] button", text: "Done" },
  },
];

/**
 * Shoots `views` at each width and mode with one pointer into `out`, from `base` (and `problems`, for the views that
 * need it). `look(page, entry)`, where given, runs on each page before its picture and may add to the entry. Returns
 * the number of views that failed.
 */
export async function shoot({
  base,
  problems = null,
  out,
  pointer = "mouse",
  widths = [1280],
  modes = ["dark", "light"],
  views = VIEWS,
  look = null,
}) {
  mkdirSync(out, { recursive: true });
  const log = join(out, "shots.jsonl");
  const browser = await launch({ args: ["--window-size=1440,900", "--hide-scrollbars", POINTERS[pointer]] });
  let failed = 0;
  try {
    const page = await openPage(browser.cdp, "about:blank", (line) => {
      if (/exception|console\.error/.test(line)) console.error(`  page: ${line}`);
    });
    // the status bar's time the same on every machine
    await page.send("Emulation.setTimezoneOverride", { timezoneId: "UTC" });
    await page.send("Fetch.enable", { patterns: [{ urlPattern: "*/api/*", requestStage: "Request" }] });
    let blocking = false;
    let failing = null;
    let holding = null;
    const held = [];
    browser.cdp.on((m) => {
      if (m.method !== "Fetch.requestPaused") return;
      const id = m.params.requestId;
      const url = m.params.request.url;
      if (holding !== null && holding.test(url)) {
        held.push(id);
        return;
      }
      const answer =
        blocking && /\/api\/(catalog|status)/.test(url)
          ? page.send("Fetch.failRequest", { requestId: id, errorReason: "ConnectionRefused" })
          : failing !== null && failing.test(url)
            ? page.send("Fetch.fulfillRequest", {
                requestId: id,
                responseCode: 500,
                responseHeaders: [{ name: "Content-Type", value: "application/json" }],
                body: Buffer.from(JSON.stringify({ error: "the server answered 500" })).toString("base64"),
              })
            : page.send("Fetch.continueRequest", { requestId: id });
      answer.catch(() => {});
    });
    // a tap, or a click where a tap took nothing
    let clickInstead = false;
    const ctx = {
      pointer,
      /** Presses the middle of an element; false when it is not on the page. */
      press: async (expression) => {
        const at = await page.eval(
          `(() => { const el = ${expression}; if (!el) return null; el.scrollIntoView({ block: "center", inline: "center" }); const r = el.getBoundingClientRect(); const v = visualViewport; return r.width > 0 && r.height > 0 ? { x: (r.left + r.width / 2 - v.offsetLeft) * v.scale, y: (r.top + r.height / 2 - v.offsetTop) * v.scale } : null; })()`,
        );
        if (at === null) return false;
        if (pointer === "finger" && !clickInstead) {
          await page.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
          await page.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        } else {
          await page.click(at.x, at.y);
        }
        return true;
      },
    };
    for (const width of widths) {
      const height = HEIGHT[width] ?? 900;
      const metrics = (h) =>
        page.send("Emulation.setDeviceMetricsOverride", {
          width,
          height: h,
          deviceScaleFactor: 1,
          mobile: pointer === "finger" && width <= 820,
        });
      if (pointer === "finger")
        await page.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      for (const mode of modes) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: mode }] });
        for (const v of views) {
          const file = `${v.name}__${width}__${pointer}__${mode}.png`;
          const entry = { view: v.name, width, pointer, mode, file, path: v.path, notes: [] };
          if (v.problems === true && problems === null) {
            entry.notes.push("no server over a catalog with problems (--problems)");
            console.log(`skipped ${file} (${entry.notes[0]})`);
            continue;
          }
          if (v.hover !== undefined && pointer === "finger") {
            console.log(`skipped ${file} (a finger hovers nothing)`);
            continue;
          }
          const url = (v.problems === true ? problems : base) + v.path;
          const ready = () =>
            until(() => page.eval(`document.readyState === "complete" && (${v.ready})`), 30000, `${v.name}: ready`);
          try {
            await metrics(height);
            // each view from a clean slate (no ticked set, no kept settings), in the mode the page keeps (`ngfxe.mode`)
            const fresh = `try { localStorage.clear(); sessionStorage.clear(); localStorage.setItem("ngfxe.mode", ${q(mode)}); } catch {}`;
            await page.eval(fresh).catch(() => {});
            blocking = v.block === true;
            failing = v.fail ?? null;
            holding = v.hold ?? null;
            await page.send("Page.navigate", { url });
            await ready().catch((e) => entry.notes.push(`not ready: ${e.message.split("\n")[0]}`));
            // a first visit to an origin keeps nothing yet: the mode set there, and the page again
            if ((await page.eval(`document.documentElement.dataset.mode`).catch(() => mode)) !== mode) {
              await page.eval(fresh).catch(() => {});
              await page.send("Page.navigate", { url });
              await ready().catch(() => {});
            }
            if (v.thenHold !== undefined) {
              blocking = false;
              holding = v.thenHold;
            }
            if (v.act !== undefined) await page.eval(v.act).catch(() => {});
            if (v.run !== undefined) {
              if ((await v.run(page, ctx)) === false) entry.notes.push("the control is not on screen at this size");
              else if (v.after !== undefined) {
                let shown = await until(() => page.eval(v.after), 8000, `${v.name}: after`).then(
                  () => true,
                  () => false,
                );
                if (!shown && pointer === "finger") {
                  clickInstead = true;
                  try {
                    await v.run(page, ctx);
                    shown = await until(() => page.eval(v.after), 5000, `${v.name}: after a click`).then(
                      () => true,
                      () => false,
                    );
                    if (shown) entry.notes.push("a tap showed nothing; opened with a click");
                  } finally {
                    clickInstead = false;
                  }
                }
                if (!shown) entry.notes.push("the action showed nothing");
              }
            }
            // the mouse off the page (a press leaves it on its control), or on the view's element
            if (pointer === "mouse") {
              const at =
                v.hover === undefined
                  ? null
                  : await page.eval(
                      `(() => { const el = ${v.hover}; if (!el) return null; const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : null; })()`,
                    );
              if (v.hover !== undefined && at === null) entry.notes.push("nothing to put the pointer on");
              await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at?.x ?? -1, y: at?.y ?? -1 });
            }
            await sleep(v.settle ?? 500);
            await until(() => page.eval(IMGS_DONE), 8000, "pictures").catch(() =>
              entry.notes.push("pictures still loading"),
            );
            const across =
              v.fits === undefined
                ? 0
                : await page.eval(
                    `[...document.querySelectorAll(${q(v.fits)})].map((t) => t.closest("[data-slot=table-box]") ?? t).filter((b) => b.scrollWidth - b.clientWidth > 1).length`,
                  );
            if (across > 0) entry.notes.push(`${v.fits}: scrolls across`);
            if (v.strip !== undefined) {
              const s = await stripFor(page, { finger: pointer === "finger", dpr: 1 }, v.strip.sel, v.strip.text ?? "");
              if (s === null) entry.notes.push("the control is not on screen at this size");
              else {
                writeFileSync(join(out, file), s.png);
                const said = { control: s.label, cells: s.cells, focusVisible: s.focus, checks: s.checks };
                writeFileSync(join(out, file.replace(/\.png$/, ".json")), JSON.stringify({ ...entry, ...said }));
                Object.assign(entry, said);
              }
              entry.ok = true;
            } else {
              if (v.tall === true) {
                // a press may have scrolled the page: the whole of it from its head, the window grown by what is still
                // scrolled out of sight (the bars above and below a scroller included) until nothing is
                await page.eval(
                  `document.querySelectorAll("main, main *").forEach((e) => e.scrollTo(0, 0)); scrollTo(0, 0)`,
                );
                entry.tall = height;
                for (let round = 0; round < 6; round++) {
                  const more = Math.ceil(await page.eval(OVERFLOW));
                  if (more <= 1 || entry.tall >= TALLEST) break;
                  entry.tall = Math.min(TALLEST, entry.tall + more);
                  await metrics(entry.tall);
                  await sleep(400);
                }
                await sleep(200);
                await until(() => page.eval(IMGS_DONE), 8000, "pictures").catch(() => {});
              }
              if (look !== null) await look(page, entry);
              const { data } = await page.send("Page.captureScreenshot", { format: "png" });
              writeFileSync(join(out, file), Buffer.from(data, "base64"));
              entry.ok = across === 0;
              if (across > 0) failed++;
            }
          } catch (e) {
            failed++;
            entry.ok = false;
            entry.notes.push(String(e.message ?? e).split("\n")[0]);
          } finally {
            blocking = false;
            failing = null;
            holding = null;
            for (const id of held.splice(0))
              await page.send("Fetch.continueRequest", { requestId: id }).catch(() => {});
            if (pointer === "mouse")
              await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 }).catch(() => {});
            for (const down of [true, false])
              await page.key({ key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 }, down).catch(() => {});
          }
          appendFileSync(log, `${JSON.stringify(entry)}\n`);
          console.log(
            `${entry.ok ? "ok" : "FAIL"} ${file}${entry.notes.length > 0 ? ` (${entry.notes.join("; ")})` : ""}`,
          );
        }
      }
    }
  } finally {
    await browser.close();
  }
  return failed;
}

if (process.argv[1] !== undefined && import.meta.filename === process.argv[1]) {
  const { values } = parseArgs({
    options: {
      url: { type: "string", default: "http://127.0.0.1:8460" },
      problems: { type: "string" },
      fixture: { type: "boolean", default: false },
      "fixture-dir": { type: "string", default: FIXTURE_DIR },
      out: { type: "string", default: "shots" },
      pointer: { type: "string", default: "mouse" },
      widths: { type: "string", default: "1280" },
      modes: { type: "string", default: "dark,light" },
      only: { type: "string", default: "" },
    },
  });
  if (!(values.pointer in POINTERS)) throw new Error(`--pointer: mouse or finger, not ${values.pointer}`);
  const only = values.only.split(",").filter((x) => x !== "");
  const views = VIEWS.filter((v) => (only.length > 0 ? only.includes(v.name) : !values.fixture || v.fixture === true));
  let base = values.url.replace(/\/$/, "");
  let served = null;
  if (values.fixture) {
    const { picturesOf, writeFixture } = await import("./fixture.ts");
    const { configOf } = await import("../server/config.ts");
    const { start } = await import("../server/main.ts");
    const dir = values["fixture-dir"];
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    const catalog = join(dir, "catalog");
    writeFixture(catalog, { examples: true });
    const config = configOf(["--catalog", catalog, "--pictures", picturesOf(catalog), "--port", "0", "--no-watch"], {});
    // read with the clock stood still: the reading's time is the status bar's
    served = { dir, server: await atTime(READ_AT, () => start(config, () => {})) };
    base = served.server.url.replace(/\/$/, "");
  }
  try {
    const failed = await shoot({
      base,
      problems: values.problems?.replace(/\/$/, "") ?? null,
      out: values.out,
      pointer: values.pointer,
      widths: values.widths.split(",").map(Number),
      modes: values.modes.split(","),
      views,
    });
    process.exitCode = failed === 0 ? 0 : 1;
  } finally {
    if (served !== null) {
      await served.server.stop();
      rmSync(served.dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  }
}

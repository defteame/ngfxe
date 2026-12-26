// SPDX-License-Identifier: MPL-2.0
// The catalog browser's main journey in headless Chrome (`npm run e2e`), driven with the mouse and the keyboard and
// read from what the page shows. Chrome runs over the DevTools Protocol (`tools/browser/cdp.mjs`: no npm package, a
// fresh profile removed after). Two servers start in this process on free ports: one over a copy of the test catalog with three
// drawn photos, one over the test catalog with the worked examples (`./examples.ts`). Never the live catalog, never a
// server that is already running.
//
//   npx vite build && node test/e2e.mjs [STEP…]
//
// The journey covers the lists (facets, chips, the query box, grouping, sorting, the gallery, the timeline, the side
// panel), Back and Forward with the scroll kept, a product type and an inventory item, compare and Select, a second tab following the compare
// set, a file edit showing without a reload (a product page's swapped whole), the server stopped and back, many pages
// in a row, the themes, and, over the worked examples, a phone's pages and the specification's facets, lanes, family and
// compare. Then a second Chrome, never beside the first, takes a phone's window under a finger. Each run ends with its
// requests and console: one index fetched a page load (the preloaded one), no address fetched twice in one reading, no
// console error or unused preload, and no request anywhere but the two servers.
//
// Each step prints one JSON line. A step on `KNOWN` is expected to fail, and passing fails the run; the exit code is 0
// when every other step passed.
import { existsSync, utimesSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { launch, openPage, until } from "../../../../../tools/browser/cdp.mjs";
import { configOf } from "../server/config.ts";
import { start } from "../server/main.ts";
import { addPhoto, cleanup, copyOfFixture, edit, examplesFixture, picturesOf, sharePhoto } from "./support.ts";

const here = fileURLToPath(new URL("..", import.meta.url));
if (!existsSync(join(here, "dist", "index.html"))) {
  console.error("the page is not built: run `npx vite build` first (`npm run e2e` does)");
  process.exit(2);
}
const only = parseArgs({ allowPositionals: true }).positionals;

// ---- the catalog and the server ----
const root = copyOfFixture();
addPhoto(root, "dct4/a100-za1", 300, 600);
addPhoto(root, "dct4/a200-za3", 280, 560);
addPhoto(root, "bb5/n10-ya100", 320, 640);
sharePhoto(root, "dct4/a110-za2", "ZA-1");
/** The first server's config, on `port` (0: a free one). */
const configAt = (port) =>
  configOf(["--catalog", root, "--pictures", picturesOf(root), "--port", String(port), "--poll", "150"], {});
let server = await start(configAt(0), () => {});
const base = server.url.replace(/\/$/, "");
// the worked examples on a second server: their product types would change the counts the first steps expect
const exampleCatalog = examplesFixture();
const examples = await start(
  configOf(["--catalog", exampleCatalog, "--pictures", picturesOf(exampleCatalog), "--port", "0", "--no-watch"], {}),
  () => {},
);
const exBase = examples.url.replace(/\/$/, "");

// ---- the browser: a mouse's, then a finger's ----
/** Each run's pointer: Chrome takes it from its command line (headless, it has none of its own). */
const POINTERS = {
  mouse: "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2",
  finger: "--blink-settings=primaryPointerType=2,availablePointerTypes=2,primaryHoverType=1,availableHoverTypes=1",
};
/** Each run's window. */
const WINDOWS = {
  mouse: { width: 1280, height: 720, mobile: false },
  finger: { width: 390, height: 844, mobile: true },
};
let pointer = "mouse";
let browser = null;
let page = null;
let problems = [];
/** The page's requests by id: the address, the document it was made for, the reading its answer names (else the
 *  server's as it was heard of), whether the browser's cache answered it, and whether it loaded the page itself. */
let requests = new Map();
/** The browser's tabs, id → address, including any a Ctrl-click opens. */
const tabs = new Map();

/** The reading of the server an address is on, when it is asked. */
const readingOf = (url) =>
  url.startsWith(exBase)
    ? `examples ${examples.catalog.current.index.reading}`
    : url.startsWith(base)
      ? server.catalog.current.index.reading
      : "";

async function openBrowser(kind) {
  pointer = kind;
  problems = [];
  requests = new Map();
  const { width, height } = WINDOWS[kind];
  browser = await launch({ args: [`--window-size=${width},${height}`, POINTERS[kind]] });
  browser.cdp.on((m) => {
    // Chrome's own warning, not the page's: a preload that no fetch took
    if (m.method === "Log.entryAdded" && /preloaded using link preload/.test(m.params.entry.text)) {
      problems.push(`preload: ${m.params.entry.text}`);
    }
    if (m.method === "Network.requestWillBeSent" && !requests.has(m.params.requestId)) {
      const { url } = m.params.request;
      requests.set(m.params.requestId, {
        url,
        type: m.params.type,
        loader: m.params.loaderId,
        reading: readingOf(url),
        cached: false,
        page: false,
      });
    }
    if (m.method === "Network.requestServedFromCache") {
      const r = requests.get(m.params.requestId);
      if (r !== undefined) r.cached = true;
    }
    if (m.method === "Network.responseReceived") {
      const { fromDiskCache, fromPrefetchCache, fromServiceWorker, mimeType } = m.params.response;
      const r = requests.get(m.params.requestId);
      if (r !== undefined && (fromDiskCache || fromPrefetchCache || fromServiceWorker)) r.cached = true;
      if (r !== undefined && m.params.type === "Document" && mimeType === "text/html") r.page = true;
      // this process hears of a request after Chrome sent it, and the server may have read the catalog again between
      const [, answered] =
        Object.entries(m.params.response.headers).find(([k]) => k.toLowerCase() === "catalog-reading") ?? [];
      if (r !== undefined && answered !== undefined)
        r.reading = r.url.startsWith(exBase) ? `examples ${answered}` : answered;
    }
    if (
      (m.method === "Target.targetCreated" || m.method === "Target.targetInfoChanged") &&
      m.params.targetInfo.type === "page"
    ) {
      tabs.set(m.params.targetInfo.targetId, m.params.targetInfo.url);
    }
  });
  await browser.cdp.send("Target.setDiscoverTargets", { discover: true });
  page = await openPage(browser.cdp, "about:blank", (line) => {
    if (/^exception|^console\.error/.test(line)) problems.push(line);
  });
  await page.send("Network.enable");
  await page.send("Log.enable");
  await setWindow(WINDOWS[kind]);
  if (kind === "finger") await page.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
}

/** Sizes the page's window. */
async function setWindow({ width, height, mobile = false }) {
  await page.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile });
}

const js = (value) => JSON.stringify(value);
/** Waits until a page expression is truthy and returns its value. */
const wait = (expression, what, ms = 15000) => until(() => page.eval(expression), ms, what ?? expression);
const go = async (path, at = base) => {
  await page.send("Page.navigate", { url: at + path });
  await wait(
    `document.querySelector("[data-testid=status]") !== null || document.querySelector("main") !== null`,
    `${path}: the page`,
  );
};
/** The middle of the element an expression gives, in window coordinates, after scrolling it into view. Input events
 *  take the visual viewport's coordinates, which on a phone's page wider than its window are panned and scaled. */
const middleOf = (expression, what) =>
  wait(
    `(() => { const el = ${expression}; if (!el) return null; el.scrollIntoView({ block: "center", inline: "center" }); const r = el.getBoundingClientRect(); const v = visualViewport; return r.width > 0 ? { x: (r.left + r.width / 2 - v.offsetLeft) * v.scale, y: (r.top + r.height / 2 - v.offsetTop) * v.scale } : null; })()`,
    what ?? expression,
  );
/** Scrolls the element an expression gives into view and clicks its middle with the mouse, or taps it with a finger. */
async function click(expression, what) {
  const at = await middleOf(expression, what);
  if (pointer === "finger") {
    await page.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y }] });
    await page.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else {
    await page.click(at.x, at.y);
  }
}
const sel = (selector) => `document.querySelector(${js(selector)})`;
/** The photos, year by year: the gallery of the pictured types, which the steps on Select and Compare open by name
 *  (the list's bare address opens DCT-4, year by year). */
const PHOTOS = "/products?q=has:photo&view=gallery&group=year";
/** An expression for the first element matching `selector` whose text starts with `text`. */
const withText = (selector, text) =>
  `[...document.querySelectorAll(${js(selector)})].find((el) => el.textContent.trim().startsWith(${js(text)}))`;
const type = (text) => page.send("Input.insertText", { text });
const press = async (key, code = key, vk = 0) => {
  for (const down of [true, false]) await page.key({ key, code, windowsVirtualKeyCode: vk }, down);
};
const count = () => page.eval(`document.querySelector("[data-testid=count]")?.textContent ?? ""`);
/** Chooses `value` in the select marked `data-select=<name>`, as its own picker does: the value, then a change. */
const choose = (name, value) =>
  page.eval(
    `(() => { const s = document.querySelector("select[data-select=${name}]"); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(s, ${js(value)}); s.dispatchEvent(new Event("change", { bubbles: true })); })()`,
  );
const rowIds = () => page.eval(`[...document.querySelectorAll("[data-row]")].map((r) => r.dataset.row)`);
/** The address as a person reads it, decoded (a `+` in the query is a space). */
const location = () => page.eval(`location.pathname + decodeURIComponent(location.search.replaceAll("+", " "))`);
function expect(actual, wanted, what) {
  const same = js(actual) === js(wanted);
  if (!same) throw new Error(`${what}: expected ${js(wanted)}, found ${js(actual)}`);
}
function expectMatch(actual, pattern, what) {
  if (!pattern.test(String(actual))) throw new Error(`${what}: expected ${pattern}, found ${js(actual)}`);
}
/** The cards' layout: their distinct heights (one when all are as tall) and any line that overflows its card. */
const CARDS = `(() => {
  const cards = [...document.querySelectorAll("[data-card]")];
  const out = [];
  for (const c of cards) {
    const r = c.getBoundingClientRect();
    for (const l of c.querySelectorAll("[data-line]")) {
      const b = l.getBoundingClientRect();
      if (b.top < r.top - 0.5 || b.bottom > r.bottom + 0.5 || b.right > r.right + 0.5) out.push(c.dataset.card + ":" + l.dataset.line);
    }
  }
  return {
    heights: [...new Set(cards.map((c) => Math.round(c.getBoundingClientRect().height)))],
    lines: cards[0]?.querySelectorAll("[data-line]").length ?? 0,
    out,
  };
})()`;

/** A phone's page has loaded: its head, and every gallery picture decoded. */
const PHONE_READY = `(document.querySelector("[data-testid=spec]") !== null || document.querySelector("[data-testid=unwritten]") !== null) && document.querySelectorAll("[data-testid=gallery] img").length > 0 && [...document.querySelectorAll("[data-testid=gallery] img")].every((i) => i.complete && i.naturalWidth > 0)`;

/** Where the element an expression gives is, and whether it is wholly inside the window and `within`'s box. The window
 *  is the visual viewport: on a phone it may be panned or zoomed over the layout's. */
const placeOf = (expression, within = "null") =>
  page.eval(`(() => {
    const el = ${expression};
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const v = visualViewport;
    const screen = { left: v.offsetLeft, top: v.offsetTop, right: v.offsetLeft + v.width, bottom: v.offsetTop + v.height };
    const box = ${within}?.getBoundingClientRect() ?? screen;
    const inside = (b) => r.left >= b.left - 0.5 && r.top >= b.top - 0.5 && r.right <= b.right + 0.5 && r.bottom <= b.bottom + 0.5;
    return { left: Math.round(r.left), right: Math.round(r.right), top: Math.round(r.top), width: Math.round(r.width), on: r.width > 0 && r.height > 0 && inside(screen) && inside(box) };
  })()`);

/** Whether a finite animation on the clock is running: a sheet sliding in, a dialog growing (a scroll's fade runs on its
 *  scroll's timeline, never ending). */
const MOVING = `document.getAnimations().some((a) => a.timeline instanceof DocumentTimeline && a.playState === "running" && a.effect?.getComputedTiming().endTime !== Infinity)`;

/** Where an overlay is once it has come in (no animation running, on screen, and where it stood a moment before), else
 *  as it last stood. */
async function settled(expression) {
  let last = null;
  try {
    await until(
      async () => {
        const before = last;
        last = await placeOf(expression);
        return last?.on === true && js(last) === js(before) && !(await page.eval(MOVING));
      },
      3000,
      "on screen",
    );
  } catch {
    // said by the caller, with where it stood
  }
  return last;
}

/** Loads `path` in a second tab with the page's own scripts held back (answered empty), and reads `expression` there
 *  once the document has loaded: what the page shows before its module runs. The tab's requests are not the run's. */
async function withoutModule(path, expression) {
  const second = await openPage(browser.cdp, "about:blank");
  const held = (m) => {
    if (m.method !== "Fetch.requestPaused" || m.sessionId !== second.sessionId) return;
    second
      .send("Fetch.fulfillRequest", {
        requestId: m.params.requestId,
        responseCode: 200,
        responseHeaders: [{ name: "Content-Type", value: "text/javascript" }],
        body: "",
      })
      .catch(() => {});
  };
  const unhear = browser.cdp.on(held);
  try {
    await second.send("Fetch.enable", { patterns: [{ urlPattern: `${base}/assets/*.js`, requestStage: "Request" }] });
    await second.send("Page.navigate", { url: base + path });
    await until(() => second.eval(`document.readyState === "complete"`), 15000, `${path}: loaded without its module`);
    return await second.eval(expression);
  } finally {
    unhear();
    await browser.cdp.send("Target.closeTarget", { targetId: second.targetId }).catch(() => {});
  }
}

/** Opens a page with two product types in the comparison, so the top bar holds all it can. */
async function comparing(path) {
  await go("/");
  await page.eval(`window.localStorage.setItem("ngfxe.catalog.compare", '["ZA-1","ZA-2"]')`);
  await go(path);
}

/** The checks of a narrow window, the same for the mouse and a finger. */
const NARROW = {
  /** Every page link is on screen, in the top bar or in its Pages menu. */
  async links() {
    await comparing("/products?view=table");
    await wait(`${sel("[data-top-bar]")} !== null`, "the top bar");
    const names = ["Overview", "Products", "Hardware", "Sources", "Problems"];
    const menu = `[...document.querySelectorAll("[data-top-bar] button")].find((b) => b.offsetWidth > 0 && b.textContent.trim().startsWith("Pages"))`;
    // the links in the bar, inside its scrolling box; or the Pages menu's items
    let scope = "[data-top-bar] a";
    let within = sel("[data-top-bar] nav");
    if (await page.eval(`!!${menu}`)) {
      await click(menu, "the Pages menu");
      await wait(`document.querySelector("[role=menu]") !== null`, "the Pages menu open");
      await settled(sel("[role=menu]"));
      scope = "[role=menu] a, [role=menu] [role=menuitem], [role=menu] [role=menuitemradio]";
      within = "null";
    }
    const places = {};
    for (const name of names) places[name] = await placeOf(withText(scope, name), within);
    await press("Escape", "Escape", 27);
    const off = names.filter((n) => places[n]?.on !== true);
    if (off.length > 0) throw new Error(`not on screen: ${off.join(", ")}: ${js(places)}`);
    return { places };
  },

  /** Settings is on screen and opens on screen. */
  async settings() {
    await comparing("/");
    const button = `[...document.querySelectorAll("[data-top-bar] button")].find((b) => /^(Settings|Theme)/.test(b.getAttribute("aria-label") ?? ""))`;
    const place = await placeOf(button);
    if (place?.on !== true) throw new Error(`the Settings button is not on screen: ${js(place)}`);
    await click(button, "Settings");
    await wait(`document.querySelector("[role=menu]") !== null`, "the Settings menu open", 5000);
    // where it stands still: under a finger an action sheet, sliding in from the window's foot
    const menu = await settled(sel("[role=menu]"));
    await press("Escape", "Escape", 27);
    if (menu?.on !== true) throw new Error(`the Settings menu is not on screen: ${js(menu)}`);
    return { button: place, menu };
  },

  /** The facets are on screen, or a Filters control shows them. */
  async facets() {
    await go("/products?view=table");
    await wait(`document.querySelectorAll("[data-row-id]").length > 0`, "the rows");
    const docked = await placeOf(sel("[data-testid=facets]"));
    if (docked?.on === true && docked.width >= 160) return { docked };
    const filters = withText("button", "Filters");
    if (!(await page.eval(`!!${filters}`)))
      throw new Error(`the facets are off screen and nothing opens them: ${js(docked)}`);
    await click(filters, "Filters");
    await wait(`document.querySelector("[data-facet]") !== null`, "the facets shown");
    const shown = await settled(sel("[data-facet]"));
    await press("Escape", "Escape", 27);
    if (shown?.on !== true) throw new Error(`the facets open off screen: ${js(shown)}`);
    return { shown };
  },

  /** The side panel opens as a sheet on screen, and Escape closes it. */
  async panel() {
    await go("/products?view=table");
    await click(`document.querySelector("[data-row='ZA-1'] a[href='/products/ZA-1']")`, "the row's link");
    await wait(`${sel("[role=dialog] [data-testid=panel-product]")} !== null`, "the panel as a sheet");
    const sheet = await settled(`document.querySelector("[role=dialog]")`);
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=panel]")} === null`, "the sheet closed");
    if (sheet?.on !== true) throw new Error(`the panel's sheet is off screen: ${js(sheet)}`);
    return { sheet };
  },

  /** The palette's hint opens the palette on screen. */
  async palette() {
    await go("/");
    await click(sel("[data-top-bar] [data-palette-hint]"), "the palette's hint");
    await wait(`document.querySelector("[role=dialog] [cmdk-input]") !== null`, "the palette");
    const palette = await settled(`document.querySelector("[role=dialog]")`);
    await press("Escape", "Escape", 27);
    await wait(`document.querySelector("[role=dialog]") === null`, "the palette closed");
    if (palette?.on !== true) throw new Error(`the palette is off screen: ${js(palette)}`);
    return { palette };
  },

  /** Back from a product type's page puts the list back as it was: its filters and its scroll. */
  async backToList() {
    // the rows with their pictures, so the list scrolls in any window
    await go("/products?view=table&variants=apart&f.generation=dct4&pictures=1");
    const list = sel("[data-scroller=list]");
    await wait(`${list} !== null && ${list}.scrollHeight > ${list}.clientHeight + 60`, "a list that scrolls");
    await page.eval(`${list}.scrollTop = 80`);
    const link = `[...document.querySelectorAll("[data-row] a[href^='/products/']")].find((a) => { const r = a.getBoundingClientRect(); const l = ${list}.getBoundingClientRect(); return r.top > l.top + 40 && r.bottom < l.bottom; })`;
    await click(link, "a row's link in view");
    await wait(`${sel("[data-testid=open-as-page]")} !== null`, "the panel");
    await settled(sel("[data-testid=open-as-page]"));
    const top = await page.eval(`${list}.scrollTop`);
    await click(sel("[data-testid=open-as-page]"), "Open page");
    await wait(`${sel("[data-testid=product]")} !== null`, "the page");
    await page.eval(`history.back()`);
    await wait(`${list} !== null && ${list}.scrollTop === ${top}`, "the list's scroll back", 5000);
    expectMatch(await location(), /f\.generation=dct4/, "the filter kept");
    await page.eval(`history.back()`);
    await wait(`${sel("[data-testid=panel]")} === null`, "the panel closed");
    return { top };
  },

  /** Nothing in the top bar runs past its edge, and no page runs past the window or its scrollers' edges (`main`'s,
   *  the panel's, the facets'); a list's own scroller may scroll across. */
  async topBar() {
    await comparing("/");
    const bar = await wait(
      `(() => { const b = document.querySelector("[data-top-bar]"); return b ? { scroll: b.scrollWidth, client: b.clientWidth } : null; })()`,
      "the top bar",
    );
    if (bar.scroll > bar.client) throw new Error(`the top bar runs ${bar.scroll - bar.client} px past its edge`);
    // nor does one of its controls lie over the next
    const overlaps = await page.eval(`(() => {
      const shown = [...document.querySelectorAll("[data-top-bar] h1 a, [data-top-bar] button, [data-top-bar] nav a")]
        .map((e) => ({ name: e.getAttribute("aria-label") ?? e.textContent.trim(), r: e.getBoundingClientRect() }))
        .filter((c) => c.r.width > 0)
        .sort((a, b) => a.r.left - b.r.left);
      return shown.slice(1).flatMap((c, i) => (c.r.left < shown[i].r.right - 0.5 ? [shown[i].name + " / " + c.name] : []));
    })()`);
    if (overlaps.length > 0) throw new Error(`the top bar's controls overlap: ${js(overlaps)}`);
    const wide = [];
    for (const [path, ready] of [
      ["/", "main [data-page-title]"],
      ["/products?view=table", "[data-row-id]"],
      ["/products/ZA-1", "details[data-section]"],
      ["/compare?ids=ZA-1,ZA-2", "[data-testid=compare]"],
      ["/hardware", "[data-row-id]"],
      ["/hardware?part=kinds", "main table"],
      ["/hardware?part=families", "main table"],
    ]) {
      await go(path);
      await wait(`document.querySelector(${js(ready)}) !== null`, `${path}: drawn`);
      const over = await page.eval(`(() => {
        const over = [];
        const root = document.documentElement;
        if (root.scrollWidth > root.clientWidth) over.push({ box: "window", by: root.scrollWidth - root.clientWidth });
        for (const el of document.querySelectorAll("[data-scroller]")) {
          const by = el.scrollWidth - el.clientWidth;
          if (el.dataset.scroller !== "list" && by > 0) over.push({ box: el.dataset.scroller, by });
        }
        return over;
      })()`);
      if (over.length > 0) wide.push({ path, over });
    }
    if (wide.length > 0) throw new Error(`wider than its box: ${js(wide)}`);
    return bar;
  },

  /** The four views' names fit their row down to a 320 px window: no segment past its track, no name past its segment,
   *  the longest one chosen (stronger words are wider). */
  async views() {
    const { width: usual, height, mobile } = WINDOWS[pointer];
    const wrong = [];
    try {
      for (const width of [320, 344, 360, 375, 390]) {
        await setWindow({ width, height, mobile });
        await go("/products?view=search&q=radio");
        const over = await wait(
          `(() => { const t = ${sel("[role=radiogroup][aria-label=View]")}; if (t?.querySelector("[aria-checked=true]")?.textContent !== "Sentences") return null; const end = t.getBoundingClientRect(); return [...t.children].flatMap((s) => { const r = s.getBoundingClientRect(); const words = document.createRange(); words.selectNodeContents(s); const w = words.getBoundingClientRect(); return r.right > end.right + 0.5 || w.left < r.left + 2 || w.right > r.right - 2 ? [s.textContent] : []; }); })()`,
          `${width}: the views`,
        );
        if (over.length > 0) wrong.push({ width, over });
      }
    } finally {
      await setWindow({ width: usual, height, mobile });
    }
    if (wrong.length > 0) throw new Error(`a view's name runs past its segment: ${js(wrong)}`);
  },
};

/** The reading pages' checks, the same for the mouse and a finger. */
const READING = {
  /** A product type's tabs, its viewer by its buttons and Escape, and the next product type. */
  async product() {
    await go("/products/RH-20", exBase);
    await wait(PHONE_READY, "the 6220's page, its pictures drawn");
    expect(
      await page.eval(`${sel("[data-testid=gallery-lead] img")}.getAttribute("fetchpriority")`),
      "high",
      "the lead picture fetched first",
    );
    await click(sel("[role=tab][data-tab=hardware]"), "the Hardware tab");
    await wait(
      `location.search === "?tab=hardware" && ${sel("[role=tab][data-tab=hardware]")}.getAttribute("aria-selected") === "true"`,
      "the Hardware tab chosen",
    );
    await click(sel("[data-testid=gallery-lead]"), "the lead picture");
    await wait(`${sel("[data-testid=viewer] img")}?.naturalWidth > 0`, "the viewer");
    await settled(sel("[role=dialog]"));
    const first = await page.eval(`${sel("[data-testid=viewer]")}.dataset.picture`);
    await click(sel("[role=dialog] button[aria-label='Next picture']"), "Next picture");
    await wait(`${sel("[data-testid=viewer]")}?.dataset.picture !== ${js(first)}`, "the next picture");
    const viewer = await placeOf(sel("[role=dialog]"));
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=viewer]")} === null`, "Escape closed it");
    await wait(`document.querySelector("[data-slot=dialog-overlay]") === null`, "its scrim gone");
    if (viewer?.on !== true) throw new Error(`the viewer is not on screen: ${js(viewer)}`);
    await click(sel("[data-testid=next]"), "the next product type");
    await wait(`${sel("[data-testid=product]")}?.dataset.product === "RM-409"`, "RM-409's page");
    return { first, viewer };
  },

  /** A model's family: its types, its line, nothing wider than the window, no table scrolling across. */
  async family() {
    await go("/products/RM-417/family", exBase);
    await wait(`document.querySelectorAll("[data-testid=types] [data-type]").length === 2`, "the model's types");
    const overflow = await page.eval(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
    expect(overflow, 0, "nothing wider than the window");
    const across = await page.eval(
      `[...document.querySelectorAll("main [data-slot=table-box]")].filter((b) => b.scrollWidth - b.clientWidth > 1).length`,
    );
    expect(across, 0, "no table scrolling across");
    expect(
      await page.eval(`[...document.querySelectorAll("[data-testid=line] [data-model]")].map((m) => m.dataset.model)`),
      ["RM-409"],
      "its line",
    );
    return { overflow };
  },

  /** The hardware's tabs, and an item's carriers, one opened in the side panel. */
  async hardware() {
    await go("/hardware");
    await wait(`document.querySelectorAll("[data-row-id]").length > 0`, "the items");
    await click(sel("[role=tab][data-part=kinds]"), "the Kinds tab");
    await wait(`location.search === "?part=kinds" && ${sel("[data-kind=rf]")} !== null`, "the kinds");
    await go("/hardware/rf-alpha");
    await wait(`document.querySelectorAll("[data-testid=carriers] [data-row]").length === 3`, "its three carriers");
    await click(sel("[data-testid=carriers] [data-row='ZA-1'] a[href='/products/ZA-1']"), "a carrier");
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "ZA-1"`, "the carrier in the panel");
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=panel]")} === null`, "the panel closed");
    return {};
  },

  /** Three added from their pages, one moved by its menu and one removed, then the rows that differ alone. */
  async compare() {
    await go("/");
    await page.eval(`window.localStorage.removeItem("ngfxe.catalog.compare")`);
    for (const id of ["ZA-1", "ZA-2", "ZA-3"]) {
      await go(`/products/${id}`);
      await click(withText("[data-testid=phone-head] button", "Add to comparison"), `${id}: Add to comparison`);
      await wait(
        `${withText("[data-testid=phone-head] button", "In the comparison")}?.getAttribute("aria-pressed") === "true"`,
        `${id} added`,
      );
    }
    await go("/compare");
    await wait(`location.search === "?ids=ZA-1,ZA-2,ZA-3"`, "the comparison of the three");
    const choose = async (id, item) => {
      await click(sel(`[data-handle='${id}']`), `${id}'s menu`);
      await wait(`${withText("[role=menuitem]", item)} !== undefined`, `${item} offered`);
      await settled(withText("[role=menuitem]", item));
      await click(withText("[role=menuitem]", item), item);
      // the menu gone, so the next one's items are the only ones
      await wait(`document.querySelector("[role=menu], [role=menuitem]") === null`, "the menu closed");
    };
    await choose("ZA-3", "Move earlier");
    await wait(`location.search === "?ids=ZA-1,ZA-3,ZA-2"`, "ZA-3 moved earlier");
    await choose("ZA-1", "Remove from comparison");
    await wait(`location.search === "?ids=ZA-3,ZA-2"`, "ZA-1 removed");
    expect(await page.eval(`window.localStorage.getItem("ngfxe.catalog.compare")`), '["ZA-3","ZA-2"]', "the set");
    await click(withText("button", "Only rows that differ"), "Only rows that differ");
    await wait(
      `document.querySelectorAll("tr[data-differs=false]").length === 0 && document.querySelectorAll("tr[data-differs=true]").length > 0`,
      "the rows that differ alone",
    );
    const overflow = await page.eval(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
    expect(overflow, 0, "the table scrolls in its own box");
    return { overflow };
  },

  /** The types whose specification is not written, named over the table and whole in the window. */
  async unwritten() {
    await go("/compare?ids=ZC-5,ZD-7");
    const box = await wait(
      `(() => { const r = ${sel("[data-testid=unwritten]")}?.getBoundingClientRect(); return r === undefined ? null : { left: r.left, right: r.right, width: document.documentElement.clientWidth }; })()`,
      "the note",
    );
    if (box.left < 0 || box.right > box.width) throw new Error(`the note is cut off: ${js(box)}`);
    expect(
      await page.eval(`${sel("[data-testid=compare-table]")}.contains(${sel("[data-testid=unwritten]")})`),
      false,
      "outside the table's scroll",
    );
    return { box };
  },

  /** An overview's bar opens the list it counts. */
  async overview() {
    await go("/");
    // in each chart, a bar's length is in proportion to its count, give or take a pixel and a half
    const charts = await wait(
      `(() => { const charts = [...new Set([...document.querySelectorAll("[data-bar]")].map((x) => x.closest("ul")))].map((ul) => [...ul.querySelectorAll("[data-bar]")].map((x) => ({ value: Number(x.dataset.bar), width: x.getBoundingClientRect().width })).filter((x) => x.value > 0)); return charts.length > 1 ? charts : null; })()`,
      "the charts",
    );
    const off = charts.flatMap((bars) => {
      const largest = bars.reduce((a, b) => (b.value > a.value ? b : a));
      return bars.filter((b) => Math.abs(b.width - (largest.width * b.value) / largest.value) > 1.5);
    });
    if (off.length > 0) throw new Error(`bars out of proportion to their counts: ${js(off)}`);
    await click(sel("a[href='/products?f.family=upp']"), "the UPP bar");
    await wait(`location.pathname === "/products"`, "the list");
    expect(await location(), "/products?f.family=upp", "the bar's address");
    return {};
  },

  /** A source's address scrolls to its entry and focuses it. */
  async source() {
    await go("/sources#census%3Afixture");
    await wait(`document.activeElement?.id === "census:fixture"`, "the entry focused");
    const place = await placeOf(`document.activeElement`);
    if (place?.on !== true) throw new Error(`the entry is not on screen: ${js(place)}`);
    return { place };
  },

  /** A file that cannot be read is an error on the Problems page, and gone once mended. */
  async problems() {
    const later = (ms) => {
      const t = new Date(Date.now() + ms);
      utimesSync(join(root, "dct4/a100-za1/facts.yaml"), t, t);
    };
    edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', "model: A100");
    later(30000);
    try {
      await go("/problems");
      const level = await wait(
        `document.querySelector("[data-problems=unreadable] [data-level=error] [data-tone=error]")?.textContent`,
        "the error, its badge",
      );
      expect(level, "Error", "its level in words");
      const overflow = await page.eval(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
      expect(overflow, 0, "nothing wider than the window");
      return { level };
    } finally {
      edit(root, "dct4/a100-za1/facts.yaml", "model: A100", 'model: "A100"');
      later(35000);
      await wait(`document.querySelector("[data-testid=problems]")?.textContent.includes("No problems")`, "mended");
    }
  },
};

/** Runs a check in a window of `width` × `height`, then puts the journey's window back. */
async function inWindow(width, height, check) {
  await setWindow({ width, height });
  try {
    return await check();
  } finally {
    await setWindow(WINDOWS[pointer]);
  }
}

// ---- the journey ----
const STEPS = {
  async overview() {
    await go("/");
    await wait(`!!${withText("a", "Product types")}`, "the overview's tiles");
    expectMatch(
      await page.eval(`${withText("a", "Product types")}.textContent`),
      /Product types\s*12/,
      "the product types' tile",
    );
    // a bar is a link to the list filtered to what it counts
    await click(`document.querySelector("a[href='/products?f.family=upp']")`, "the family bar");
    await wait(`location.pathname === "/products"`);
    expect(await location(), "/products?f.family=upp", "the bar's address");
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("5 of")`, "the filtered count");
    // the A110 (ZA-2) inherits the A100's account, so it folds under it: one row per model
    expect(await rowIds(), ["ZA-1", "ZA-3", "ZC-5", "ZD-7"], "the UPP product types, a model a row");
    return { count: await count() };
  },

  async facets() {
    await go("/products?f.family=upp");
    // a second facet narrows the list; the first facet's counts ignore its own tick
    await click(
      `${sel("[data-facet=radio]")} && ${withText("[data-facet=radio] label", "GSM")}?.closest("[data-value]").querySelector("[role=checkbox]")`,
      "the radio facet's `GSM`",
    );
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("4 of")`, "the count with two facets");
    expect(await location(), "/products?f.family=upp&f.radio=gsm", "two facets in the address");
    expect(await rowIds(), ["ZA-1", "ZA-3", "ZC-5"], "UPP and GSM");
    const families = await page.eval(
      `[...document.querySelectorAll("[data-facet=family] label")].map((l) => l.textContent.trim() + " " + l.closest("[data-value]").querySelector("[data-count]").textContent)`,
    );
    expect(
      families,
      ["UPP 4", "RAP 2", "MAD 1", "TIKU 1", "unknown 1"],
      "the family facet's counts, without its own tick",
    );
    // a value excluded ("not")
    await page.eval(
      `(() => { const row = ${withText("[data-facet='hw.pmic'] label", "POW-E")}.closest("[data-value]"); row.querySelector("button[aria-pressed]").click(); })()`,
    );
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("3 of")`, "the count with a not");
    // the address lists the facets in field order, whichever was clicked first
    expect(await location(), "/products?f.family=upp&x.hw.pmic=pow-e&f.radio=gsm", "the not in the address");
    await click(`${withText("[data-chip]", "not PMICs")}?.querySelector("button")`, "the chip's ×");
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("4 of")`, "the count without the not");
    // a facet's summary takes Enter (its keypress, as a person's key makes): the folded UI facet opens, then folds
    await page.eval(`${sel("[data-facet=ui] summary")}.focus()`);
    for (const open of ["true", "false"]) {
      for (const down of [true, false])
        await page.key(
          { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, ...(down ? { text: "\r" } : {}) },
          down,
        );
      await wait(`${sel("[data-facet=ui]")}.dataset.open === "${open}"`, `Enter: the UI facet open ${open}`);
    }
    return { families };
  },

  async "a tick moves nothing in the panel, and its chip unticks it"() {
    // a tick far down the panel adds a chip and moves nothing: not the value, its facet or the panel's scroll
    await go("/products?view=table");
    await wait(`document.querySelectorAll("[data-facet]").length > 10`, "the facets");
    const PANEL = `(() => {
      const scroller = document.querySelector("[data-testid=facets]");
      const value = document.querySelector("[data-facet='hw.pmic'] [data-value='ret']");
      return {
        scroll: Math.round(scroller.scrollTop),
        top: Math.round(value.getBoundingClientRect().top),
        facets: [...document.querySelectorAll("[data-facet]")].map((f) => f.dataset.facet).join(","),
        values: [...document.querySelectorAll("[data-facet='hw.pmic'] [data-value]")].map((v) => v.dataset.value).join(","),
        ticked: value.querySelector("[role=checkbox]").ariaChecked === "true",
      };
    })()`;
    // the PMIC facet's second value, near the panel's foot, so the panel must scroll to it
    const box = `${sel("[data-facet='hw.pmic'] [data-value='ret'] [role=checkbox]")}`;
    const at = await middleOf(box, "the PMIC facet's second value");
    const before = await page.eval(PANEL);
    if (before.scroll === 0) throw new Error("the panel is not scrolled: the value is not far enough down");
    await page.click(at.x, at.y);
    await wait(`${sel("[data-chip='f.hw.pmic.ret']")} !== null`, "the chip of the value ticked");
    const after = await page.eval(PANEL);
    expect(after, { ...before, ticked: true }, "the panel after the tick: the same scroll, place and orders");
    expect(
      await page.eval(`${sel("[data-chip='f.hw.pmic.ret']")}.textContent`),
      "PMICs: RET and TAH",
      "the chip says the facet and the value",
    );
    expect(await location(), "/products?f.hw.pmic=ret", "the tick in the address");
    // the chip's button unticks it, and the panel is still where it was
    await click(`${sel("[data-chip='f.hw.pmic.ret'] button")}`, "the chip's button");
    await wait(
      `${sel("[data-chip='f.hw.pmic.ret']")} === null && ${box}.ariaChecked === "false"`,
      "the value unticked",
    );
    expect(await page.eval(PANEL), before, "the panel after the chip's button");
    expect(await location(), "/products?view=table", "nothing in the address but the table");
    return { panel: { scroll: before.scroll, top: before.top } };
  },

  async "a term's chip edits the query, and Remove all"() {
    // a typed term is a chip; its button takes it out of the box's text
    await go("/products?view=table");
    await click(sel("input[role=combobox]"), "the query box");
    await type("has:camera year>=2003");
    await wait(`${sel("[data-chip^='q.']")} !== null`, "the query's chips");
    const terms = await page.eval(
      `[...document.querySelectorAll("[data-chip^='q.']")].map((c) => c.textContent).join(" | ")`,
    );
    expect(terms, "has: camera | Year ≥ 2003", "a chip a term, in words");
    await click(
      `[...document.querySelectorAll("[data-chip^='q.']")].find((c) => c.textContent === "has: camera")?.querySelector("button")`,
      "the term's button",
    );
    await wait(`document.querySelector("input[role=combobox]").value === "year>=2003"`, "the term out of the box");
    // three more filters by the mouse; Remove all takes all four off
    await click(
      `${withText("[data-facet=radio] label", "GSM")}?.closest("[data-value]").querySelector("[role=checkbox]")`,
      "the radio facet's `GSM`",
    );
    await click(
      `${withText("[data-facet=family] label", "RAP")}?.closest("[data-value]").querySelector("button[aria-pressed]")`,
      "the family facet's not RAP",
    );
    await click(sel("input[aria-label='Year: to']"), "the year's upper end");
    await type("2006");
    await wait(`document.querySelectorAll("[data-chip]").length === 4`, "four chips");
    const four = await page.eval(`[...document.querySelectorAll("[data-chip]")].map((c) => c.textContent)`);
    expect(four, ["not Family: RAP", "Radio: GSM", "Year: … – 2006", "Year ≥ 2003"], "the four chips, in order");
    await click(sel("[data-testid=remove-all]"), "Remove all");
    await wait(`document.querySelector("[data-testid=filters]") === null`, "no chip");
    expect(await location(), "/products?view=table", "no filter in the address: the table");
    expect(await page.eval(`document.querySelector("input[role=combobox]").value`), "", "the box empty");
    return { terms, four };
  },

  async "the chips in a narrow window"() {
    // the chips wrap inside the list's column
    await page.send("Emulation.setDeviceMetricsOverride", {
      width: 400,
      height: 720,
      deviceScaleFactor: 1,
      mobile: false,
    });
    try {
      await go(`/products?q=has:camera year>=2003&f.radio=gsm&x.family=rap&r.year=..2006`);
      const narrow = await wait(
        `(() => { const c = [...document.querySelectorAll("[data-chip]")]; if (c.length !== 5) return null; const right = document.querySelector("[data-testid=count]").parentElement.getBoundingClientRect().right; return { lines: new Set(c.map((x) => Math.round(x.getBoundingClientRect().top))).size, inside: c.every((x) => x.getBoundingClientRect().right <= right + 0.5), overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth }; })()`,
        "the chips in a narrow window",
      );
      if (narrow.lines < 2 || !narrow.inside || narrow.overflow !== 0)
        throw new Error(`the chips do not wrap inside the column: ${js(narrow)}`);
      return narrow;
    } finally {
      await page.send("Emulation.setDeviceMetricsOverride", {
        width: 1280,
        height: 720,
        deviceScaleFactor: 1,
        mobile: false,
      });
    }
  },

  async query() {
    await go("/products?view=table");
    await wait(`document.querySelectorAll("[data-row]").length === 11`, "all twelve, in eleven models' rows");
    // `/` focuses the box; typing offers the matching fields, and after the colon the values with their counts
    await press("/", "Slash", 191);
    await wait(`document.activeElement?.getAttribute("role") === "combobox"`, "the box focused by /");
    await type("fam");
    await wait(`document.querySelector("[role=option]")?.textContent.includes("family:")`, "the field offered");
    await press("Enter", "Enter", 13);
    await wait(`document.querySelector("input[role=combobox]").value === "family:"`, "the field taken");
    const offered = await wait(
      `(() => { const o = [...document.querySelectorAll("[role=option]")].map((x) => x.textContent); return o.length >= 4 ? o : null; })()`,
      "the values offered",
    );
    expect(offered.slice(0, 2), ["upp5", "rap3"], "the values with their counts");
    await press("Enter", "Enter", 13);
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("5 of")`, "family:upp applied");
    await type("has:camera -category:car-phone year>=2003");
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("2 of")`, "the whole query applied");
    expect(await rowIds(), ["ZA-1"], "family:upp has:camera -category:car-phone year>=2003: one model");
    expect(
      await location(),
      "/products?q=family:upp has:camera -category:car-phone year>=2003",
      "the query in the address",
    );
    // an unreadable term is reported, and the rest applies
    await type(" flavour:blue");
    await wait(
      `document.querySelector("[role=status]")?.textContent.includes("no field is called \`flavour\`")`,
      "the issue said",
    );
    // statements are searched only when asked
    await go("/products?q=torch");
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("0 of")`, "no name holds the word");
    await click(
      `${withText("label", "Search statements and notes too")}?.closest("[data-slot=check-row]").querySelector("[role=checkbox]")`,
      "the deep search's box",
    );
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("1 of")`, "a statement holds the word");
    expect(await rowIds(), ["ZA-1"], "the product type whose statement says torch");
    return { offered };
  },

  async "group and sort"() {
    await go("/products?view=table");
    await wait(`document.querySelectorAll("[data-row]").length === 11`);
    // the Group select: a native select, chosen as a person's own picker would
    await choose("group", "generation");
    const groups = await wait(
      `(() => { const g = [...document.querySelectorAll("tr[data-group]")].map((r) => r.textContent.trim()); return g.length === 3 ? g : null; })()`,
      "three groups",
    );
    expect(groups, ["Generation:DCT-32", "Generation:DCT-47", "Generation:BB53"], "the groups, each with its count");
    expect(await location(), "/products?group=generation", "the grouping in the address");
    await click(`${withText("tr[data-group] button", "Generation:DCT-4")}`, "a group's heading");
    await wait(`document.querySelectorAll("[data-row]").length === 5`, "the folded group's rows gone");
    await click(`${withText("tr[data-group] button", "Generation:DCT-4")}`, "the heading again");
    await wait(`document.querySelectorAll("[data-row]").length === 11`);
    await click(`${withText("th button[data-sort]", "Model")}`, "the Model heading");
    await wait(`location.search.includes("sort=model")`);
    expect((await rowIds()).slice(2, 5), ["ZA-1", "ZA-3", "ZB-10"], "DCT-4 by model");
    await click(`${withText("th button[data-sort]", "Model")}`, "the Model heading again");
    await wait(`location.search.includes("sort=-model")`);
    expect((await rowIds()).slice(2, 5), ["ZE-9", "ZD-7", "ZC-5"], "DCT-4 by model, descending");
    // the arrows mark a row, and Enter opens it in the panel
    await go("/products?sort=designator");
    await wait(`document.querySelectorAll("[data-row]").length === 11`);
    await page.eval(`document.querySelector("[data-testid=table]").focus()`);
    await press("ArrowDown", "ArrowDown", 40);
    await press("ArrowDown", "ArrowDown", 40);
    await wait(`document.querySelector("[data-active=true]")?.dataset.row === "XA-2"`, "the second row marked");
    await press("Enter", "Enter", 13);
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "XA-2"`, "the marked row opened in the panel");
    expect(await location(), "/products?sort=designator&open=XA-2", "the panel in the address");
    // the arrows move the selection, and the panel follows; Esc closes it
    await press("ArrowDown", "ArrowDown", 40);
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "YA-100"`, "the panel following the arrow");
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=panel]")} === null`, "Esc closed the panel");
    expect(await location(), "/products?sort=designator", "the panel gone from the address");
    return { groups };
  },

  async "gallery and timeline"() {
    // every type apart: the A110's card shows the A100's picture
    await go("/products?view=gallery&sort=designator&variants=apart");
    await wait(`document.querySelectorAll("[data-card]").length === 12`, "twelve cards");
    // each card's picture loads: a type's own picture, or a shared one
    const drawn = await wait(
      `(() => { const imgs = [...document.querySelectorAll("[data-card] img")]; return imgs.length === 4 && imgs.every((i) => i.complete && i.naturalWidth > 0) ? imgs.map((i) => i.closest("[data-card]").dataset.card + " " + new URL(i.src).pathname) : null; })()`,
      "the four pictures",
    );
    // each is the lead's display copy, a WebP (no thumbnails are made)
    expect(
      drawn,
      [
        "YA-100 /photo/bb5/n10-ya100/lead.webp",
        "ZA-1 /photo/dct4/a100-za1/lead.webp",
        "ZA-2 /photo/dct4/a100-za1/lead.webp",
        "ZA-3 /photo/dct4/a200-za3/lead.webp",
      ],
      "whose picture each card shows",
    );
    // folded (the default): one card per model; the A100's lists its two types
    await go("/products?view=gallery&sort=designator");
    await wait(`document.querySelectorAll("[data-card]").length === 11`, "eleven cards");
    expect(await page.eval(`${sel("[data-card='ZA-1']")}.dataset.types`), "ZA-1,ZA-2", "the A100's card: its types");
    // the timeline: the dated product types on the axis, in a lane per group; the rest counted, with a link
    await click(`${sel("[data-view-choice=timeline]")}`, "the timeline's segment");
    await wait(`${sel("[data-testid=timeline]")} !== null`);
    const placed = await wait(
      `(() => { const c = [...document.querySelectorAll("[data-testid=timeline] [data-card]")].map((x) => x.dataset.card); return c.length > 0 ? c.sort() : null; })()`,
      "the timeline's cards",
    );
    expect(placed, ["YA-100", "YA-101", "ZA-1", "ZD-7"], "the models with a release date");
    expectMatch(
      await page.eval(`${sel("[data-testid=timeline]")}.textContent`),
      /5 product types placed.*7 without this date/,
      "the timeline's line",
    );
    const dates = await page.eval(
      `[...document.querySelectorAll("[data-testid=timeline] [data-card] [data-line='date'] [data-date]")].map((x) => x.textContent.trim())`,
    );
    expect(
      dates.sort(),
      ["2003", "30 Apr 2007", "Mar 2007", "Nov 2003"],
      "the dates as recorded: a year, a day, a month",
    );
    return { drawn: drawn.length, placed };
  },

  async "the pictures' size and the cards' details"() {
    await go("/");
    await page.eval(
      `["thumb", "details.gallery", "details.timeline"].forEach((k) => window.localStorage.removeItem("ngfxe.catalog." + k))`,
    );
    await go("/products?view=gallery");
    await wait(`document.querySelectorAll("[data-card]").length === 11`, "eleven cards: twelve types");
    const width = () => page.eval(`document.querySelector("[data-card]").getBoundingClientRect().width`);
    const between = async (least, most, what) => {
      const w = await width();
      if (w < least || w >= most) throw new Error(`${what}: ${w} px, not from ${least} to ${most}`);
    };
    await between(184, 240, "the default size, M");
    // the gallery by date, the undated last
    expect(
      (await page.eval(`[...document.querySelectorAll("[data-card]")].map((c) => c.dataset.card)`)).slice(0, 3),
      ["XA-1", "ZD-7", "ZA-1"],
      "the gallery by date",
    );
    await click(sel("[data-thumb=xl]"), "XL");
    await wait(`location.search.includes("thumb=xl")`);
    await between(312, 640, "XL");
    // at every size the picture is the lead's display copy (no thumbnails)
    const big = await wait(
      `(() => { const i = document.querySelector("[data-card='ZA-1'] img"); return i && i.complete && i.naturalWidth > 0 ? new URL(i.src).pathname : null; })()`,
      "the XL picture",
    );
    expect(big, "/photo/dct4/a100-za1/lead.webp", "the XL card's picture: the lead's display copy");
    await click(sel("[data-thumb=s]"), "S");
    await wait(`location.search.includes("thumb=s")`);
    await between(148, 184, "S");
    // every preset at the smallest size: the cards all as tall, every line inside its card
    const presets = {};
    for (const preset of ["photo-only", "compact", "full", "standard"]) {
      await click(sel("button[data-menu=details]"), "the Details menu");
      await click(sel(`[role=menuitemradio][data-item='${preset}']`), preset);
      await wait(`location.search.includes("details.gallery=${preset}")`, preset);
      await wait(`${sel("[role=menu]")} === null`, "the menu closed");
      const layout = await page.eval(CARDS);
      if (layout.heights.length !== 1 || layout.out.length > 0) throw new Error(`${preset}: ${js(layout)}`);
      presets[preset] = layout.lines;
    }
    expect(presets, { "photo-only": 0, compact: 3, full: 12, standard: 7 }, "each preset's lines");
    // a ticked fact cell is fetched for the cards, as for a column
    await click(sel("button[data-menu=details]"), "the Details menu");
    await click(sel("[data-item=choose-fields]"), "Choose fields…");
    await click(sel("[data-testid=fields-dialog] input[aria-label='Find a field']"), "the field to find a field");
    await type("camera");
    await click(sel("[data-testid=fields-dialog] [data-field='parts.camera']"), "the camera's cell");
    await wait(`location.search.includes("details.gallery=model,designator,firmware,date")`, "a list of the person's");
    await press("Escape", "Escape", 27);
    await wait(`${sel("[role=dialog]")} === null`, "the dialog closed");
    await wait(
      `document.querySelector("[data-card='ZA-1'] [data-line='parts.camera']")?.textContent.includes("CIF camera")`,
      "the camera on ZA-1's card",
    );
    // the timeline keeps its own details, the default
    await click(sel("[data-view-choice=timeline]"), "the timeline's segment");
    await wait(`${sel("button[data-menu=details]")}?.dataset.details === "standard"`, "the timeline's own");
    const timeline = await page.eval(`(() => {
      const cards = [...document.querySelectorAll("[data-testid=timeline] [data-card]")].map((c) => c.getBoundingClientRect());
      let overlaps = 0;
      for (let i = 0; i < cards.length; i++) for (let j = i + 1; j < cards.length; j++) {
        const a = cards[i], b = cards[j];
        if (a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom) overlaps++;
      }
      return { cards: cards.length, overlaps };
    })()`);
    expect(timeline, { cards: 4, overlaps: 0 }, "the timeline's cards, none over another");
    return { big, presets };
  },

  async "the side panel and a new tab"() {
    await go("/products?view=gallery&thumb=m&details.gallery=standard");
    await wait(`document.querySelectorAll("[data-card]").length === 11`, "eleven cards");
    // a card's click: the side panel, the card marked, the gallery where it was
    await click(sel("[data-card='ZA-3'] a"), "ZA-3's card");
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "ZA-3"`, "the panel");
    expect(await page.eval(`${sel("[data-card='ZA-3']")}.dataset.selected`), "true", "the card marked");
    const panel = await page.eval(`${sel("[data-testid=panel]")}.getBoundingClientRect().width`);
    // its edge drags it wider
    const edge = await middleOf(sel("[role=separator][aria-label='Resize the panel']"), "the panel's edge");
    await page.send("Input.dispatchMouseEvent", {
      type: "mousePressed",
      x: edge.x,
      y: edge.y,
      button: "left",
      clickCount: 1,
    });
    await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: edge.x - 80, y: edge.y, button: "left" });
    await page.send("Input.dispatchMouseEvent", {
      type: "mouseReleased",
      x: edge.x - 80,
      y: edge.y,
      button: "left",
      clickCount: 1,
    });
    // the width follows the drag a frame or more after the release
    const width = `${sel("[data-testid=panel]")}.getBoundingClientRect().width`;
    const wider = await wait(`${width} >= ${panel + 60} && ${width}`, "the panel wider", 3000).catch(() =>
      page.eval(width),
    );
    if (!(wider >= panel + 60)) throw new Error(`the panel's width: ${panel} then ${wider}`);
    await click(sel("button[aria-label='Close the panel']"), "the panel's close");
    await wait(`${sel("[data-testid=panel]")} === null`, "the panel closed");
    // Ctrl-click (a Mac's is Command-click): the page in a new tab, and no panel
    const card = await middleOf(sel("[data-card='ZA-1'] a"), "ZA-1's card");
    for (const type of ["mousePressed", "mouseReleased"]) {
      await page.send("Input.dispatchMouseEvent", {
        type,
        x: card.x,
        y: card.y,
        button: "left",
        clickCount: 1,
        modifiers: process.platform === "darwin" ? 4 : 2,
      });
    }
    const [tab, url] = await until(
      async () => [...tabs].find(([id, u]) => id !== page.targetId && u.endsWith("/products/ZA-1")) ?? null,
      5000,
      "a new tab with ZA-1's page",
    );
    await browser.cdp.send("Target.closeTarget", { targetId: tab }).catch(() => {});
    // the journey's page in front again: a page behind another tab has its timers slowed and no hover
    await page.send("Page.bringToFront");
    expect(await page.eval(`${sel("[data-testid=panel]")} === null`), true, "no panel for a Ctrl-click");
    // a card's click opens it again; Escape closes it
    await click(sel("[data-card='ZA-1'] a"), "ZA-1's card");
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "ZA-1"`, "the panel again");
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=panel]")} === null`, "the panel closed by Escape");
    return { panel: [panel, wider], url };
  },

  async "a product type"() {
    await go("/products?q=za-1");
    // the row's link opens the side panel; its "Open as page", the page
    await click(`document.querySelector("[data-row='ZA-1'] a[href='/products/ZA-1']")`, "the row's link");
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "ZA-1"`, "the side panel");
    await wait(`${sel("[data-panel-title]")}?.textContent === "Nokia A100"`, "the panel's product type");
    await click(sel("[data-testid=open-as-page]"), "Open as page");
    await wait(`${sel("[data-testid=product]")}?.dataset.product === "ZA-1"`, "the product type's page");
    await wait(`document.querySelectorAll("[data-cell]").length > 20`, "its facts");
    expectMatch(
      await page.eval(`document.querySelector("main [data-page-title]").textContent`),
      /^Nokia A100$/,
      "its name",
    );
    // the account first: a paragraph written as a folded block, read whole
    expectMatch(
      await page.eval(`document.querySelector("[data-cell='about.overview']").textContent`),
      /The A100 was an invented bar phone .* a wallet for passwords\./,
      "the account's first paragraph",
    );
    const display = await page.eval(`document.querySelector("[data-cell='parts.display']").textContent`);
    expectMatch(
      display,
      /Display.*130x130 passive-matrix colour, 4096 colours.*\[C:fw\].*a made-up manual p\. 1/,
      "a fact, its tag and its source",
    );
    expectMatch(
      await page.eval(`document.querySelector("[data-cell='identity.released']").textContent`),
      /Released.*2003-11.*\[W\].*https:\/\/example\.org\/press\/release/,
      "the release date's fact",
    );
    const link = await page.eval(`document.querySelector("[data-cell='identity.released'] a")?.href`);
    expect(link, "https://example.org/press/release", "a source's address is a link");
    // its hardware: each part a link to its inventory item
    await click(`${withText("[role=tab]", "Hardware")}`, "the Hardware tab");
    await wait(`document.querySelectorAll("[data-item]").length === 10`, "its ten items");
    expect(await location(), "/products/ZA-1?tab=hardware", "the tab in the address");
    await click(`document.querySelector("[data-item='rf-alpha'] a")`, "an item's link");
    await wait(`${sel("[data-testid=item]")}?.dataset.item === "rf-alpha"`, "the item's page");
    // the item's page: every product type that carries it, and the cell that names it
    const carriers = await wait(
      `(() => { const r = [...document.querySelectorAll("[data-testid=carriers] [data-row]")]; return r.length === 3 && r.every((x) => x.querySelector("[data-from]") !== null) ? r.map((x) => x.dataset.row + ":" + x.querySelector("[data-from]").dataset.from) : null; })()`,
      "its carriers",
    );
    expect(
      carriers,
      ["ZA-1:silicon.rf", "ZA-2:silicon.rf", "ZC-5:silicon.rf"],
      "who carries the item, and from which cell",
    );
    // builds: a build unfolds to its files and digests
    await go("/products/ZA-1?tab=builds");
    await wait(`document.querySelectorAll("[data-testid=builds] tbody tr").length === 2`, "its two builds");
    await click(`document.querySelector("[data-testid=builds] tbody button")`, "a build's unfolding");
    await wait(
      `document.querySelector("[data-testid=builds]").textContent.includes("ZA-1_DP_3.10.exe")`,
      "the build's package",
    );
    await go("/products/ZA-1?tab=sources");
    const path = await wait(`document.querySelector("[data-testid=folder-path]")?.textContent`, "the folder's path");
    expectMatch(path.replaceAll("\\", "/"), /\/catalog\/dct4\/a100-za1$/, "the folder on this computer");
    // the folder's web sources, and its pictures' records with the lead
    const web = await wait(`document.querySelector("[data-testid=web-sources]")?.textContent`, "the web sources");
    expectMatch(web, /A made-up maker.*maker-2003-06-17/, "the folder's web source");
    await go("/products/ZA-1?tab=photos");
    const pictures = await wait(
      `(() => { const p = document.querySelector("[data-testid=pictures]"); const img = p?.querySelector("img"); return img && img.complete && img.naturalWidth > 0 ? p.textContent : null; })()`,
      "the pictures",
    );
    expectMatch(pictures, /The lead.*dct4\/a100-za1\/lead\.webp/, "the lead picture's record");
    return { carriers };
  },

  async compare() {
    await go("/products?sort=designator&variants=apart");
    await wait(`document.querySelectorAll("[data-row]").length === 12`);
    await page.eval(`window.localStorage.removeItem("ngfxe.catalog.compare")`);
    await go("/products?sort=designator&variants=apart");
    await wait(`document.querySelectorAll("[data-row]").length === 12`);
    await click(sel("[data-testid=select-bar] button[aria-pressed]"), "Select");
    await click(`document.querySelector("[data-row='ZA-1'] [role=checkbox]")`, "ZA-1's box");
    await click(`document.querySelector("[data-row='ZA-2'] [role=checkbox]")`, "ZA-2's box");
    await click(`${sel("[data-testid=compare-link]")}`, "the Compare button");
    // the specification first: the variant inherits its model's weight; its market is its own
    await wait(
      `${sel("[data-testid=compare]")} !== null && document.querySelector("[data-spec=weight] td[data-from='ZA-1']") !== null`,
      "the compare's specification",
    );
    expect(await location(), "/compare?ids=ZA-1,ZA-2", "the compared in the address");
    expect(
      await page.eval(`[${sel("[data-spec=weight]")}.dataset.differs, ${sel("[data-spec=market]")}.dataset.differs]`),
      ["false", "true"],
      "the weight inherited, the market its own",
    );
    // the engineering record: the hardware, then every fact cell
    await click(sel("a[role=tab][data-part=hardware]"), "the Hardware part");
    await wait(`location.search.includes("part=hardware") && ${sel("[data-field=family]")} !== null`, "the hardware");
    expect(
      await page.eval(`[...document.querySelectorAll("[data-compare]")].map((x) => x.dataset.compare)`),
      ["ZA-1", "ZA-2"],
      "the two columns",
    );
    const differs = (attr, key) =>
      page.eval(`document.querySelector(${js(`[data-${attr}='${key}']`)})?.dataset.differs`);
    expect(await differs("field", "family"), "false", "the family is the same");
    expect(await differs("field", "main_asic"), "true", "the main ASICs differ");
    expect(await differs("kind", "rf"), "true", "the radio chips differ");
    expect(await differs("kind", "pmic"), "false", "the power chip is the same");
    await click(sel("a[role=tab][data-part=cells]"), "Every fact cell");
    await wait(`document.querySelectorAll("[data-cell]").length > 10`, "the cells");
    expect(await differs("cell", "parts.fm"), "true", "one has an FM receiver");
    expect(await differs("cell", "parts.display"), "false", "the displays are worded alike");
    const all = await page.eval(`document.querySelectorAll("tr[data-differs]").length`);
    await click(withText("button", "Only rows that differ"), "only the differing rows");
    await wait(`document.querySelectorAll("tr[data-differs=false]").length === 0`, "the same rows gone");
    expect(
      await page.eval(`${withText("button", "Only rows that differ")}.getAttribute("aria-pressed")`),
      "true",
      "the toggle on",
    );
    const differing = await page.eval(`document.querySelectorAll("tr[data-differs=true]").length`);
    if (!(differing > 3 && differing < all)) throw new Error(`the differing rows: ${differing} of ${all}`);
    return { rows: all, differing };
  },

  async "the list opens in DCT-4, year by year"() {
    // a bare address (the overview's tile, the top bar's Products) opens the gallery of the DCT-4 types, by year: the
    // Filters menu's Generation: DCT-4, every type with a picture or without
    await go("/");
    await click(`${withText("a", "Product types")}`, "the overview's tile");
    // the address stays bare: it is the opening view's
    await wait(`location.pathname === "/products" && location.search === ""`);
    const shown = await wait(
      `(() => { const imgs = [...document.querySelectorAll("[data-card] img")]; return document.querySelectorAll("[data-card]").length === 6 && imgs.length === 2 && imgs.every((i) => i.complete && i.naturalWidth > 0) ? { cards: [...document.querySelectorAll("[data-card]")].map((c) => c.dataset.card), pictured: [...document.querySelectorAll("[data-card]")].filter((c) => c.querySelector("img")).map((c) => c.dataset.card), years: [...document.querySelectorAll("[data-testid=gallery] button[aria-expanded]")].map((b) => b.textContent) } : null; })()`,
      "the DCT-4 cards, the pictures drawn",
    );
    expect(shown.cards, ["ZD-7", "ZA-1", "ZA-3", "ZC-5", "ZB-10", "ZE-9"], "the DCT-4 models, by date");
    expect(shown.pictured, ["ZA-1", "ZA-3"], "the pictured ones with their pictures");
    expect(shown.years, ["Year:20033", "Year:20042", "Year:none2"], "a group a year, its product types counted");
    expect(await page.eval(`${sel("[data-view-choice=gallery]")}.getAttribute("aria-checked")`), "true", "the gallery");
    // the top bar's Products leads there too; an address that says a view is shown as it says
    await go("/hardware");
    await click(`${withText("nav a", "Products")}`, "the top bar's Products");
    await wait(
      `location.pathname === "/products" && location.search === "" && document.querySelectorAll("[data-card]").length === 6`,
      "the DCT-4 cards again",
    );
    await go("/products?view=table");
    await wait(`document.querySelectorAll("[data-row]").length === 11`, "the table, as the address says");
    expect(await location(), "/products?view=table", "the address as it was");
    return shown;
  },

  async "Select, two cards, Compare"() {
    await page.eval(`window.localStorage.removeItem("ngfxe.catalog.compare")`);
    await go(PHOTOS);
    await wait(`document.querySelectorAll("[data-card] img").length === 3`, "the photos by year");
    // before Select no box shows; with it, every card's
    expect(await page.eval(`${sel("[data-tick]")} === null`), true, "no box before Select");
    await click(sel("[data-testid=select-bar] button[aria-pressed]"), "Select");
    await wait(
      `document.querySelectorAll("[data-tick]").length === document.querySelectorAll("[data-card]").length`,
      "every card's box shown",
    );
    // a click on a card ticks it, and opens nothing
    await click(sel("[data-card='ZA-1'] a"), "ZA-1's card");
    await click(sel("[data-card='YA-100'] a"), "YA-100's card");
    await wait(`${sel("[data-testid=selected]")}?.textContent === "2 selected, up to 5"`, "two selected");
    expect(
      await page.eval(
        `["ZA-1", "ZA-3", "YA-100"].map((id) => document.querySelector("[data-tick='" + id + "'] [role=checkbox]").ariaChecked === "true")`,
      ),
      [true, false, true],
      "the two cards' boxes ticked",
    );
    expect(await page.eval(`${sel("[data-testid=panel]")} === null`), true, "no panel opened");
    expect(await location(), PHOTOS, "the address unchanged");
    await click(sel("[data-testid=select-compare]"), "Compare");
    await wait(`[...document.querySelectorAll("[data-compare]")].length === 2`, "the comparison");
    expect(await location(), "/compare?ids=ZA-1,YA-100", "the two compared");
    return {};
  },

  async "a second tab follows the compare's set"() {
    const second = await openPage(browser.cdp, `${base}/compare?ids=ZA-1,YA-100`, (line) => {
      if (/^exception|^console\.error/.test(line)) problems.push(`second tab: ${line}`);
    });
    try {
      await second.send("Emulation.setDeviceMetricsOverride", {
        width: 1280,
        height: 720,
        deviceScaleFactor: 1,
        mobile: false,
      });
      const there = (expression, what) => until(() => second.eval(expression), 15000, `the second tab: ${what}`);
      const COLUMNS = `[...document.querySelectorAll("[data-compare]")].map((x) => x.dataset.compare).join(",")`;
      await there(`${COLUMNS} === "ZA-1,YA-100"`, "its two columns");
      // a mark on its page: gone if it reloads
      await second.eval(`window.__notReloaded = true`);
      // the first tab ticks one more, in the list
      await page.send("Page.bringToFront");
      await go(PHOTOS);
      await wait(`document.querySelectorAll("[data-card] img").length === 3`, "the photos by year");
      await click(sel("[data-testid=select-bar] button[aria-pressed]"), "Select");
      await click(sel("[data-card='ZA-3'] a"), "ZA-3's card");
      await wait(`${sel("[data-testid=selected]")}?.textContent === "3 selected, up to 5"`, "three selected");
      // the second tab: its columns, its address and its top bar follow, without a reload
      await there(`${COLUMNS} === "ZA-1,YA-100,ZA-3"`, "the third column");
      expect(
        await second.eval(`location.pathname + location.search`),
        "/compare?ids=ZA-1,YA-100,ZA-3",
        "the second tab's address",
      );
      expect(
        await second.eval(`document.querySelector("[data-testid=compare-link]").textContent.trim()`),
        "Compare (3)",
        "the second tab's Compare",
      );
      expect(await second.eval(`window.__notReloaded === true`), true, "the second tab not reloaded");

      // a drag in the second tab: ZA-3's heading to the first place; the address and the first tab follow
      await second.send("Page.bringToFront");
      const middle = (selector) =>
        there(
          `(() => { const r = document.querySelector(${js(selector)})?.getBoundingClientRect(); return r && r.width > 0 ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : null; })()`,
          selector,
        );
      const from = await middle("th[data-compare='ZA-3'] [data-designator]");
      const to = await middle("th[data-compare='ZA-1'] [data-designator]");
      const mouse = (type, x, y) =>
        second.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: 1, clickCount: 1 });
      await mouse("mousePressed", from.x, from.y);
      for (let i = 1; i <= 10; i++) await mouse("mouseMoved", from.x + ((to.x - from.x) * i) / 10, from.y);
      // while dragged: shown first, the address unchanged until the drop
      await there(`${COLUMNS} === "ZA-3,ZA-1,YA-100"`, "the column shown where it would drop");
      expect(
        await second.eval(`document.querySelector("th[data-compare='ZA-3']").dataset.dragging`),
        "true",
        "the dragged column marked",
      );
      await mouse("mouseReleased", to.x, to.y);
      await there(`location.search === "?ids=ZA-3,ZA-1,YA-100"`, "the address after the drop");
      expect(await second.eval(`location.pathname`), "/compare", "still the compare: the drop's click opened nothing");
      await wait(
        `${sel("[data-testid=compare-link]")}?.getAttribute("href") === "/compare?ids=ZA-3,ZA-1,YA-100"`,
        "the first tab's Compare in the new order",
      );
      // the keys: YA-100's menu moves it earlier, twice (each focus move logged, said if the focus goes astray)
      await second.eval(`(() => {
        const d = (el) => el instanceof Element ? el.tagName + (el.getAttribute("data-handle") ? "[" + el.getAttribute("data-handle") + "]" : "") + (el.getAttribute("role") ? "(" + el.getAttribute("role") + ")" : "") + (el.isConnected ? "" : "!gone") : String(el);
        window.__focusLog = [];
        const t0 = performance.now();
        for (const type of ["focusin", "focusout"])
          document.addEventListener(type, (e) => window.__focusLog.push(Math.round(performance.now() - t0) + " " + type + " " + d(e.target) + (e.relatedTarget ? " -> " + d(e.relatedTarget) : "")), true);
        return true;
      })()`);
      for (const want of ["?ids=ZA-3,YA-100,ZA-1", "?ids=YA-100,ZA-3,ZA-1"]) {
        await second.eval(`document.querySelector("[data-handle='YA-100']").focus()`);
        for (const down of [true, false])
          await second.key({ key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 }, down);
        await there(`${withText("[role=menuitem]", "Move earlier")} !== undefined`, "the menu open");
        await second.eval(`${withText("[role=menuitem]", "Move earlier")}.focus()`);
        for (const down of [true, false])
          await second.key({ key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 }, down);
        await there(`location.search === ${js(want)}`, `Move earlier: ${want}`);
      }
      await there(`document.activeElement?.dataset.handle === "YA-100"`, "the focus back on its menu's button").catch(
        async (e) => {
          const at = await second.eval(
            `(() => { const a = document.activeElement; return a ? a.tagName + (a.id ? "#" + a.id : "") + " " + (a.getAttribute("aria-label") ?? a.textContent?.slice(0, 40) ?? "") : null; })()`,
          );
          const log = await second.eval(`(window.__focusLog ?? []).slice(-16).join("; ")`);
          throw new Error(`${String(e.message ?? e)} (the focus on ${String(at)}; its moves: ${String(log)})`);
        },
      );
      return { columns: await second.eval(COLUMNS) };
    } finally {
      await browser.cdp.send("Target.closeTarget", { targetId: second.targetId }).catch(() => {});
      await page.send("Page.bringToFront");
    }
  },

  async "an edit shows by itself"() {
    await go("/products?q=za-3");
    await wait(`document.querySelector("[data-row='ZA-3']")?.textContent.includes("A200")`, "the row before the edit");
    const reading = () => page.eval(`document.querySelector("[data-testid=status]")?.dataset.reading`);
    const number = (id) => Number(String(id).split("-").at(-1));
    const before = await reading();
    edit(root, "dct4/a200-za3/facts.yaml", 'model: "A200"', 'model: "A200 Plus"');
    const later = new Date(Date.now() + 5000);
    utimesSync(join(root, "dct4/a200-za3/facts.yaml"), later, later);
    // no reload: the server sees the change and tells the page, which fetches the new reading
    await wait(
      `document.querySelector("[data-row='ZA-3']")?.textContent.includes("A200 Plus")`,
      "the row after the edit",
    );
    const after = await reading();
    expect(number(after), number(before) + 1, "the reading's number");
    // the index is now stale: the Problems page names the product type
    await go("/problems");
    await wait(
      `document.querySelector("[data-problems='stale-index']")?.textContent.includes("ZA-3")`,
      "the stale index said",
    );
    edit(root, "dct4/a200-za3/facts.yaml", 'model: "A200 Plus"', 'model: "A200"');
    const again = new Date(Date.now() + 10000);
    utimesSync(join(root, "dct4/a200-za3/facts.yaml"), again, again);
    await wait(
      `document.querySelector("[data-testid=problems]")?.textContent.includes("Every file was read")`,
      "the problem gone after the file is mended",
    );
    return { before, after };
  },

  async "an edit swaps a product page whole"() {
    await go("/products/ZA-3");
    await wait(`document.querySelectorAll("[data-cell]").length > 10`, "the facts");
    // a placeholder added anywhere during the swap is noted; a reload would lose the mark
    await page.eval(`(() => {
      window.__swap = { kept: true, placeholders: [] };
      const PLACEHOLDER = "[data-slot=skeleton], [data-loading]";
      new MutationObserver((records) => {
        for (const r of records)
          for (const n of r.addedNodes)
            if (n.nodeType === 1 && (n.matches(PLACEHOLDER) || n.querySelector(PLACEHOLDER) !== null))
              window.__swap.placeholders.push(n.outerHTML.slice(0, 120));
      }).observe(document.body, { childList: true, subtree: true });
    })()`);
    const touch = (ms) => {
      const later = new Date(Date.now() + ms);
      utimesSync(join(root, "dct4/a200-za3/facts.yaml"), later, later);
    };
    edit(root, "dct4/a200-za3/facts.yaml", 'model: "A200"', 'model: "A200 Plus"');
    touch(20000);
    try {
      await wait(
        `document.querySelector("main [data-page-title]")?.textContent === "Nokia A200 Plus"`,
        "the page after the edit",
      );
      const swap = await page.eval(`window.__swap`);
      expect(swap, { kept: true, placeholders: [] }, "no reload, and no placeholder during the swap");
      return swap;
    } finally {
      edit(root, "dct4/a200-za3/facts.yaml", 'model: "A200 Plus"', 'model: "A200"');
      touch(25000);
      await wait(
        `document.querySelector("main [data-page-title]")?.textContent === "Nokia A200"`,
        "the page after the edit is undone",
      );
    }
  },

  async "the server stopped, then back"() {
    await go("/products/ZA-1");
    await wait(`document.querySelectorAll("[data-cell]").length > 10`, "the facts");
    const reading = () => page.eval(`document.querySelector("[data-testid=status]")?.dataset.reading`);
    const before = await reading();
    const { port } = new URL(base);
    await server.stop();
    await wait(
      `document.querySelector("[data-testid=not-connected]")?.textContent === "Not connected"`,
      "Not connected",
    );
    server = await start(configAt(port), () => {});
    // the stream comes back by itself; its hello names the new server's reading, which the page reads
    await wait(
      `document.querySelector("[data-testid=not-connected]") === null && document.querySelector("[data-testid=status]")?.dataset.reading !== ${js(before)}`,
      "the page back on the new server",
      30000,
    );
    await wait(`document.querySelectorAll("[data-cell]").length > 10`, "the facts again");
    return { before, after: await reading() };
  },

  async "a view is its address"() {
    const address =
      "/products?q=has:camera&f.family=upp&f.family=tiku&x.category=car-phone&r.year=2003..2004&sort=-year,designator&group=family&cols=designator,model,year,hw.rf,parts.camera&variants=apart";
    await go(address);
    await wait(`document.querySelectorAll("[data-row]").length === 2`, "the view's rows");
    expect(await rowIds(), ["ZA-2", "ZA-1"], "filtered, sorted and grouped as the address says");
    expect(
      await page.eval(
        `[...document.querySelectorAll("th button[data-sort]")].map((h) => h.textContent.trim().replace(/\\d$/, ""))`,
      ),
      ["Type designator", "Model", "Year", "RF ICs", "Camera"],
      "the columns of the address",
    );
    // a fact cell's column: its statements are fetched when the column is shown
    await wait(
      `document.querySelector("[data-row='ZA-1']").textContent.includes("a CIF camera module behind an accelerator")`,
      "the cell's column",
    );
    expect(await location(), address, "the address is left as it was");
    return { address };
  },

  async "many pages in a row"() {
    // a browser allows a site six connections; a page that kept one open would starve the seventh page
    for (let i = 0; i < 9; i++) {
      await go(`/products/ZA-${1 + (i % 3)}`);
      await wait(`document.querySelectorAll("[data-cell]").length > 20`, `page ${i + 1}'s facts`);
    }
    return { pages: 9 };
  },

  async "a phone's page"() {
    await go("/products/RH-20", exBase);
    await wait(PHONE_READY, "the 6220's page, its pictures drawn");
    expectMatch(
      await page.eval(`document.querySelector("main [data-page-title]").textContent`),
      /^Nokia 6220$/,
      "its name",
    );
    expectMatch(
      await page.eval(`${sel("[data-testid=summary-line]")}.textContent`),
      // the footnote's mark joined to the sentence by a word joiner, so it never starts a line alone
      /^The Nokia 6220 was a bar phone for people who work on the move, launched by Nokia on 11 March 2003\.\u2060?1$/,
      "the one-line description: the overview's first sentence, and its source",
    );
    // the specification: 18 cells; where the sources differ, a flag that unfolds the other statements
    expect(await page.eval(`document.querySelectorAll("[data-spec]").length`), 18, "the specification's cells");
    expect(
      await page.eval(`[...document.querySelectorAll("[data-spec][data-differs]")].map((x) => x.dataset.spec)`),
      ["battery", "endurance", "colours"],
      "the cells whose sources differ",
    );
    await click(sel("[data-spec=battery] button[aria-expanded]"), "the battery's flag");
    expectMatch(
      await wait(`${sel("[data-spec=battery] [data-testid=statements]")}?.textContent`, "the battery's statements"),
      // each statement's markers joined to its words by a word joiner
      /published: BLD-3, Li-Ion, 720 mAh.*beside it: Li-Ion, 850 mAh\u2060?2\s*\[W\]disagrees/,
      "both statements, the published first",
    );
    expectMatch(
      await page.eval(`${sel("[data-spec=price]")}.textContent`),
      /unknown[\s\u2060]*\[U\]/,
      "an unknown, plainly",
    );
    expect(
      await page.eval(`[...document.querySelectorAll("[data-about]")].map((x) => x.dataset.about)`),
      ["overview", "lineup", "design", "inside", "reception"],
      "the paragraphs written",
    );
    expect(await page.eval(`document.querySelectorAll("[data-notable]").length`), 5, "the notable facts");
    // a marker opens the Sources tab, in the address too, and focuses its source
    await click(sel("[data-spec=weight] a[data-marker='1']"), "the weight's first marker");
    await wait(`location.search === "?tab=sources" && document.activeElement?.id === "source-nokia-2003-03-11"`);
    expect(await location(), "/products/RH-20?tab=sources", "the Sources tab");
    expectMatch(
      await page.eval(`document.activeElement.textContent`),
      /Nokia — The Nokia 6220 connects your business.*read on 2026-10-11.*press\.nokia\.com/,
      "the source: its publisher, its title, the day read, its address",
    );
    // Back returns to the page as it was
    await page.send("Runtime.evaluate", { expression: "history.back()" });
    await wait(`location.search === "" && document.querySelector("[data-testid=spec]") !== null`, "back");
    return { markers: await page.eval(`document.querySelectorAll("a[data-marker]").length`) };
  },

  async "the gallery and its filters"() {
    await go("/products/RH-20", exBase);
    await wait(PHONE_READY, "the 6220's page, its pictures drawn");
    const strip = () =>
      page.eval(`[...document.querySelectorAll("[data-testid=strip] button")].map((b) => b.dataset.picture)`);
    expect(
      await strip(),
      ["dct4/6220-rh20/lead.webp", "dct4/6220-rh20/front-pink.webp", "dct4/6220-rh20/back-pink.webp"],
      "the strip, the lead first",
    );
    expectMatch(
      await page.eval(`${sel("[data-testid=gallery-count]")}.textContent`),
      /^3 pictures · 2 colours · Nokia press photos$/,
      "what the pictures are",
    );
    // every picture is served from the folder and loads (no placeholder)
    expect(
      await wait(
        `(() => { const imgs = [...document.querySelectorAll("[data-testid=strip] img")]; return imgs.length === 3 && imgs.every((i) => i.complete && i.naturalWidth > 0) ? imgs.map((i) => new URL(i.src).pathname) : null; })()`,
        "the three pictures drawn",
      ),
      [
        "/photo/dct4/6220-rh20/lead.webp",
        "/photo/dct4/6220-rh20/front-pink.webp",
        "/photo/dct4/6220-rh20/back-pink.webp",
      ],
      "the three pictures drawn, each a WebP",
    );
    expect(await page.eval(`document.querySelector("[data-unfetched]") === null`), true, "no placeholder");
    await click(sel("[data-filter='colour:pink']"), "the pink filter");
    await wait(`document.querySelectorAll("[data-testid=strip] button").length === 2`, "the pink pictures");
    await click(sel("[data-filter='view:back']"), "the back filter");
    await wait(`document.querySelectorAll("[data-testid=strip] button").length === 1`, "the pink back");
    expect(
      await wait(
        `(() => { const i = ${sel("[data-testid=gallery-lead] img")}; return i !== null && i.complete && i.naturalWidth > 0 ? new URL(i.src).pathname : null; })()`,
        "the pink back, large",
      ),
      "/photo/dct4/6220-rh20/back-pink.webp",
      "the pink back shown large",
    );
    await click(sel("[data-filter=all]"), "all");
    await wait(`document.querySelectorAll("[data-testid=strip] button").length === 3`, "every picture again");
    // a thumbnail chooses the picture shown large
    await click(sel("[data-testid=strip] button[data-picture='dct4/6220-rh20/front-pink.webp']"), "the pink front");
    await wait(
      `${sel("[data-testid=gallery-lead]")}.dataset.picture === "dct4/6220-rh20/front-pink.webp"`,
      "shown large",
    );
    return { strip: (await strip()).length };
  },

  async "the viewer"() {
    await go("/products/RH-20", exBase);
    await wait(PHONE_READY, "the 6220's page, its pictures drawn");
    await click(sel("[data-testid=gallery-lead]"), "the lead picture");
    const shown = () => page.eval(`${sel("[data-testid=viewer]")}?.dataset.picture ?? null`);
    await wait(`${sel("[data-testid=viewer] img")}?.naturalWidth > 0`, "the viewer, its picture drawn");
    expect(await shown(), "dct4/6220-rh20/lead.webp", "the lead first");
    // its record: what it shows, where it was found and when, the way to its original
    expectMatch(
      await page.eval(`${sel("[data-testid=viewer-record]")}.textContent`),
      /Showsfront · dark grey.*Found onhttp:\/\/web\.archive\.org\/web\/20030714034850.*Read on2026-09-25.*Display copy312 × 510 px.*dct4\/6220-rh20\/lead\.webp.*The original624 × 1020 px, JPEG, 319 KB.*original held outside the repository \(SHA[-\u2011]256 1ea191a79a620105b4041e470b9774202e951a85697e21d1577105ecf9c14e82.*not served: start the server with --originals/,
      "the record",
    );
    await press("ArrowRight", "ArrowRight", 39);
    await wait(`${sel("[data-testid=viewer]")}?.dataset.picture === "dct4/6220-rh20/front-pink.webp"`, "→");
    await press("ArrowLeft", "ArrowLeft", 37);
    await wait(`${sel("[data-testid=viewer]")}?.dataset.picture === "dct4/6220-rh20/lead.webp"`, "←");
    // swipes: left twice to the last picture, then right
    const swipe = async (dx) => {
      const at = await middleOf(sel("[data-testid=viewer-picture]"), "the viewer's picture");
      await page.send("Input.dispatchMouseEvent", {
        type: "mousePressed",
        x: at.x,
        y: at.y,
        button: "left",
        clickCount: 1,
      });
      await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x + dx / 2, y: at.y, button: "left" });
      await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x + dx, y: at.y, button: "left" });
      await page.send("Input.dispatchMouseEvent", {
        type: "mouseReleased",
        x: at.x + dx,
        y: at.y,
        button: "left",
        clickCount: 1,
      });
    };
    await swipe(-160);
    await wait(
      `${sel("[data-testid=viewer]")}?.dataset.picture === "dct4/6220-rh20/front-pink.webp"`,
      "a swipe to the left",
    );
    await swipe(-160);
    await wait(`${sel("[data-testid=viewer]")}?.dataset.picture === "dct4/6220-rh20/back-pink.webp"`, "another");
    expect(
      await wait(
        `(() => { const i = ${sel("[data-testid=viewer] [data-testid=viewer-picture] img")}; return i !== null && i.complete && i.naturalWidth > 0 ? new URL(i.src).pathname : null; })()`,
        "the pink back in the viewer",
      ),
      "/photo/dct4/6220-rh20/back-pink.webp",
      "the last picture drawn in the viewer",
    );
    await swipe(160);
    await wait(
      `${sel("[data-testid=viewer]")}?.dataset.picture === "dct4/6220-rh20/front-pink.webp"`,
      "a swipe to the right",
    );
    expectMatch(
      await page.eval(`${sel("[data-testid=viewer-place]")}.textContent`),
      /^Picture 2 of 3/,
      "where it is, said",
    );
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=viewer]")} === null`, "Esc closed it");
    return { pictures: 3 };
  },

  async "an inherited section"() {
    await go("/products/RM-417", exBase);
    await wait(PHONE_READY, "the 5320's variant, its model's pictures drawn");
    expect(
      await page.eval(
        `[...document.querySelectorAll("[data-about]")].map((x) => x.dataset.about + ":" + (x.dataset.from ?? ""))`,
      ),
      ["variant:", "overview:RM-409", "lineup:RM-409", "design:RM-409", "inside:RM-409", "reception:RM-409"],
      "its own paragraph first, then its model's, each said whose",
    );
    expectMatch(
      await page.eval(`${sel("[data-testid=inherited]")}.textContent`),
      /the account of the 5320 XpressMusic RM-409, which it inherits/,
      "said in words",
    );
    expect(
      await page.eval(`[...document.querySelectorAll("[data-spec]:not([data-from])")].map((x) => x.dataset.spec)`),
      ["connectivity", "market"],
      "its own cells of the specification",
    );
    expectMatch(
      await page.eval(`${sel("[data-spec=connectivity]")}.textContent`),
      /WCDMA 850\/1900.*Its own/,
      "its own connectivity over its model's",
    );
    expectMatch(
      await page.eval(`${sel("[data-testid=gallery-count]")}.textContent`),
      /the pictures of 5320 XpressMusic RM-409/,
      "its model's pictures, said so",
    );
    expect(
      await page.eval(
        `${sel("[data-testid=gallery-lead] img")}?.src.includes("/photo/bb5/5320-xpressmusic-rm409/lead.webp")`,
      ),
      true,
      "from its model's folder",
    );
    // an inherited value's marker leads to its model's source
    await click(sel("[data-spec=weight] a[data-marker]"), "an inherited value's marker");
    await wait(`document.activeElement?.id === "source-gsmarena-2008"`, "its model's source");
    expectMatch(
      await page.eval(`document.activeElement.textContent`),
      /GSMArena — Nokia 5320 XpressMusic - Full phone specifications.*RM-409's, which this type inherits/,
      "the source, its model's",
    );
    return {};
  },

  async "the tabs"() {
    await go("/products/RH-20", exBase);
    await wait(PHONE_READY, "the 6220's page");
    // the facts folded, each section with its counts; a click unfolds it
    expect(
      await page.eval(
        `[...document.querySelectorAll("details[data-section]")].filter((d) => d.open).map((d) => d.dataset.section)`,
      ),
      ["readings"],
      "only the short readings unfolded",
    );
    await click(sel("details[data-section=identity] > summary"), "Identity's fold");
    await wait(`${sel("details[data-section=identity]")}.open`, "unfolded");
    expectMatch(
      await page.eval(`${sel("details[data-section=identity] [data-cell='identity.announced']")}.textContent`),
      /Announced.*2003-03-11.*\[W\]/,
      "a cell in it",
    );
    // the keys move along the tabs
    await page.eval(`document.querySelector("[role=tab][data-tab=facts]").focus()`);
    await press("ArrowRight", "ArrowRight", 39);
    await wait(`location.search === "?tab=photos"`, "→ Photos");
    expect(await page.eval(`document.activeElement?.dataset.tab`), "photos", "the focus on the tab");
    const grid = await wait(
      `(() => { const g = document.querySelector("[data-testid=photo-grid]"); return g ? [...g.querySelectorAll("th[scope=row]")].map((h) => h.textContent) : null; })()`,
      "the pictures' grid",
    );
    expect(grid, ["dark grey", "pink"], "a row per colour");
    expect(await page.eval(`${sel("[data-grid-cell='pink|back'] img")} !== null`), true, "the pink back, drawn");
    expect(await page.eval(`${sel("[data-grid-cell='dark grey|left']")}.textContent`), "none", "a side not found");
    for (const [key, code, vk, tab] of [
      ["ArrowRight", "ArrowRight", 39, "hardware"],
      ["ArrowRight", "ArrowRight", 39, "builds"],
      ["ArrowRight", "ArrowRight", 39, "relations"],
      ["ArrowRight", "ArrowRight", 39, "questions"],
      ["End", "End", 35, "sources"],
      ["Home", "Home", 36, "facts"],
    ]) {
      await press(key, code, vk);
      await wait(`document.activeElement?.dataset.tab === "${tab}"`, `${key}: ${tab}`);
    }
    expect(await location(), "/products/RH-20", "Home: the Facts tab, the page's own address");
    expect(
      await page.eval(
        `[${sel("[data-testid=prev]")}.textContent.trim(), ${sel("[data-testid=next]")}.textContent.trim()]`,
      ),
      ["NHL-4J", "RM-409"],
      "the neighbours by designator",
    );
    await click(sel("[data-testid=next]"), "next");
    await wait(`${sel("[data-testid=product]")}?.dataset.product === "RM-409"`, "the next product type's page");
    return { grid };
  },

  async "a page whose account is not written"() {
    await go("/products/NHL-4J", exBase);
    await wait(PHONE_READY, "the 7250's page, its pictures drawn");
    expectMatch(
      await page.eval(`${sel("[data-testid=unwritten]")}.textContent`),
      /The account and the specification are not written yet.*unknown \[U\].*the pictures, the facts/,
      "what the page says it shows",
    );
    expect(
      await page.eval(
        `[${sel("[data-testid=spec]")}, ${sel("[data-testid=account]")}, ${sel("[data-testid=notable]")}]`,
      ),
      [null, null, null],
      "no empty cards",
    );
    // 25 pictures: seven in the strip, then a tile that opens the rest in the Photos tab
    expect(await page.eval(`document.querySelectorAll("[data-testid=strip] button[data-picture]").length`), 7, "seven");
    expectMatch(await page.eval(`${sel("[data-testid=strip-more]")}.textContent`), /\+18/, "the rest counted");
    await click(sel("[data-testid=strip-more]"), "the tile");
    await wait(`location.search === "?tab=photos" && document.querySelector("[data-testid=photo-grid]") !== null`);
    expect(
      await page.eval(
        `[...document.querySelectorAll("[data-testid=photo-grid] th[scope=col]")].map((h) => h.textContent)`,
      ),
      ["front", "back", "left", "right", "top", "bottom", "angled", "group"],
      "the views across",
    );
    expect(
      await page.eval(`document.querySelectorAll("[data-testid=photo-grid] tbody tr").length`),
      7,
      "six colours and the group's row",
    );
    return {};
  },

  // ---- the lists, over the worked examples' server ----

  async "the lists: the specification's facets"() {
    await go("/products?view=gallery&details.gallery=spec", exBase);
    await wait(`document.querySelectorAll("[data-card]").length === 14`, "fourteen cards: sixteen types");
    expect(await count(), "16 product types · 14 models", "the count: types and models");
    // a specification facet: the known values with their counts, then one bucket for the unknowns
    const facet = (id) =>
      page.eval(
        `[...document.querySelectorAll("[data-facet=${id}] label")].map((l) => l.textContent.trim() + " " + l.closest("[data-value]").querySelector("[data-count]").textContent)`,
      );
    expect(await facet("form_factor"), ["bar 6", "fold 1", "[U] unknown 9"], "the form's counts, [U] its own");
    expect(await facet("line"), ["A-series 3", "XpressMusic 2", "[U] unknown 11"], "the line's");
    await click(
      `${withText("[data-facet=line] label", "XpressMusic")}?.closest("[data-value]").querySelector("[role=checkbox]")`,
      "XpressMusic",
    );
    await wait(`${sel("[data-testid=count]")}?.textContent === "2 of 16 product types · 1 model"`, "the line ticked");
    expect(await location(), "/products?f.line=XpressMusic&view=gallery&details.gallery=spec", "the facet's address");
    // the card: its types, the specification, and the picture count on the picture's corner
    const card = await page.eval(
      `(() => { const c = document.querySelector("[data-card='RM-409']"); return { types: c.dataset.types, pictures: c.querySelector("[data-badge=pictures]")?.textContent, lines: [...c.querySelectorAll("[data-line]")].map((l) => l.textContent.trim()) }; })()`,
    );
    expect(
      card,
      {
        types: "RM-409,RM-417",
        pictures: "2 pictures",
        lines: ["5320 XpressMusic", "RM-409 · 417", "Jul 2008", "90 g · 108 × 46 × 15 mm", "XpressMusic"],
      },
      "the 5320's card",
    );
    // the query language knows the specification's fields
    await go(`/products?q=${encodeURIComponent("weight<91 has:spec")}`, exBase);
    await wait(`${sel("[data-testid=count]")}?.textContent.startsWith("3 of 16")`, "weight<91 has:spec");
    expect(await rowIds(), ["ZA-3", "RM-409"], "the A200 and the 5320, a model a row");
    return { card };
  },

  async "a model folded, its types apart"() {
    await go("/products?q=5320&cols=designator,model,types,line,weight_g", exBase);
    await wait(`document.querySelectorAll("[data-row]").length === 1`, "one row: the 5320");
    expect(await page.eval(`${sel("[data-row='RM-409']")}.dataset.model`), "2", "a model of two types");
    // the mouse unfolds it
    await click(sel("[data-row='RM-409'] button[aria-expanded]"), "the 5320's fold");
    await wait(`${sel("[data-row='RM-417'][data-member]")} !== null`, "its variant beneath it");
    expect(await rowIds(), ["RM-409", "RM-417"], "the model, then its type");
    // the keys: the arrows fold and unfold the marked model
    await page.eval(`document.querySelector("[data-testid=table]").focus()`);
    await press("Home", "Home", 36);
    await wait(`document.querySelector("[data-active=true]")?.dataset.row === "RM-409"`, "the model marked");
    await press("ArrowLeft", "ArrowLeft", 37);
    await wait(`document.querySelectorAll("[data-row]").length === 1`, "← folds it");
    await press("ArrowRight", "ArrowRight", 39);
    await wait(`document.querySelectorAll("[data-row]").length === 2`, "→ unfolds it");
    await click(sel("button[data-menu=variants]"), "the Variants menu");
    await click(sel("[role=menuitemradio][data-item=apart]"), "each type apart");
    await wait(`location.search.includes("variants=apart")`, "the choice in the address");
    await wait(
      `document.querySelectorAll("[data-row][data-model]").length === 0 && document.querySelectorAll("[data-row]").length === 2`,
    );
    expect(await count(), "2 of 16 product types", "no model to count");
    return {};
  },

  async "the timeline's lanes and lineage"() {
    await go("/products?view=timeline&axis=announced&details.timeline=compact", exBase);
    await wait(`${sel("[data-testid=timeline] [data-card]")} !== null`, "the timeline");
    await choose("lanes", "line");
    await wait(`location.search.includes("group=line")`, "the lanes in the address");
    const lanes = await wait(
      `(() => { const l = [...document.querySelectorAll("[data-testid=timeline] [data-lane]")].map((x) => x.dataset.lane); return l.length === 3 ? l : null; })()`,
      "three lanes",
    );
    expect(lanes, ["A-series", "XpressMusic", "[U] unknown"], "a lane per line, the unknown last");
    // scrolled, the lanes' labels pass under the head, which keeps its own label on top
    const head = await inWindow(1280, 400, async () => {
      const scroller = `${sel("[data-testid=timeline] [data-scroller=list]")}`;
      await wait(`${scroller}.scrollHeight > ${scroller}.clientHeight + 40`, "a timeline taller than its window");
      return page.eval(`(async () => {
        const s = ${scroller};
        s.scrollTop = 40;
        await new Promise(requestAnimationFrame);
        const r = document.querySelector("[data-testid=timeline-head]").firstElementChild.getBoundingClientRect();
        const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        return { scrolled: s.scrollTop, head: at?.closest("[data-testid=timeline-head]") !== null, text: at?.textContent };
      })()`);
    });
    expect(head, { scrolled: 40, head: true, text: "Line" }, "the head over the lanes' labels");
    // the lineage: an arrow from the A100 to its successor, the A200
    const arrow = await wait(
      `(() => { const p = document.querySelector("[data-lineage='ZA-1>ZA-3']"); if (!p) return null; const b = p.getBoundingClientRect(); const a = document.querySelector("[data-card='ZA-1']").getBoundingClientRect(); const c = document.querySelector("[data-card='ZA-3']").getBoundingClientRect(); return { starts: b.top >= a.top - 1 && b.left >= a.left - 1, ends: Math.abs(b.right - c.left) < 12 }; })()`,
      "the lineage's arrow",
    );
    expect(arrow, { starts: true, ends: true }, "from the A100's card to the A200's");
    expect(await page.eval(`${sel("[data-testid=lineage-count]")}.textContent.trim()`), "1 lineage link", "one link");
    await click(sel("[role=checkbox][data-check=lineage]"), "the Lineage check");
    await wait(`location.search.includes("lineage=0") && ${sel("[data-lineage]")} === null`, "the lineage hidden");
    return { lanes };
  },

  async "the family view"() {
    await go("/products/RM-417", exBase);
    await wait(PHONE_READY, "the 5320's variant");
    await click(sel("[data-testid=family-link]"), "Family and relatives");
    await wait(`location.pathname === "/products/RM-417/family"`, "the family's address");
    const types = await wait(
      `(() => { const t = [...document.querySelectorAll("[data-testid=types] [data-type]")]; return t.length === 2 && t.every((x) => x.querySelector("[data-testid=holds]").textContent !== "reading…") ? t.map((x) => x.dataset.type + ": " + x.querySelector("[data-testid=role]").textContent + "; " + x.querySelector("[data-testid=holds]").textContent) : null; })()`,
      "the model's types",
    );
    expect(
      types,
      [
        "RM-409: the model's own folder; its own folder: 5 paragraphs of the account, 16 cells of the specification, 2 pictures",
        "RM-417: inherits RM-409; overrides: spec.connectivity, spec.market; its model's pictures",
      ],
      "the model's own folder, and what its variant overrides",
    );
    expect(
      await page.eval(`${sel("[data-lineage=predecessor]")}.textContent`),
      "Predecessorthe 5700 XpressMusic (RM-230), the range's Symbian phone before it [W]",
      "the predecessor its specification names",
    );
    expect(
      await page.eval(`[...document.querySelectorAll("[data-testid=line] [data-model]")].map((m) => m.dataset.model)`),
      ["RM-409"],
      "its line's models (the fixture has one XpressMusic)",
    );
    await page.send("Runtime.evaluate", { expression: "history.back()" });
    await wait(`location.pathname === "/products/RM-417"`, "back");
    return { types };
  },

  async "compare, the specification first"() {
    await go("/compare?ids=RH-20,RM-409", exBase);
    const flagged = await wait(
      `(() => { const f = [...document.querySelectorAll("[data-spec] td[data-flagged]")]; return f.length === 5 ? f.map((td) => td.closest("[data-spec]").dataset.spec + ":" + [...td.parentElement.children].indexOf(td)) : null; })()`,
      "the cells whose sources differ",
    );
    expect(
      flagged,
      ["display:2", "battery:1", "endurance:1", "colours:1", "price:2"],
      "flagged: the 6220's battery, endurance and colours, the 5320's display and price",
    );
    expectMatch(
      await page.eval(`${sel("[data-spec=price]")}.textContent`),
      /^Price≠Differsunknown\s*\[U\]EUR 220, expected, before taxes and subsidies/,
      "an unknown said, the published price",
    );
    expect(
      await page.eval(`${sel("a[role=tab][aria-selected=true]")}.textContent`),
      "Specification",
      "the specification first",
    );
    await click(withText("button", "Only rows that differ"), "only the differing rows");
    await wait(`document.querySelectorAll("tr[data-spec][data-differs=false]").length === 0`, "the same rows gone");
    return { flagged };
  },

  async "the sentences found"() {
    await go(`/products?view=search&q=${encodeURIComponent('"FM radio"')}`, exBase);
    const hits = await wait(
      `(() => { const h = [...document.querySelectorAll("[data-hit]")]; return h.length === 4 ? h.map((x) => x.dataset.of + " " + x.dataset.hit + " " + x.querySelector("mark").textContent) : null; })()`,
      "the four sentences",
    );
    expect(
      hits,
      [
        "RH-20 about.overview FM stereo radio",
        "RH-20 spec.media FM stereo radio",
        "RM-409 about.inside FM radio",
        "RM-409 spec.media FM stereo radio",
      ],
      "each sentence, its cell, the words marked; the variant's inherited text not again",
    );
    expect(
      await page.eval(`${sel("[data-testid=search-count]")}.textContent`),
      "4 sentences in 2 product types",
      "what was found",
    );
    // a hit's cell leads to it on the phone's page
    await click(sel("[data-hits='RM-409'] [data-hit='about.inside'] a"), "the cell of a hit");
    await wait(
      `location.pathname === "/products/RM-409" && location.hash === "#cell-about.inside"`,
      "the phone's facts",
    );
    await wait(`document.activeElement?.id === "cell-about.inside"`, "the cell, focused");
    return { hits };
  },

  async "the family in a narrow window"() {
    await page.send("Emulation.setDeviceMetricsOverride", {
      width: 400,
      height: 720,
      deviceScaleFactor: 1,
      mobile: false,
    });
    try {
      await go("/products/RM-417/family", exBase);
      const layout = await wait(
        `(() => { const t = [...document.querySelectorAll("[data-testid=types] [data-type]")]; if (t.length !== 2) return null; const r = t.map((x) => x.getBoundingClientRect()); return { stacked: r[1].top >= r[0].bottom, inside: r.every((b) => b.right <= 400), overflow: (() => { const f = document.querySelector("[data-scroller=page]"); return f.scrollWidth - f.clientWidth; })() }; })()`,
        "the family, narrow",
      );
      expect(layout, { stacked: true, inside: true, overflow: 0 }, "the types stacked, nothing wider than the window");
      return layout;
    } finally {
      await page.send("Emulation.setDeviceMetricsOverride", {
        width: 1280,
        height: 720,
        deviceScaleFactor: 1,
        mobile: false,
      });
    }
  },

  "the reading pages: a product type": READING.product,
  "the reading pages: a family": READING.family,
  "the reading pages: hardware and an item": READING.hardware,
  "the reading pages: the comparison by its menus": READING.compare,
  "the reading pages: the types not written, named over the comparison": READING.unwritten,
  "the reading pages: a source by its address": READING.source,
  "the reading pages: the problems, each with its level": READING.problems,

  // ---- a narrow window with the mouse ----

  "820 mouse: the page links": () => inWindow(820, 1180, NARROW.links),
  "820 mouse: Settings": () => inWindow(820, 1180, NARROW.settings),
  "820 mouse: the facets": () => inWindow(820, 1180, NARROW.facets),
  "820 mouse: the top bar fits": () => inWindow(820, 1180, NARROW.topBar),
  "820 mouse: the panel as a sheet": () => inWindow(820, 1180, NARROW.panel),
  "820 mouse: the palette": () => inWindow(820, 1180, NARROW.palette),

  async "Back and Forward: a list, its panel, a page, the comparison"() {
    await go("/");
    await page.eval(`window.localStorage.removeItem("ngfxe.catalog.compare")`);
    await go("/products?view=table");
    await click(`document.querySelector("[data-row='ZA-1'] a[href='/products/ZA-1']")`, "the row's link");
    await wait(`${sel("[data-testid=panel]")}?.dataset.product === "ZA-1"`, "the panel");
    await click(sel("[data-testid=open-as-page]"), "Open page");
    await wait(`${sel("[data-testid=product]")}?.dataset.product === "ZA-1"`, "the page");
    await click(sel("[data-testid=compare-link]"), "Compare");
    await wait(`location.pathname === "/compare"`, "the comparison");
    const title = () => page.eval(`document.querySelector("main [data-page-title]")?.textContent ?? ""`);
    const seen = [];
    for (const [move, want, check] of [
      ["back", "/products/ZA-1", `${sel("[data-testid=product]")} !== null`],
      ["back", "/products?open=ZA-1", `${sel("[data-testid=panel]")}?.dataset.product === "ZA-1"`],
      ["back", "/products?view=table", `${sel("[data-testid=panel]")} === null && ${sel("[data-row]")} !== null`],
      ["forward", "/products?open=ZA-1", `${sel("[data-testid=panel]")}?.dataset.product === "ZA-1"`],
      ["forward", "/products/ZA-1", `${sel("[data-testid=product]")} !== null`],
      ["forward", "/compare", `location.pathname === "/compare"`],
    ]) {
      await page.eval(`history.${move}()`);
      await wait(check, `${move} to ${want}`);
      expect(await location(), want, `${move}: the address`);
      seen.push(await title());
    }
    return { seen };
  },

  async "the panel opened and closed by Back keeps the list's scroll"() {
    return inWindow(1280, 420, async () => {
      await go("/products?view=table&variants=apart");
      const list = sel("[data-scroller=list]");
      await wait(`${list} !== null && ${list}.scrollHeight > ${list}.clientHeight + 100`, "a list that scrolls");
      await page.eval(`${list}.scrollTop = 120`);
      const link = `[...document.querySelectorAll("[data-row] a[href^='/products/']")].find((a) => { const r = a.getBoundingClientRect(); const l = ${list}.getBoundingClientRect(); return r.top > l.top + 40 && r.bottom < l.bottom; })`;
      // the click centres the link first: the place before the panel is the centred one
      await middleOf(link, "a row's link in view");
      const before = await page.eval(`${list}.scrollTop`);
      await click(link, "a row's link in view");
      await wait(`${sel("[data-testid=panel]")} !== null`, "the panel");
      const top = await page.eval(`${list}.scrollTop`);
      if (Math.abs(top - before) > 8) throw new Error(`the list moved as the panel opened: ${before} then ${top}`);
      await page.eval(`history.back()`);
      await wait(`${sel("[data-testid=panel]")} === null`, "Back closed the panel");
      expect(await page.eval(`${list}.scrollTop`), top, "the list kept its place as the panel closed");
      return { top };
    });
  },

  "1440 mouse: Back from a page keeps the list's scroll and filters": () => inWindow(1440, 420, NARROW.backToList),

  async "a page's tabs keep the focus and the history"() {
    await go("/hardware");
    await wait(`${sel("[role=tab][aria-selected=true]")}?.textContent.startsWith("Items")`, "the Items tab");
    const entries = await page.eval(`history.length`);
    await page.eval(`${sel("[role=tab][aria-selected=true]")}.focus()`);
    for (const [part, words] of [
      ["kinds", "Kinds"],
      ["families", "Families and nodes"],
    ]) {
      await press("ArrowRight", "ArrowRight", 39);
      await wait(`location.search === "?part=${part}"`, `→ ${words}`);
      await wait(`document.activeElement?.getAttribute("role") === "tab"`, `${words}: the focus on its tab`);
      expectMatch(await page.eval(`document.activeElement.textContent`), new RegExp(`^${words}`), "the tab focused");
    }
    expect(await page.eval(`history.length`), entries, "no history entry");
    return { entries };
  },

  async "the splitters move with the arrow keys"() {
    await go("/products?view=table&open=ZA-1");
    await wait(`${sel("[data-testid=panel]")} !== null`, "the panel");
    const moved = {};
    for (const [label, key, code, vk, sign] of [
      ["Resize the filters", "ArrowRight", "ArrowRight", 39, 1],
      ["Resize the panel", "ArrowLeft", "ArrowLeft", 37, 1],
    ]) {
      const splitter = sel(`[role=separator][aria-label='${label}']`);
      await page.eval(`${splitter}.focus()`);
      const before = Number(await page.eval(`${splitter}.getAttribute("aria-valuenow")`));
      await press(key, code, vk);
      await wait(`Number(${splitter}.getAttribute("aria-valuenow")) === ${before + 16 * sign}`, `${label}: a step`);
      await press("Home", "Home", 36);
      const home = Number(await page.eval(`${splitter}.getAttribute("aria-valuenow")`));
      moved[label] = [before, before + 16 * sign, home];
    }
    return moved;
  },

  async themes() {
    // dark unless a mode is kept, whatever the system's
    await go("/");
    await page.eval(`window.localStorage.removeItem("ngfxe.mode")`);
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    try {
      await go("/");
      await wait(`document.documentElement.dataset.mode === "dark"`, "dark by default");
      const dark = await page.eval(`getComputedStyle(document.body).backgroundColor`);
      // Settings › Light, kept under the key every ngfxe page reads
      await click(sel("[data-top-bar] button[aria-label='Settings']"), "Settings");
      await wait(`document.querySelector("[role=menu]") !== null`, "the Settings menu");
      await click(withText("[role=menu] [role=menuitemradio]", "Light"), "Light");
      await wait(`document.documentElement.dataset.mode === "light"`, "light chosen");
      expect(await page.eval(`window.localStorage.getItem("ngfxe.mode")`), "light", "the mode kept");
      const light = await page.eval(`getComputedStyle(document.body).backgroundColor`);
      if (dark === light) throw new Error(`the mode changes nothing: ${dark} both ways`);
      // the first frame of a page load is light too: the boot script's alone, the page's module held back
      const first = await withoutModule(
        "/products",
        `({ mode: document.documentElement.dataset.mode, background: getComputedStyle(document.body).backgroundColor, ran: document.getElementById("root").childElementCount > 0 })`,
      );
      expect(first, { mode: "light", background: light, ran: false }, "the first frame, light kept");
      return { dark, light };
    } finally {
      await page.eval(`window.localStorage.removeItem("ngfxe.mode")`).catch(() => {});
      await page.send("Emulation.setEmulatedMedia", { features: [] });
    }
  },
};

/** The steps under a finger, in a phone's window. */
const FINGER_STEPS = {
  "390 finger: the page links": NARROW.links,
  "390 finger: Settings": NARROW.settings,
  "390 finger: the facets": NARROW.facets,
  "390 finger: the top bar fits": NARROW.topBar,
  "390 finger: the views' names fit": NARROW.views,
  "390 finger: the panel as a sheet": NARROW.panel,
  "390 finger: the palette": NARROW.palette,
  "390 finger: Back from a page keeps the list's scroll and filters": NARROW.backToList,

  async "390 finger: a tap opens the filter help"() {
    await go("/products?view=table");
    await click(sel("button[aria-label='Writing a filter']"), "the filter help's button");
    await wait(`document.querySelector("[role=dialog]") !== null`, "the filter help", 5000);
    await press("Escape", "Escape", 27);
    await wait(`document.querySelector("[role=dialog]") === null`, "the filter help closed", 5000);
    return {};
  },

  async "390 finger: the filter help's close button"() {
    await go("/products?view=table");
    await click(sel("button[aria-label='Writing a filter']"), "the filter help's button");
    await wait(`document.querySelector("[role=dialog]") !== null`, "the filter help", 5000);
    const close = await settled(sel("[role=dialog] button[aria-label='Close']"));
    await press("Escape", "Escape", 27);
    if (close?.on !== true) throw new Error(`the close button is not on screen: ${js(close)}`);
    return { close };
  },

  async "390 finger: the facets' values and the chips"() {
    await go("/products?view=table");
    await click(withText("button", "Filters"), "Filters");
    await wait(
      `document.querySelector("[role=dialog] [data-facet=family] [data-value]") !== null`,
      "the facets' sheet",
    );
    await settled(sel("[role=dialog]"));
    // a value's row is a finger's height; its check and its leave-out button each take a tap
    const pitch = await page.eval(
      `(() => { const r = [...document.querySelectorAll("[data-facet=family] [data-value]")].map((v) => Math.round(v.getBoundingClientRect().height)); return Math.min(...r); })()`,
    );
    if (pitch < 44) throw new Error(`a value's row is ${pitch} px, under a finger's 44`);
    await click(
      `${withText("[data-facet=family] label", "UPP")}?.closest("[data-value]").querySelector("[role=checkbox]")`,
      "UPP",
    );
    await wait(`location.search.includes("f.family=upp")`, "the tick in the address");
    await click(
      `${withText("[data-facet=family] label", "RAP")}?.closest("[data-value]").querySelector("button[aria-pressed]")`,
      "leave out RAP",
    );
    await wait(`location.search.includes("x.family=rap")`, "the leave-out in the address");
    await press("Escape", "Escape", 27);
    await wait(`document.querySelector("[role=dialog]") === null`, "the sheet closed", 5000);
    expect(
      await page.eval(`${withText("button", "Filters")}.textContent.trim()`),
      "Filters (1)",
      "the filters counted",
    );
    // the chips: each one's button takes its filter off
    await click(`${sel("[data-chip='f.family.upp'] button")}`, "UPP's chip");
    await wait(`!location.search.includes("f.family=upp")`, "the chip's filter off");
    const overflow = await page.eval(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
    expect(overflow, 0, "nothing wider than the window");
    return { pitch };
  },

  async "390 finger: the columns"() {
    await go("/products?view=table");
    // a phone's list folds the view's controls under Options
    await click(withText("button", "Options"), "Options");
    await click(withText("button", "Columns…"), "Columns…");
    await wait(`document.querySelector("[data-testid=fields-dialog]") !== null`, "the columns dialog");
    const dialog = await settled(sel("[role=dialog]"));
    if (dialog?.on !== true) throw new Error(`the columns dialog is not on screen: ${js(dialog)}`);
    await click(sel("[data-testid=fields-dialog] [data-field=weight_g]"), "the weight's check");
    await wait(`location.search.includes("weight_g")`, "the column in the address");
    await press("Escape", "Escape", 27);
    await wait(`document.querySelector("[role=dialog]") === null`, "the dialog closed", 5000);
    return { dialog };
  },

  async "390 finger: the timeline"() {
    await go("/products?view=timeline&group=family");
    await wait(`document.querySelectorAll("[data-testid=timeline] [data-card]").length > 0`, "the timeline's cards");
    // its date, lanes and lineage fold under Options with the view's other controls
    const axis = `${sel("select[data-select=axis]")}`;
    expect(await page.eval(`${axis}.offsetWidth`), 0, "the date field folded");
    const scroller = await page.eval(
      `Math.round(${sel("[data-testid=timeline] [data-scroller=list]")}.getBoundingClientRect().height)`,
    );
    if (scroller < 400) throw new Error(`the timeline's lanes have ${scroller} px of the window's 844`);
    await click(withText("button", "Options"), "Options");
    await wait(`${axis}.offsetWidth > 0`, "the date field under Options");
    const overflow = await page.eval(`document.documentElement.scrollWidth - document.documentElement.clientWidth`);
    expect(overflow, 0, "nothing wider than the window");
    return { scroller };
  },

  async "390 finger: the gallery"() {
    await go("/products?view=gallery&sort=designator");
    await wait(`document.querySelectorAll("[data-card]").length > 1`, "the cards in view");
    const cards = await page.eval(
      `(() => { const c = [...document.querySelectorAll("[data-card]")].map((x) => x.getBoundingClientRect()); return { right: Math.max(...c.map((r) => r.right)), width: Math.round(c[0].width), perLine: c.filter((r) => Math.abs(r.top - c[0].top) < 1).length }; })()`,
    );
    if (cards.right > 390) throw new Error(`a card past the window's edge: ${js(cards)}`);
    // a tap opens the product type in the panel's sheet
    await click(sel("[data-card] a"), "the first card");
    await wait(`${sel("[role=dialog] [data-testid=panel-product]")} !== null`, "the panel's sheet");
    await press("Escape", "Escape", 27);
    await wait(`${sel("[data-testid=panel]")} === null`, "the sheet closed");
    return cards;
  },
  "390 finger: a product type": READING.product,
  "390 finger: a family": READING.family,
  "390 finger: hardware and an item": READING.hardware,
  "390 finger: the comparison by its menus": READING.compare,
  "390 finger: the types not written, named over the comparison": READING.unwritten,
  "390 finger: an overview's bar": READING.overview,
  "390 finger: a source by its address": READING.source,
  "390 finger: the problems": READING.problems,
};

/** The page's own requests that reached a server, by document load and reading. */
function fetchedByLoad() {
  const loads = new Map();
  for (const r of requests.values()) {
    if (r.cached || r.type === "Document" || r.reading === "") continue;
    const path = new URL(r.url).pathname;
    // the event stream closes while the page is hidden and opens again when it shows
    if (path === "/api/events") continue;
    const key = `${r.loader} ${r.reading}`;
    if (!loads.has(key)) loads.set(key, []);
    loads.get(key).push(r.url);
  }
  return loads;
}

/** The checks over a run's requests and console; the console's comes last. */
const RUN_ENDS = {
  "one index a page load"() {
    const fetched = [...fetchedByLoad()].map(([key, urls]) => ({
      key,
      index: urls.filter((u) => new URL(u).pathname === "/api/catalog").length,
    }));
    const loads = new Set([...requests.values()].filter((r) => r.page && r.reading !== "").map((r) => r.loader));
    const none = [...loads].filter((loader) => !fetched.some((f) => f.key.startsWith(`${loader} `) && f.index > 0));
    // at most one a reading: a newer one is read whole, its index too; a reading may hold pictures alone (their
    // answers name none, so they count under the server's reading as heard)
    const twice = fetched.filter((f) => f.index > 1);
    if (none.length > 0 || twice.length > 0)
      throw new Error(`not one index a load and reading: ${js({ none: none.length, twice: twice.slice(0, 20) })}`);
    return { loads: loads.size, readings: fetched.length };
  },

  "no address twice in a reading"() {
    const twice = [];
    for (const urls of fetchedByLoad().values()) {
      const seen = new Set();
      for (const u of urls) {
        if (seen.has(u) && !twice.includes(u)) twice.push(u);
        seen.add(u);
      }
    }
    if (twice.length > 0) throw new Error(`fetched again in one load and reading: ${js(twice.slice(0, 20))}`);
    return {};
  },

  "console and requests"() {
    const urls = [...requests.values()].map((r) => r.url);
    const elsewhere = urls.filter(
      (url) =>
        !url.startsWith(base) && !url.startsWith(exBase) && !url.startsWith("about:") && !url.startsWith("data:"),
    );
    if (problems.length > 0 || elsewhere.length > 0) throw new Error(js({ elsewhere, problems }));
    return { requests: urls.length };
  },
};

/** Steps expected to fail, each with why. Such a step's failure does not fail the run; its passing does, so the list
 *  only shrinks. */
const KNOWN = {};

let failed = 0;
const ran = [];

/** Runs a step and prints its line: ok, a known failure, or a failure. */
async function runStep(name, step) {
  const started = Date.now();
  const known = KNOWN[name];
  ran.push(name);
  try {
    const result = await step();
    if (known !== undefined) failed++;
    console.log(
      js({
        step: name,
        ok: known === undefined,
        ms: Date.now() - started,
        ...(known === undefined ? {} : { error: `known to fail (${known}), but passed: take it off KNOWN` }),
        ...result,
      }),
    );
  } catch (e) {
    if (known === undefined) failed++;
    console.log(
      js({
        step: name,
        ok: false,
        ...(known === undefined ? {} : { known }),
        ms: Date.now() - started,
        error: e.message,
        at: await location().catch(() => "?"),
      }),
    );
  }
}

const RUNS = [
  ["mouse", STEPS],
  ["finger", FINGER_STEPS],
];

try {
  for (const [kind, steps] of RUNS) {
    const chosen = Object.entries(steps).filter(([name]) => only.length === 0 || only.includes(name));
    if (chosen.length === 0) continue;
    await openBrowser(kind);
    try {
      for (const [name, step] of chosen) await runStep(name, step);
      for (const [name, check] of Object.entries(RUN_ENDS)) await runStep(`${name}, ${kind}`, check);
    } finally {
      await browser.close();
      browser = null;
    }
  }
  const stale = Object.keys(KNOWN).filter((name) => only.length === 0 && !ran.includes(name));
  if (stale.length > 0) {
    failed++;
    console.log(js({ step: "KNOWN", ok: false, error: `no such step: ${stale.join(", ")}` }));
  }
} finally {
  if (browser !== null) await browser.close();
  await server.stop();
  await examples.stop();
  cleanup();
}
console.log(failed === 0 ? "e2e: every step passed" : `e2e: ${failed} step(s) failed`);
process.exit(failed === 0 ? 0 : 1);

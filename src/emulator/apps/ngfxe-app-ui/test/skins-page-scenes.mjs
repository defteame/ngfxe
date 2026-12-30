// SPDX-License-Identifier: MPL-2.0
// The Skins page's scenes (e2e.mjs runs them by name) on the demo core's library as a person's may be
// (`?core=demo&skins=library`: a draft; three of the person's own, one with three looks fitting two phones, one this
// version cannot use; three built in, one with three looks and a plain phone of every model). Each drives the page by a
// real mouse or a finger and the keyboard, and checks the gallery's columns at each window (a row's cards sharing their
// rows), the look switcher, the cards' Preview, their menus and the empty library; at every window the visual detectors
// (`./visual-checks.mjs`), the words' contrast (4.5:1) and the chips' (3:1), every control in sight without hover, and
// under a finger each 44 px by box or hit area. Each returns `{ ok, scene, checks, steps, shots, findings }` as the
// editor's scenes do (`./skin-editor-scenes.mjs`).
// - `skins-page-gallery`: under a mouse at 1440, 1180 and 1024 px (three, three and two cards a row); at 1440 a look
//   switched by a click and by the arrow keys, the card's top hovered and clicked (the Preview on that look, the focus
//   back on it as it closes), an own package's ⋯ (Duplicate…, Rename…, Delete…), the ways in in My skins' head.
// - `skins-page-touch`: under a finger at 820 and 390 px (two cards a row, then one): a chip tapped, the card's top
//   tapped (its Preview), a ⋯ tapped (an action sheet with 44 px rows), every control 44 px.
// - `skins-page-empty` (`skins=none`): My skins' quiet row saying how to start, New skin…, Import… and Import folder…
//   in its head, no Built in section, at 1440 px under a mouse and 390 px under a finger.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { VISUAL_CHECKS } from "./visual-checks.mjs";

/** The detector rules whose findings fail a scene: what a person sees wrong on this page. */
const HARD = new Set(["clip", "truncated", "scrollbar", "edge", "ring", "z", "surface", "bar"]);

/** My skins' head's buttons (its ways in). */
const MINE_HEAD = '[data-slot="section-head"]:has(#ngfxe-skins-mine) button';
/** My skins' ways in, by their names (New skin…'s is its accessible name: on a phone's page it shows a short word). */
const MINE_WAYS = "New skin…,Import…,Import folder…";

/** A text's least contrast against its ground, and a chip's edge or fill against the card's. */
const TEXT_CONTRAST = 4.5;
const UI_CONTRAST = 3;

/** The windows: each one's size, its pointer, and the columns the gallery lays its cards in there. */
export const WINDOWS = {
  1440: { width: 1440, height: 900, finger: false, columns: 3 },
  1180: { width: 1180, height: 820, finger: false, columns: 3 },
  1024: { width: 1024, height: 768, finger: false, columns: 2 },
  820: { width: 820, height: 1180, finger: true, columns: 2 },
  390: { width: 390, height: 844, finger: true, columns: 1 },
};

/** What the page shows of itself, in the page: each gallery's columns (distinct left edges of its first row), its
 *  section labels, whether it scrolls sideways, the controls hidden without hover and those under 44 px (`finger`), the
 *  words under 4.5:1 and the chips under 3:1 against their ground (colours read through a canvas; a translucent ground
 *  mixed over what is under it). */
const PAGE = (finger) => `(() => {
  const ctx = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgba = (c) => {
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = "#000";
    ctx.fillStyle = c;
    ctx.fillRect(0, 0, 1, 1);
    const d = ctx.getImageData(0, 0, 1, 1).data;
    return [d[0], d[1], d[2], d[3] / 255];
  };
  const over = (top, under) => {
    const a = top[3];
    return [0, 1, 2].map((i) => top[i] * a + under[i] * (1 - a)).concat(1);
  };
  const lum = (c) => {
    const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
    return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
  };
  const ratio = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  const ground = (el) => {
    const layers = [];
    for (let e = el; e; e = e.parentElement) {
      const c = rgba(getComputedStyle(e).backgroundColor);
      if (c[3] > 0) layers.push(c);
      if (c[3] >= 1) break;
    }
    let g = rgba(getComputedStyle(document.body).backgroundColor);
    if (g[3] < 1) g = [255, 255, 255, 1];
    for (const l of layers.reverse()) g = over(l, g);
    return g;
  };
  const name = (el) => (el.getAttribute("aria-label") || el.textContent || "").trim().replace(/\\s+/g, " ").slice(0, 40);
  const out = { columns: {}, rows: [], labels: [], sideways: 0, hidden: [], small: [], text: [], chips: [] };
  for (const list of document.querySelectorAll("main ul[aria-labelledby]")) {
    const cards = [...list.querySelectorAll(":scope > li")].map((li) => li.getBoundingClientRect());
    if (cards.length === 0) continue;
    const top = Math.min(...cards.map((r) => r.top));
    out.columns[list.getAttribute("aria-labelledby")] = new Set(cards.filter((r) => Math.abs(r.top - top) < 1).map((r) => Math.round(r.left))).size;
    // a gallery row's cards share their rows: each card's looks and its actions start at one y across the row
    const lis = [...list.querySelectorAll(":scope > li")];
    const first = lis.filter((li) => Math.abs(li.getBoundingClientRect().top - top) < 1);
    for (const part of ["[data-skin-looks-row]", "[data-skin-actions]"]) {
      const ys = first.map((li) => li.querySelector(part)?.getBoundingClientRect().top).filter((y) => y !== undefined);
      if (ys.length > 1 && Math.max(...ys) - Math.min(...ys) > 0.5)
        out.rows.push(list.getAttribute("aria-labelledby") + " " + part + " " + ys.map((y) => Math.round(y)).join("/"));
    }
  }
  out.labels = [...document.querySelectorAll('main [data-slot="section-label"]')].map((e) => e.textContent);
  out.sideways = document.scrollingElement.scrollWidth - document.scrollingElement.clientWidth;
  for (const el of document.querySelectorAll("main button, main [role=radio]")) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) continue;
    const s = getComputedStyle(el);
    if (s.visibility === "hidden" || Number(s.opacity) < 0.5) out.hidden.push(name(el));
    if (${String(finger)}) {
      const a = getComputedStyle(el, "::after");
      const reach = a.position === "absolute" ? Math.max(0, -(parseFloat(a.top) || 0)) : 0;
      if (r.width + 2 * reach < 43.5 || r.height + 2 * reach < 43.5)
        out.small.push(name(el) + " " + Math.round(r.width + 2 * reach) + "x" + Math.round(r.height + 2 * reach));
    }
  }
  const W = innerWidth, H = innerHeight;
  for (const el of document.querySelectorAll("main *")) {
    const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim() !== "");
    if (!own || el.closest("[aria-hidden='true'], .sr-only")) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.bottom < 0 || r.top > H || r.right < 0 || r.left > W) continue;
    const s = getComputedStyle(el);
    const fg = over(rgba(s.color), ground(el));
    const c = ratio(fg, ground(el));
    if (c < ${TEXT_CONTRAST}) out.text.push(name(el) + " " + c.toFixed(2));
  }
  // a chip told apart from the card: its edge or its fill against the card's ground, the one shown its mark too
  for (const el of document.querySelectorAll("main [role=radio]")) {
    const s = getComputedStyle(el);
    const g = ground(el.parentElement);
    const edge = over(rgba(s.borderTopColor), g);
    const fill = over(rgba(s.backgroundColor), g);
    const c = Math.max(ratio(edge, g), ratio(fill, g));
    if (c < ${UI_CONTRAST} && el.getAttribute("aria-checked") === "true") out.chips.push(name(el) + " " + c.toFixed(2));
  }
  return out;
})()`;

/** A scene: its body runs with its own context `c`: `open(window, query)` opens a fresh page at a window (`WINDOWS`'s)
 *  with the demo core's library state; `check` records a check; `look(label)` keeps the screen with the page's findings
 *  and checks them; `step` notes what was done. */
function scene(name, body) {
  return async (open, env = {}) => {
    const r = { ok: false, scene: name, checks: {}, steps: [], shots: [], findings: [], errors: [] };
    let n = 0;
    const pages = [];
    const c = {
      env,
      step: (s) => r.steps.push(s),
      check(what, ok, seen = undefined) {
        r.checks[what] = { ok: Boolean(ok), ...(ok || seen === undefined ? {} : { seen }) };
        return Boolean(ok);
      },
      async open(win, query) {
        const pg = await open(win, query);
        pages.push(pg);
        return pg;
      },
      /** Closes a finished page now (a many-window scene keeps one browser at a time), keeping its errors. */
      async done(pg) {
        const at = pages.indexOf(pg);
        if (at >= 0) pages.splice(at, 1);
        r.errors.push(...pg.errors);
        await pg.close();
      },
      /** The screen kept where the driver names a folder, with what was read of it. */
      async keep(p, label, facts) {
        if (!env.shots) return;
        const dir = join(env.shots, name);
        mkdirSync(dir, { recursive: true });
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        const file = join(dir, `${String(++n).padStart(2, "0")}-${label}.png`);
        writeFileSync(file, Buffer.from(data, "base64"));
        writeFileSync(`${file.slice(0, -4)}.json`, JSON.stringify({ scene: name, label, facts }, null, 1));
        r.shots.push(file);
      },
      /** Keeps the screen (where the driver names a folder) and checks it: no hard detector findings, and the page's
       *  own facts as they must be at this window (`PAGE`); returns the facts. `page` false: another page (Home, a
       *  model's page), its content held to the detectors alone (its bar's title gives way to its tools by design). */
      async look(p, win, label, { page = true } = {}) {
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: -1, y: -1 }).catch(() => undefined);
        await sleep(200);
        const top = page ? -Infinity : await p.eval(`document.querySelector("main")?.getBoundingClientRect().top ?? 0`);
        const findings = JSON.parse(await p.eval(VISUAL_CHECKS)).filter(
          (f) => HARD.has(f.rule) && (f.box?.[1] ?? 0) >= top - 0.5,
        );
        const facts = await p.eval(PAGE(win.finger));
        r.findings.push(...findings.map((f) => ({ ...f, shot: label })));
        c.check(
          `${label}: the detectors find nothing`,
          findings.length === 0,
          findings.map((f) => `${f.rule}: ${f.el} ${f.detail}`),
        );
        c.check(`${label}: no sideways scroll`, facts.sideways <= 1, facts.sideways);
        // the Skins page's own facts (another page's controls and words are its own audit's)
        if (page) {
          c.check(`${label}: nothing hidden until hovered`, facts.hidden.length === 0, facts.hidden);
          if (win.finger) c.check(`${label}: every control 44 px`, facts.small.length === 0, facts.small);
          c.check(`${label}: the words at ${String(TEXT_CONTRAST)}:1`, facts.text.length === 0, facts.text);
          c.check(`${label}: the look shown marked at ${String(UI_CONTRAST)}:1`, facts.chips.length === 0, facts.chips);
        }
        if (env.shots) {
          const dir = join(env.shots, name);
          mkdirSync(dir, { recursive: true });
          const { data } = await p.send("Page.captureScreenshot", { format: "png" });
          const file = join(dir, `${String(++n).padStart(2, "0")}-${label}.png`);
          writeFileSync(file, Buffer.from(data, "base64"));
          writeFileSync(`${file.slice(0, -4)}.json`, JSON.stringify({ scene: name, label, facts, findings }, null, 1));
          r.shots.push(file);
        }
        return facts;
      },
    };
    try {
      await body(c);
    } catch (e) {
      r.error = String(e?.stack ?? e?.message ?? e)
        .split("\n")
        .slice(0, 3)
        .join(" | ");
    } finally {
      for (const pg of pages) {
        r.errors.push(...pg.errors);
        await pg.close();
      }
    }
    r.ok = r.error === undefined && r.errors.length === 0 && Object.values(r.checks).every((x) => x.ok);
    return r;
  };
}

// ---- the page's ways ----

/** The centre of the first `sel` on the page (scrolled into the window's middle first), or a throw. */
async function centreOf(p, sel) {
  const at = await p.eval(`(() => {
    const el = document.querySelector(${JSON.stringify(sel)});
    if (!el) return null;
    el.scrollIntoView({ block: "center" });
    const r = el.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  })()`);
  if (at === null) throw new Error(`no ${sel} on the page`);
  await sleep(150);
  return p.eval(`(() => {
    const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  })()`);
}

/** A mouse's click on `sel`'s centre (`at`: a point of its own instead). */
async function click(p, sel, at = null) {
  const c = at ?? (await centreOf(p, sel));
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: c.x, y: c.y });
  await p.click(c.x, c.y);
  await sleep(300);
}

/** A finger's tap on `sel`'s centre. */
async function tap(p, sel) {
  const c = await centreOf(p, sel);
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: c.x, y: c.y }] });
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await sleep(400);
}

/** A key pressed and let go. */
async function key(p, k, code, keyCode) {
  for (const type of ["keyDown", "keyUp"])
    await p.send("Input.dispatchKeyEvent", { type, key: k, code, windowsVirtualKeyCode: keyCode });
  await sleep(200);
}

/** Waits for `expr` (a page expression) to be true. */
const when = (p, expr, what, ms = 10000) => until(() => p.eval(`(${expr}) || null`), ms, what);

/** The Skins page from Home's bar, its cards and their tiles drawn. */
async function toSkins(p, first = '[data-skin-package="demo-plain"]') {
  await when(p, `!!document.querySelector('button[aria-label="Skin editor"]')`, "Home's Skin editor");
  await p.eval(`document.querySelector('button[aria-label="Skin editor"]').click()`);
  await when(p, `!!document.getElementById("ngfxe-skins-h")`, "the skin library");
  if (first !== null) {
    await when(p, `!!document.querySelector(${JSON.stringify(first)})`, "its cards");
    await when(
      p,
      `[...document.querySelectorAll("[data-skin-tile]")].every((t) => !t.querySelector("img") || t.querySelector("img").complete)`,
      "its tiles drawn",
    );
  }
  await sleep(300);
}

const COLOURS = '[data-skin-package="demo-colours"]';

/** The colours card's tile's look and its picture's address. */
const tileOf = (p) =>
  p.eval(`(() => {
    const t = document.querySelector('${COLOURS} [data-skin-tile]');
    return { look: t?.dataset.skinTile ?? null, src: t?.querySelector("img")?.getAttribute("src") ?? null };
  })()`);

/** Each model picture on the page (Home's cards, a model page's head) as it stands in its tile: its product, whether
 *  its picture names the phone's frame, how far that frame runs past the tile each way (px, positive past), and how
 *  much of the tile's width and height it takes less the inset (the larger the fit's, 1 at best). The frame is in the
 *  pixels of the skin's whole picture, so a small copy (its `card/` folder's) is measured by the size of that one, read
 *  once a page. A picture turned, enlarged or moved on its tile is measured as it lies: from the middle of its box
 *  through what turns and scales it (`transform`, `rotate`, `scale`), its own and those of all it stands in. Not drawn
 *  yet: `drawn` false. `view`: some of the tile is in the window. */
const MODEL_PICTURES = `Promise.all([...document.querySelectorAll("[data-model-picture]")].map(async (tile) => {
  const img = tile.querySelector("img");
  const t = tile.getBoundingClientRect();
  const product = tile.closest("[data-product]")?.dataset.product ?? "page";
  const view = t.bottom > 0 && t.top < innerHeight;
  if (!img || !img.complete || img.naturalWidth === 0 || img.classList.contains("invisible"))
    return { product, view, drawn: false };
  const r = img.getBoundingClientRect();
  const f = img.dataset.frame ? img.dataset.frame.split(",").map(Number) : null;
  const whole = img.currentSrc.replace("/card/", "/");
  const wide = (globalThis.ngfxeWholeWidths ??= {});
  if (whole !== img.currentSrc)
    wide[whole] ??= (async () => {
      const i = new Image();
      i.src = whole;
      await i.decode();
      return i.naturalWidth;
    })();
  const style = getComputedStyle(img);
  const [w, h] = [parseFloat(style.width), parseFloat(style.height)];
  const k = w / ((await wide[whole]) ?? img.naturalWidth);
  // a move is in the box's middle already
  const turn = new DOMMatrix();
  for (let e = img; e !== null; e = e.parentElement) {
    const s = getComputedStyle(e);
    const own = new DOMMatrix();
    if (s.rotate !== "none") own.rotateSelf(parseFloat(s.rotate));
    if (s.scale !== "none") {
      const [sx, sy = sx] = s.scale.split(" ").map(Number);
      own.scaleSelf(sx, sy);
    }
    turn.preMultiplySelf(own.multiplySelf(new DOMMatrix(s.transform)));
  }
  turn.e = turn.f = 0;
  const at = (x, y) => {
    const d = turn.transformPoint(new DOMPoint(x * k - w / 2, y * k - h / 2));
    return [(r.left + r.right) / 2 + d.x, (r.top + r.bottom) / 2 + d.y];
  };
  const box = ([x0, y0], [x1, y1]) => ({
    left: Math.min(x0, x1),
    top: Math.min(y0, y1),
    right: Math.max(x0, x1),
    bottom: Math.max(y0, y1),
  });
  const b = f ? box(at(f[0], f[1]), at(f[0] + f[2], f[1] + f[3])) : r;
  const inset = 3;
  return {
    product,
    view,
    drawn: true,
    framed: f !== null,
    past: Math.max(t.left - b.left, t.top - b.top, b.right - t.right, b.bottom - t.bottom),
    fit: Math.max((b.right - b.left) / (t.width - 2 * inset), (b.bottom - b.top) / (t.height - 2 * inset)),
  };
}))`;

/** The page's model pictures once `ready` holds of them, else as they stand after 15 s. */
const picturesWhen = (p, ready, what) =>
  until(
    async () => {
      const all = await p.eval(MODEL_PICTURES);
      return ready(all) ? all : null;
    },
    15000,
    what,
  ).catch(() => p.eval(MODEL_PICTURES));

/** Each model picture whole in its tile and as large as it allows (`MODEL_PICTURES`): at least `count` pictures, each
 *  framed, its frame inside the tile (half a pixel's slack) and filling it one way (to a pixel). A picture is asked for
 *  as its tile comes near the window: those in the first view are looked at before anything is scrolled, then each tile
 *  is brought into view and its picture waited for. The page goes back to its top. `first` false: this window's first
 *  view may hold no tile. */
async function picturesFit(c, p, label, count, { first: some = true } = {}) {
  const first = await picturesWhen(
    p,
    (all) => all.length >= count && all.every((x) => x.drawn || !x.view),
    `${label}: the pictures of the first view`,
  );
  const near = first.filter((x) => x.view);
  c.check(
    `${label}: the pictures of the first view drawn, nothing scrolled`,
    (near.length > 0 || !some) && near.every((x) => x.drawn),
    { tiles: first.length, near },
  );
  for (const i of first.keys()) {
    const at = `document.querySelectorAll("[data-model-picture]")[${String(i)}]`;
    await p.eval(`${at}?.scrollIntoView({ block: "center" }) ?? true`);
    await picturesWhen(p, (all) => i >= all.length || all[i].drawn, `${label}: picture ${String(i)} in view`);
  }
  await p.eval(`(() => {
    for (let e = document.querySelector("[data-model-picture]"); e; e = e.parentElement) e.scrollTop = 0;
    return true;
  })()`);
  const pictures = await p.eval(MODEL_PICTURES);
  c.check(
    `${label}: ${String(count)} model picture(s), each drawn`,
    pictures.length >= count && pictures.every((x) => x.drawn),
    pictures,
  );
  c.check(
    `${label}: each whole phone inside its tile, as large as the tile allows`,
    pictures.every((x) => x.framed && x.past <= 0.5 && x.fit >= 0.98 && x.fit <= 1.01),
    pictures,
  );
  return pictures;
}

// ---- the scenes ----

const gallery = scene("skins-page-gallery", async (c) => {
  for (const size of [1440, 1180, 1024]) {
    const win = WINDOWS[size];
    const { p } = await c.open(win, { skins: "library" });
    await toSkins(p);
    const facts = await c.look(p, win, `page-${String(size)}`);
    c.check(
      `${String(size)}: ${String(win.columns)} cards a row`,
      facts.columns["ngfxe-skins-mine"] === win.columns && facts.columns["ngfxe-skins-built-in"] === win.columns,
      facts.columns,
    );
    c.check(`${String(size)}: a row's cards share their rows`, facts.rows.length === 0, facts.rows);
    c.check(
      `${String(size)}: Drafts, My skins, Built in`,
      facts.labels.join() === "Drafts,My skins,Built in",
      facts.labels,
    );
    c.step(`${String(size)}: ${JSON.stringify(facts.columns)}`);
    if (size !== 1440) continue;
    // a look switched by a click on its chip
    const before = await tileOf(p);
    await click(p, `${COLOURS} [data-look="blue"]`);
    await when(
      p,
      `document.querySelector('${COLOURS} [data-skin-tile]')?.dataset.skinTile === "blue"`,
      "the blue tile",
    );
    await sleep(300);
    const blue = await tileOf(p);
    c.check("a click on a look's chip shows its picture", blue.look === "blue" && blue.src !== before.src, [
      before,
      blue,
    ]);
    c.check(
      "the chip shown marked, the others not",
      await p.eval(
        `[...document.querySelectorAll('${COLOURS} [role=radio]')].map((r) => r.getAttribute("aria-checked")).join() === "false,true,false"`,
      ),
    );
    await c.look(p, win, "look-blue");
    // the arrow keys: the next look, the focus with it
    await key(p, "ArrowRight", "ArrowRight", 39);
    const red = await tileOf(p);
    c.check(
      "ArrowRight: the next look, the focus on its chip",
      red.look === "red" &&
        (await p.eval(`document.activeElement?.matches('${COLOURS} [data-look="red"][aria-checked="true"]') ?? false`)),
      red,
    );
    // the card's top hovered (the whole card's fill and edge), then clicked (the Preview on the look shown)
    const open = `${COLOURS} [data-skin-open]`;
    const card = `(() => { const s = getComputedStyle(document.querySelector('${COLOURS}')); return s.backgroundColor + " " + s.borderTopColor; })()`;
    const rest = await p.eval(card);
    const at = await centreOf(p, open);
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
    await sleep(300);
    const hover = await p.eval(card);
    c.check("the card shows the pointer over its top", hover !== rest, [rest, hover]);
    await click(p, open, at);
    await when(p, `!!document.querySelector('[role="dialog"] [data-skin-preview-picture] img')`, "the Preview");
    c.check(
      "its Preview: the package's name, on the look its card showed",
      await p.eval(
        `(() => { const d = document.querySelector('[role="dialog"]'); return d.querySelector("h2")?.textContent === "Demo Phone in colour" && !!d.querySelector('[data-look="red"][aria-checked="true"]'); })()`,
      ),
    );
    await c.look(p, win, "preview");
    await key(p, "Escape", "Escape", 27);
    await when(p, `!document.querySelector('[role="dialog"]')`, "the Preview closed");
    await sleep(300);
    c.check(
      "closed, the focus back on the card's top",
      await p.eval(`document.activeElement?.matches('${open}') ?? false`),
    );
    // a person's own package's menu
    await click(p, '[data-skin-package="demo-phone-copy"] button[aria-label^="More for"]');
    await when(p, `!!document.querySelector('[role="menuitem"]')`, "the menu");
    const items = await p.eval(`[...document.querySelectorAll('[role="menuitem"]')].map((m) => m.textContent.trim())`);
    c.check(
      "a person's own package's ⋯: Duplicate…, Rename…, Delete…",
      items.join() === "Duplicate…,Rename…,Delete…",
      items,
    );
    await c.look(p, win, "menu");
    await key(p, "Escape", "Escape", 27);
    // the ways in, in My skins' head
    const ways = await p.eval(
      `[...document.querySelectorAll(${JSON.stringify(MINE_HEAD)})].map((b) => b.getAttribute("aria-label") || b.textContent.trim())`,
    );
    c.check("My skins' head: New skin…, Import… and Import folder…", ways.join() === MINE_WAYS, ways);
  }
});

const touch = scene("skins-page-touch", async (c) => {
  for (const size of [820, 390]) {
    const win = WINDOWS[size];
    const { p } = await c.open(win, { skins: "library" });
    await toSkins(p);
    const facts = await c.look(p, win, `page-${String(size)}`);
    c.check(
      `${String(size)}: ${String(win.columns)} card(s) a row`,
      facts.columns["ngfxe-skins-mine"] === win.columns && facts.columns["ngfxe-skins-built-in"] === win.columns,
      facts.columns,
    );
    c.check(`${String(size)}: a row's cards share their rows`, facts.rows.length === 0, facts.rows);
    // a chip tapped
    await tap(p, `${COLOURS} [data-look="red"]`);
    const red = await tileOf(p);
    c.check(`${String(size)}: a tap on a look's chip shows its picture`, red.look === "red", red);
    await c.look(p, win, `look-red-${String(size)}`);
    // the card's top tapped: its Preview
    await tap(p, `${COLOURS} [data-skin-open]`);
    await when(p, `!!document.querySelector('[role="dialog"] [data-skin-preview-picture] img')`, "the Preview");
    c.check(
      `${String(size)}: a tap on the card's top opens its Preview on that look`,
      await p.eval(`!!document.querySelector('[role="dialog"] [data-look="red"][aria-checked="true"]')`),
    );
    const inside = await p.eval(
      `(() => { const r = document.querySelector('[role="dialog"]').getBoundingClientRect(); return r.left >= -1 && r.right <= innerWidth + 1; })()`,
    );
    c.check(`${String(size)}: the Preview inside the window`, inside);
    await c.look(p, win, `preview-${String(size)}`);
    await key(p, "Escape", "Escape", 27);
    await when(p, `!document.querySelector('[role="dialog"]')`, "the Preview closed");
    await sleep(300);
    // a ⋯ tapped: an action sheet, its rows a finger's
    await tap(p, '[data-skin-package="my-colours"] button[aria-label^="More for"]');
    await when(p, `!!document.querySelector('[data-slot="menu-sheet"] [role="menuitem"]')`, "the action sheet");
    await sleep(400);
    const rows = await p.eval(
      `[...document.querySelectorAll('[data-slot="menu-sheet"] [role="menuitem"]')].map((m) => Math.round(m.getBoundingClientRect().height))`,
    );
    c.check(
      `${String(size)}: ⋯ an action sheet, its rows 44 px`,
      rows.length === 3 && rows.every((h) => h >= 44),
      rows,
    );
    await c.look(p, win, `sheet-${String(size)}`);
  }
});

const empty = scene("skins-page-empty", async (c) => {
  for (const size of [1440, 390]) {
    const win = WINDOWS[size];
    const { p } = await c.open(win, { skins: "none" });
    await toSkins(p, '[data-empty="skins"]');
    const facts = await c.look(p, win, `empty-${String(size)}`);
    const card = await p.eval(`(() => {
      const e = document.querySelector('[data-empty="skins"]');
      return { words: e.textContent, buttons: [...e.querySelectorAll("button")].length, head: [...document.querySelectorAll(${JSON.stringify(MINE_HEAD)})].map((b) => b.getAttribute("aria-label") || b.textContent.trim()), border: getComputedStyle(e).borderTopStyle };
    })()`);
    c.check(
      `${String(size)}: the quiet row (no dashes) says how to start, New skin…, Import… and Import folder… in My skins' head`,
      card.border === "solid" &&
        /No skins of your own yet/.test(card.words) &&
        /import/i.test(card.words) &&
        card.buttons === 0 &&
        card.head.join() === MINE_WAYS,
      card,
    );
    c.check(`${String(size)}: My skins alone`, facts.labels.join() === "My skins", facts.labels);
  }
});

const home = scene("skins-page-home", async (c) => {
  for (const size of [1440, 1180, 1024, 820, 390]) {
    const win = WINDOWS[size];
    const { p } = await c.open(win, { skins: "library" });
    await when(p, `!!document.querySelector('button[data-product="AB-12"]')`, "Home's model card");
    // the one model's card is below a phone's first view
    await picturesFit(c, p, `home-${String(size)}`, 1, { first: size !== 390 });
    await c.look(p, win, `home-${String(size)}`, { page: false });
    await p.eval(`document.querySelector('button[data-product="AB-12"]').click()`);
    await when(p, `!!document.getElementById("ngfxe-model-h")`, "the model's page");
    await picturesFit(c, p, `model-${String(size)}`, 1);
    await c.look(p, win, `model-${String(size)}`, { page: false });
  }
});

const homeBuiltIn = scene("skins-page-home-built-in", async (c) => {
  for (const size of [1440, 820, 390]) {
    const win = WINDOWS[size];
    const { p } = await c.open(win, { core: "build" });
    await until(
      () => p.eval(`document.querySelectorAll("[data-model-picture]").length >= 5 || null`),
      60000,
      "Home's pictures",
    );
    const pictures = await picturesFit(c, p, `home-${String(size)}`, 5);
    // a picture that cannot be had gives way to the drawn phone, and its tile is none of `pictures`
    const offered = await p.eval(
      `[...document.querySelectorAll('[aria-labelledby="ngfxe-models-h"] button[data-product]')].map((b) => b.dataset.product)`,
    );
    const without = offered.filter((x) => !pictures.some((y) => y.product === x));
    c.check(`home-${String(size)}: every phone offered has its picture`, offered.length > 0 && without.length === 0, {
      offered: offered.length,
      without,
    });
    await c.look(p, win, `home-${String(size)}`, { page: false });
  }
});

/** The windows Home's bar is held at: a phone's (320 to 430), a tablet's (600 to 820), a desktop's (1024 to 1440). */
const BAR_WIDTHS = [320, 360, 390, 430, 600, 768, 820, 1024, 1180, 1440];

/** Home's bar as it stands, in the page: its title's state (`none` where the page has none or the width hides it;
 *  `whole`; `away` where it gave way; `CUT` where cut short), the page's sideways scroll and the bar's overflow (px),
 *  how many parts gave way, the environment badges' words, whether its Skin editor button is in sight (none on the
 *  Skins page), and how far the page's main scrolls sideways (px). */
const BAR = `(() => {
  const bar = document.querySelector("[data-top-bar]");
  const title = bar.querySelector("[data-bar-title]");
  return {
    title:
      title === null || title.offsetParent === null
        ? "none"
        : getComputedStyle(title).visibility === "hidden"
          ? "away"
          : title.scrollWidth > title.clientWidth + 0.5
            ? "CUT"
            : "whole",
    sideways: document.scrollingElement.scrollWidth - document.scrollingElement.clientWidth,
    over: bar.scrollWidth - bar.clientWidth,
    away: Number(bar.getAttribute("data-give-way") ?? 0),
    badges: document.querySelector("[data-env-badge]")?.textContent ?? "",
    skins: (() => {
      const b = bar.querySelector('button[aria-label="Skin editor"]');
      return b !== null && b.offsetParent !== null && b.getBoundingClientRect().width > 0;
    })(),
    main: (() => {
      const m = document.querySelector("main");
      return m === null ? 0 : m.scrollWidth - m.clientWidth;
    })(),
  };
})()`;

/** Home's bar at every window (`BAR_WIDTHS`), under a finger and a mouse, on Home, a model's page and the Skins page
 *  (bars with a way back and a title): nothing past the bar's end and nothing scrolling sideways, whatever the badges
 *  (the bar's parts give way in order); the title never cut short (whole, or away for room) and whole from 768 px, the
 *  palette's field its sign alone there; Skin editor in sight on Home and a model's page; the Skins page's main not
 *  scrolling sideways from 360 px. `query`: the page's (the build's own core, its environment badge and a
 *  flag's). */
function barsBody(query) {
  return async (c) => {
    for (const finger of [true, false]) {
      for (const width of BAR_WIDTHS) {
        const win = { width, height: 900, finger };
        const at = `${finger ? "finger" : "mouse"}-${String(width)}`;
        const pg = await c.open(win, query);
        const { p } = pg;
        // a desktop window narrower than the browser allows (Chrome's least is about 500 px): the page that wide
        // regardless, the mouse kept
        if (!finger)
          await p.send("Emulation.setDeviceMetricsOverride", {
            width,
            height: 900,
            deviceScaleFactor: 1,
            mobile: false,
          });
        await when(p, `!!document.querySelector('button[data-product]')`, "Home's models");
        const pages = [["home", null]];
        // a model's page (its bar's title the model's name), then the Skin editor's page (its title "Skin editor")
        pages.push([
          "model",
          async () => {
            await p.eval(`document.querySelector('button[data-product]').click()`);
            await when(p, `!!document.getElementById("ngfxe-model-h")`, "the model's page");
          },
        ]);
        pages.push([
          "skins",
          async () => {
            await p.eval(
              `[...document.querySelectorAll("header button")].find((b) => b.textContent.includes("All phones")).click()`,
            );
            await when(p, `!!document.querySelector('button[aria-label="Skin editor"]')`, "Home again");
            await p.eval(`document.querySelector('button[aria-label="Skin editor"]').click()`);
            await when(p, `!!document.getElementById("ngfxe-skins-h")`, "Home › Skins");
          },
        ]);
        for (const [page, go] of pages) {
          if (go !== null) await go();
          await sleep(400);
          const bar = await p.eval(BAR);
          const label = `${page}-${at}`;
          c.check(`${label}: nothing scrolls sideways`, bar.sideways <= 0, bar);
          c.check(`${label}: nothing of the bar past its end`, bar.over <= 0, bar);
          c.check(`${label}: the bar's title never cut short`, bar.title !== "CUT", bar);
          if (page !== "home" && width >= 768) c.check(`${label}: the bar's title whole`, bar.title === "whole", bar);
          // the way into the Skins page in sight at every width: the links give way before it
          if (page !== "skins") c.check(`${label}: Skin editor in sight`, bar.skins, bar);
          // the Skins page's main fits a phone's window: My skins' head (its actions never wrap) once scrolled it
          // sideways by 4 px at 360
          if (page === "skins" && width >= 360)
            c.check(`${label}: the page's main does not scroll sideways`, bar.main <= 1, bar);
          await c.keep(p, label, bar);
        }
        await c.done(pg);
      }
    }
  };
}

const bars = scene("skins-page-bars", barsBody({}));
const barsBuiltIn = scene("skins-page-bars-built-in", barsBody({ core: "build", "flag.skins.editor": "on" }));

/** The scenes by name, each `(open, env)` → its record. */
export const SKINS_PAGE_SCENES = {
  "skins-page-gallery": gallery,
  "skins-page-touch": touch,
  "skins-page-empty": empty,
  "skins-page-home": home,
  "skins-page-home-built-in": homeBuiltIn,
  "skins-page-bars": bars,
  "skins-page-bars-built-in": barsBuiltIn,
};

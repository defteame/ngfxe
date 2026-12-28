// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `bar-widths` scene: what gives way in the top bar (`../src/features/chrome/giveWay.ts`) at every width from
// 320 to 1600 px, on the demo core: Home's bar, a model's page's with the names of the phones the app draws (put in the
// title's place) and a running phone's. At each width the bar settles in one round, which only takes parts away, and
// holds the same parts whether it came there wider or narrower; nothing runs past its end, and the way back is whole.
// The running phone's state is whole too, with its name or alone.
//
// `walk`: the page itself made each width in turn and told so, all in one go, each width with another name at each
// pixel ratio: 1, 1.1, 1.25, 1.5 and 1.75 under the mouse, else 1 and 1.25; in a window under 1024 px and in a wide
// one, each with its own widths, since the window decides whether the mouse gets its smaller controls. `resized`: the
// window resized, round the widths where the bar's words come and go (the page's container queries), at 1 and 1.25:
// the page is never empty, has no scrollbar of the window's, and the first frame at a width has the bar settled.
// `jumped`: the window made much wider or narrower at once, as one that is maximized or snapped: no frame has the bar
// past its end, though a phone's window has not the keyboard's tools and the page brings them back in a drawing of
// their own.
//
// Three pages, each a browser of its own: a visitor's under the mouse (no badge: prod's environment, which names the
// demo core itself, so the address sets no flag); the local environment's with a flag in the address and no pointer
// reported (the bar at its fullest: LOCAL, *Overrides*, a finger's larger words and targets); a visitor's under a
// finger. `--names`: the phones, by commas; `--pages`: which, by commas; `--rounds N`: N names at each width and ratio
// (as many as there are names: every name everywhere, some minutes a page).
import { readFileSync } from "node:fs";

import { until } from "../../../../../tools/browser/cdp.mjs";

const FACES = new URL("../../../libs/app/ngfxe-core/src/generated/key-faces.json", import.meta.url);
const MOUSE = "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";

const FROM = 320;
const TO = 1600;
/** The window's width from which a mouse has its smaller controls, px: under it they are a finger's, with hit areas
 *  round them (the theme's density). */
const COMPACT_FROM = 1024;
/** The narrowest page with the running phone's bar: under it the phone's shell has none. */
const RUNNING_FROM = 640;
/** The widths where a word or a field of the bar comes or goes (`@container/page`), px. */
const TURNS = [360, 480, 640, 768, 1024, 1280];

/** The widths a window jumps through, each at once, px: a phone's, then a whole or a half screen's. */
const JUMPS = [390, 911, 500, 1366, 620, 1067, 390];

/** The pages: how each is asked for, whether the address sets a flag (the bar then says *Overrides*), and the pixel
 *  ratios it is walked at. */
const PAGES = [
  { id: "mouse", extra: [MOUSE], ratios: [1, 1.1, 1.25, 1.5, 1.75] },
  { id: "flagged", extra: [], flagged: true, ratios: [1, 1.25] },
  { id: "finger", finger: true, ratios: [1, 1.25] },
];

/** The page's environment, answered as the app asks for it: a visitor's, or the local one. */
function environment(flagged) {
  const env = JSON.stringify({
    schema: "ngfxe.env/1",
    env: flagged ? "local" : "prod",
    public: !flagged,
    overrides: flagged ? "any" : "listed",
    site: "https://ngfxe.com",
    registry: null,
    ...(flagged ? {} : { flags: { "debug.core": "demo" } }),
  });
  return `{
    const real = window.fetch;
    window.fetch = (what, how) =>
      new URL(what?.url ?? what, location.href).pathname.endsWith("/env.json")
        ? Promise.resolve(new Response(${JSON.stringify(env)}, { headers: { "content-type": "application/json" } }))
        : real(what, how);
  }`;
}

/** In the page: the bar, how far its content passes its end, px (its items' boxes, with their fractions, or what
 *  reaches out of one, as a control's hit area does: the bar's scroll width), and its level. */
const BAR = `
  const bar = () => document.querySelector("[data-top-bar]");
  const items = (e) => [...e.children].flatMap((c) => (getComputedStyle(c).display === "contents" ? items(c) : [c]));
  const past = (e) =>
    Math.max(
      Math.max(...items(e).map((i) => i.getBoundingClientRect().right)) - e.getBoundingClientRect().right,
      e.scrollWidth - e.clientWidth,
    );
  const level = (e) => Number(e.dataset.giveWay);
  // how far the way back's word is cut by the part that holds it, px
  const cut = (e) => {
    const back = e.querySelector("[data-bar-crumb] [data-way-home]");
    if (back === null) return 0;
    return back.getBoundingClientRect().right - back.closest("[data-bar-crumb]").getBoundingClientRect().right;
  };
  // how far the running phone's state is cut by the part that holds it, px, at either side
  const stateCut = () => {
    const state = document.querySelector("[data-phone-title] [data-phone-state]");
    const [s, c] = [state, state.closest("[data-phone-title]")].map((e) => e.getBoundingClientRect());
    return Math.max(s.right - c.right, c.left - s.left);
  };
`;

/** The page made every width from `from` to `to` and, every third, back, the bar read at once after each: what is
 *  wrong, by kind, the widths of each; the most changes of level at one width, the furthest level and the looks taken.
 *  `names`: the title at a width is one of them, the one `shift` on from the width's own. */
const walk = (from, to, parts, names, shift) => `(() => {
  ${BAR}
  const root = document.getElementById("root");
  const names = ${JSON.stringify(names)};
  const title = document.querySelector("[data-bar-title] > :last-child");
  const wrong = { empty: [], unsteady: [], differs: [], over: [], cut: [] };
  const levels = new Map();
  const seen = new MutationObserver(() => {});
  seen.observe(bar(), { attributes: true, attributeFilter: ["data-give-way"] });
  let most = 0;
  const all = [];
  for (let w = ${from}; w <= ${to}; w++) all.push(w);
  for (let w = ${to}; w >= ${from}; w -= 3) all.push(w);
  for (const w of all) {
    if (names.length > 0) title.textContent = names[(w + ${shift}) % names.length];
    root.style.width = w + "px";
    window.dispatchEvent(new Event("resize"));
    const e = bar();
    if (e === null) {
      wrong.empty.push(w);
      break;
    }
    const moves = seen.takeRecords().length;
    most = Math.max(most, moves);
    // back to the whole bar, then one part less at a time
    if (moves > ${parts} + 1) wrong.unsteady.push(w);
    if ((levels.get(w) ?? level(e)) !== level(e)) wrong.differs.push(w);
    levels.set(w, level(e));
    if (past(e) > 0.25) wrong.over.push(w);
    if (cut(e) > 0.25) wrong.cut.push(w);
  }
  seen.disconnect();
  root.style.width = "";
  window.dispatchEvent(new Event("resize"));
  return { most, deepest: Math.max(...levels.values()), looks: all.length, wrong };
})()`;

/** After a resize of the window: the bar once the first frame is drawn and after two more, and the room the window's
 *  scrollbars take; null where the page is empty. */
const DRAWN = `new Promise((ok) => {
  ${BAR}
  const read = () => {
    const e = bar();
    return e === null ? null : { level: level(e), past: past(e), bars: innerWidth - document.documentElement.clientWidth };
  };
  requestAnimationFrame(() => setTimeout(() => {
    const first = read();
    requestAnimationFrame(() => requestAnimationFrame(() => {
      const then = read();
      ok(first === null || then === null ? null : { first, then });
    }));
  }));
})`;

/** The furthest the bar was drawn past its end, px, in the half second from now; null where the page was empty. */
const FURTHEST = `new Promise((ok) => {
  ${BAR}
  const end = performance.now() + 500;
  let most = Number.NEGATIVE_INFINITY;
  const drawn = () => {
    const told = innerWidth;
    setTimeout(() => {
      const e = bar();
      // a width that came since the frame is not drawn yet, nor is the page told of it
      if (e !== null && innerWidth === told) most = Math.max(most, past(e));
      if (e === null || performance.now() > end) ok(e === null ? null : most);
      else requestAnimationFrame(drawn);
    });
  };
  requestAnimationFrame(drawn);
})`;

/** After a resize of the window: how far the running phone's state is cut once the bar and the name have settled, px;
 *  each may take a frame of its own to follow, so a cut is one only if it stays. */
const STATE = `new Promise((ok) => {
  ${BAR}
  let looks = 20;
  const look = () => {
    const cutBy = stateCut();
    looks--;
    if (cutBy <= 0.25 || looks === 0) ok(cutBy);
    else requestAnimationFrame(look);
  };
  requestAnimationFrame(() => requestAnimationFrame(look));
})`;

/** A list of widths as its runs: "1280-1287 1290". */
function runs(widths) {
  const out = [];
  for (const w of [...new Set(widths)].sort((a, b) => a - b)) {
    const last = out.at(-1);
    if (last !== undefined && w === last[1] + 1) last[1] = w;
    else out.push([w, w]);
  }
  return out.map(([a, b]) => (a === b ? String(a) : `${a}-${b}`)).join(" ");
}

/** What is wrong by kind, said as runs of widths; null where nothing is. */
function said(wrong) {
  const kinds = Object.entries(wrong).filter(([, l]) => l.length > 0);
  return kinds.length === 0 ? null : Object.fromEntries(kinds.map(([k, l]) => [k, runs(l)]));
}

/** The window resized round each of the bar's turns, the title one of `names` in turn. */
async function resized(p, view, title, names) {
  const wrong = { empty: [], late: [], scrollbar: [], over: [] };
  for (const name of names) {
    await title(name);
    for (const turn of TURNS) {
      for (let width = turn - 2; width <= turn + 14; width++) {
        await p.send("Emulation.setDeviceMetricsOverride", { ...view, width });
        const r = await p.eval(DRAWN);
        if (r === null) {
          wrong.empty.push(width);
          return said(wrong);
        }
        if (r.first.level !== r.then.level) wrong.late.push(width);
        if (r.then.bars > 0) wrong.scrollbar.push(width);
        if (r.then.past > 0.25) wrong.over.push(width);
      }
    }
  }
  return said(wrong);
}

/** The window at every third width with the running phone's bar, up to where its name has room: the widths at which its
 *  state is cut, null where none. */
async function stateWhole(p, view) {
  const wrong = { state: [] };
  for (let width = RUNNING_FROM; width <= COMPACT_FROM + 76; width += 3) {
    await p.send("Emulation.setDeviceMetricsOverride", { ...view, width });
    if ((await p.eval(STATE)) > 0.25) wrong.state.push(width);
  }
  return said(wrong);
}

/** The window made each of `JUMPS` at once: the widths at which a frame had the bar past its end, null where none. */
async function jumped(p, view) {
  const wrong = { empty: [], over: [] };
  for (const width of JUMPS) {
    await p.eval(`(window.__furthest = ${FURTHEST}, 0)`);
    await p.send("Emulation.setDeviceMetricsOverride", { ...view, width });
    const most = await p.eval("window.__furthest");
    if (most === null) wrong.empty.push(width);
    else if (most > 0.25) wrong.over.push(width);
  }
  return said(wrong);
}

export async function barWidths({ page, url, opt }) {
  const names = opt("--names", null)?.split(",") ?? JSON.parse(readFileSync(FACES, "utf8")).map((f) => f.title);
  const ids = opt("--pages", null)?.split(",") ?? PAGES.map((w) => w.id);
  const rounds = Math.min(Number(opt("--rounds", "1")), names.length);
  const each = async (kind) => {
    const at = new URL(url);
    at.search = kind.flagged ? "?core=demo&flag.models.early=off" : "";
    const view = { width: TO, height: 900, deviceScaleFactor: 1, mobile: false };
    const { b, p, errors } = await page({
      at: at.href,
      dsp: null,
      preload: environment(kind.flagged),
      ...(kind.finger ? { viewport: view } : { extra: kind.extra }),
    });
    const shown = (sel) =>
      until(() => p.eval(`document.querySelector(${JSON.stringify(sel)}) !== null || null`), 30000, sel);
    const title = (name) =>
      p.eval(`document.querySelector("[data-bar-title] > :last-child").textContent = ${JSON.stringify(name)}`);
    const wrong = {};
    let most = 0;
    let deepest = 8;
    let looks = 0;
    let ms = 0;
    const walked = async (what, from, parts, ratio = 1, titles = [], shift = 0) => {
      let furthest = 0;
      for (const [a, z] of [
        [from, COMPACT_FROM - 1],
        [COMPACT_FROM, TO],
      ]) {
        await p.send("Emulation.setDeviceMetricsOverride", { ...view, width: z, deviceScaleFactor: ratio });
        await p.eval(DRAWN);
        const from_ms = Date.now();
        const r = await p.eval(walk(a, z, parts, titles, shift));
        ms += Date.now() - from_ms;
        looks += r.looks;
        most = Math.max(most, r.most);
        furthest = Math.max(furthest, r.deepest);
        const s = said(r.wrong);
        if (s !== null) wrong[`${what}, in a window of ${z}`] = s;
      }
      deepest = Math.min(deepest, furthest);
    };
    try {
      await p.send("Emulation.setDeviceMetricsOverride", view);
      await shown("button[data-product]");
      await walked("Home", FROM, 8);
      const leaps = async (what) => {
        const s = await jumped(p, { ...view, deviceScaleFactor: 1.25 });
        if (s !== null) wrong[what] = s;
        await p.send("Emulation.setDeviceMetricsOverride", view);
        await p.eval(DRAWN);
      };
      await leaps("Home as the window jumps");
      await p.eval(`document.querySelector("button[data-product]").click()`);
      await shown("[data-bar-title]");
      for (const [i, ratio] of kind.ratios.entries()) {
        for (let round = 0; round < rounds; round++) {
          const shift = 3 * i + round;
          await walked(`the titles at ${ratio}, ${shift} on`, FROM, 8, ratio, names, shift);
        }
      }
      for (const ratio of [1, 1.25]) {
        const s = await resized(p, { ...view, deviceScaleFactor: ratio }, title, names.slice(-2));
        if (s !== null) wrong[`the window at ${ratio}`] = s;
      }
      await p.send("Emulation.setDeviceMetricsOverride", view);
      await leaps("a title as the window jumps");
      await p.eval(`document.querySelector("[data-top-bar] [data-way-home]").click()`);
      await shown("button[data-product]");
      await p.eval(`document.querySelector('button[aria-label^="Start "]').click()`);
      await until(() => p.eval(`window.__ngfxe.state().phone.open || null`), 30000, "the running phone");
      await walked("a running phone", RUNNING_FROM, 8);
      const cutState = await stateWhole(p, view);
      if (cutState !== null) wrong["a running phone's state"] = cutState;
    } finally {
      await b.close();
    }
    return {
      page: kind.id,
      ok: Object.keys(wrong).length === 0 && errors.length === 0 && deepest > 0,
      most,
      // the furthest level every bar reached: each gave way somewhere, so the walk met what it is here for
      deepest,
      looks,
      ms_a_look: Math.round((100 * ms) / looks) / 100,
      ...(Object.keys(wrong).length > 0 ? { wrong } : {}),
      ...(errors.length > 0 ? { errors: errors.slice(0, 3).map((e) => e.slice(0, 300)) } : {}),
    };
  };
  const pages = await Promise.all(PAGES.filter((w) => ids.includes(w.id)).map(each));
  return { ok: pages.length === ids.length && pages.every((w) => w.ok), names: names.length, pages };
}

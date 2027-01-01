// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `bar-even` scene, on the demo core: the bar round a running phone is even. Each of the demo core's phones is
// started in phones' windows, upright and on their sides, and in computers', there in full screen too; its lid closed and
// open, with a development build's diagnostics mark in the bar and without, its speed without a figure, 9 %, 99 % and
// 111 %. What is measured is the ink of each item along the bar, its sign's lines and its letters, never the room round
// them:
//
// - `gaps`: the same between any two neighbours, the arrow included, within 2 px, and never less than `LEAST`;
// - `free`: what the edge has more is in one place, on a phone's bar between the status and the controls;
// - `rule`: a line between two groups stands in the middle of a gap;
// - `line`: every sign has its middle on one line, the arrow's too;
// - `ends`: on a phone's bar the first item is as far from the bar's one end as the arrow's sign from the other;
// - `steps`: on a page's side, where a word stands under its sign, the controls follow each other in one step;
// - `empty`: every item draws something;
// - `past`: nothing is drawn outside the bar, or where the arrow stands;
// - `moves`: nothing but the speed changes its place with the speed's figure;
// - `press`: a press on an item's sign is that item's, one on the arrow the arrow's;
// - `finger`: a phone's bar answers a finger on `FINGER` of its length for each item, a sign alone too; not for a sign
//   right before another, nor on a page's side that is too short for the widest gap, nor beside a development build's
//   mark, whose room a release has.
//
// Among the phones are three that are one phone with something to say: `live`, the browser's made-up camera and
// microphone in its use, then let go; `unsaved`, its state not kept; `wrong`, that and a gateway that fails. Their signs
// are seen in every window, and with those of `live` nothing but the speed has another place than without them.
//
// `--phones`, `--windows`: some of them, by commas; `--shots DIR`: a picture of each look, and what was measured in it.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { barBack, choose, click, configure, openView, powerOn, saveConfig, state } from "./drive.mjs";
import { address, MOUSE, PHONES, start, windowOf } from "./one-page.mjs";

/** The windows: phones' on their sides, as an iPhone's browser leaves them too, phones' upright, a tablet's, computers'. */
const WINDOWS = {
  "805x368": { width: 805, height: 368, finger: true },
  "932x366": { width: 932, height: 366, finger: true },
  "740x320": { width: 740, height: 320, finger: true },
  "667x331": { width: 667, height: 331, finger: true },
  "568x276": { width: 568, height: 276, finger: true },
  "320x568": { width: 320, height: 568, finger: true },
  "360x640": { width: 360, height: 640, finger: true },
  "393x700": { width: 393, height: 700, finger: true },
  "430x800": { width: 430, height: 800, finger: true },
  "820x1180": { width: 820, height: 1180, finger: true },
  "1000x700": { width: 1000, height: 700, finger: false },
  "1280x800": { width: 1280, height: 800, finger: false },
  "1920x1080": { width: 1920, height: 1080, finger: false },
};

/** What is said beside the speed's gauge; first nothing, as before the first figure. */
const FIGURES = ["", "9 %", "99 %", "111 %"];

/** The phone that has something to say all the while. */
const SAYS = {
  unsaved: { search: { saved: "not" }, seen: ["[data-not-kept]"] },
  wrong: { search: { saved: "not", relay: "down" }, seen: ["[data-not-kept]", "[data-relay]"] },
};

/** The least gap between what two items draw, px: what the smallest of the phones' windows still has. */
const LEAST = 7;
/** The least of the bar's length that answers a finger as one item, px: 44 as the steps below find it. */
const FINGER = 43;
/** The gap of a page's side with the room for `FINGER`, px: the widest (`src/shared/layout/line.ts`). */
const SIDE_GAP = 30;
/** How far a gap may be from another, px. */
const EVEN = 2;
/** How far a middle may be from its line, px. */
const OFF = 1;

/** Before the page's own code: the environment the diagnostics' collector reads asks for them, the app's own stays as it
 *  is, and nothing of them is sent. */
const DIAG = `{
  const real = window.fetch;
  window.fetch = async (what, how) => {
    const { pathname } = new URL(what?.url ?? what, location.href);
    if (pathname.startsWith("/api/diag/")) return new Response(null, { status: 204 });
    const byCollector = new Error().stack.includes("diag/collector");
    const answer = await real(what, how);
    if (!pathname.endsWith("/env.json") || !byCollector) return answer;
    return Response.json({ env: "local", diag: { note: "Diagnostics" }, internet: { relay: location.origin } });
  };
  navigator.sendBeacon = () => true;
}`;

/** The diagnostics mark in the bar. A build without the collector has none of its own: one of the same parts then. */
const MARKED = `(() => {
  if (document.querySelector('script[src*="diag/collector."]') !== null)
    return document.querySelector("[data-diag-slot] > #ngfxe-diag-mark") !== null || null;
  const slot = document.querySelector("[data-diag-slot]");
  if (slot === null) return null;
  if (slot.childElementCount > 0) return true;
  const mark = document.createElement("button");
  mark.id = "ngfxe-diag-mark";
  mark.type = "button";
  mark.style.cssText = "position:relative;display:inline-flex;flex-shrink:0;align-items:center;gap:6px;white-space:nowrap";
  mark.innerHTML = '<svg viewBox="0 0 24 24" style="width:var(--spacing-icon-xs);height:var(--spacing-icon-xs);flex:none"></svg><span>Diagnostics on</span>';
  const style = document.createElement("style");
  style.textContent = "[data-diag-slot=sign] > #ngfxe-diag-mark > span { display: none }";
  document.head.append(style);
  slot.append(mark);
  return true;
})()`;

/** The mark in the bar as it is now. The bar of another window may be another element, so each window asks anew. */
const marked = (p) => until(() => p.eval(MARKED), 15000, "the diagnostics mark");

/** The figure beside the speed's gauge, or none: the phone stands still and has none of its own. Without one the bar
 *  has no place for it either, as in the app. */
const says = (figure) => `(() => {
  const speed = document.querySelector("footer [data-speed]");
  if (speed === null) return false;
  let at = speed.querySelector("[data-figure], [data-no-figure]");
  if (at === null) {
    at = document.createElement("span");
    at.className = "font-medium whitespace-nowrap tabular-nums text-foreground";
    speed.append(at);
  }
  at.textContent = ${JSON.stringify(figure)};
  at.hidden = at.textContent === "";
  at.style.display = at.hidden ? "none" : "";
  at.toggleAttribute("data-figure", !at.hidden);
  at.toggleAttribute("data-no-figure", at.hidden);
  return true;
})()`;

/** The gauge stands beside the figure. */
const GAUGED = `document.querySelector("footer [data-speed] svg") !== null`;

/** The bar as it is drawn: its items in their order along it, the lines between them, and the arrow. */
const READ = `(() => {
  const of = (r) => ({ x: r.left, y: r.top, w: r.width, h: r.height });
  const shown = (e) => e.getClientRects().length > 0 && e.closest("[inert], .sr-only") === null;
  const all = (s, at = document) => [...at.querySelectorAll(s)].filter(shown);
  const round = (boxes) => {
    const [x, y] = ["x", "y"].map((k) => Math.min(...boxes.map((b) => b[k])));
    return { x, y, w: Math.max(...boxes.map((b) => b.x + b.w)) - x, h: Math.max(...boxes.map((b) => b.y + b.h)) - y };
  };
  // the letters of an item, line by line, from the edge of the first to that of the last and as high as they are drawn
  const paper = document.createElement("canvas").getContext("2d");
  const letters = (e) => {
    const lines = [];
    const at = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
    while (at.nextNode()) {
      const said = at.currentNode.textContent;
      if (said.trim() === "" || !shown(at.currentNode.parentElement)) continue;
      const range = document.createRange();
      range.selectNodeContents(at.currentNode);
      const style = getComputedStyle(at.currentNode.parentElement);
      paper.font = [style.fontWeight, style.fontSize, style.fontFamily].join(" ");
      // what the first and the last letter leave empty of their own room; the canvas knows no figures of one width, so
      // the words' length is the page's
      const ink = paper.measureText(said);
      const { actualBoundingBoxLeft: from, actualBoundingBoxRight: to, width } = ink;
      const rects = [...range.getClientRects()].filter((r) => r.width > 0).map(of);
      const own = (b) => (rects.length === 1 && b.w > to - 2 ? { ...b, x: b.x - from, w: b.w + from + to - width } : b);
      const high = (b) => ({
        ...b,
        y: b.y + ink.fontBoundingBoxAscent - ink.actualBoundingBoxAscent,
        h: ink.actualBoundingBoxAscent + ink.actualBoundingBoxDescent,
      });
      lines.push(...rects.map((r) => high(own(r))));
    }
    return lines;
  };
  const SIGN = "svg, [data-net-sign]";
  // a sign's lines
  const ink = (s) => {
    if (!(s instanceof SVGSVGElement))
      return round([...s.querySelectorAll("[role=img] > *")].map((e) => of(e.getBoundingClientRect())));
    // but for the edge the arrow has over the stage, which is the bar's own ground here
    const lines = [...s.querySelectorAll("path, rect, circle, line, polyline, polygon")].filter(
      (e) => !e.matches("[data-bar-rim]"),
    );
    if (lines.length === 0) return of(s.getBoundingClientRect());
    return round(
      lines.map((e) => {
        const b = e.getBBox();
        const m = e.getScreenCTM();
        const { stroke, strokeWidth, vectorEffect } = getComputedStyle(e);
        const size = Math.hypot(m.a, m.b);
        const half = stroke === "none" ? 0 : (Number.parseFloat(strokeWidth) / 2) * (vectorEffect === "none" ? size : 1);
        const [p, q] = [new DOMPoint(b.x, b.y), new DOMPoint(b.x + b.width, b.y + b.height)].map((d) => d.matrixTransform(m));
        const [x, y] = [Math.min(p.x, q.x) - half, Math.min(p.y, q.y) - half];
        return { x, y, w: Math.abs(p.x - q.x) + 2 * half, h: Math.abs(p.y - q.y) + 2 * half };
      }),
    );
  };
  const pressed = (b) => document.elementFromPoint(b.x + b.w / 2, b.y + b.h / 2);
  /** How much of the bar's length round the middle of what an item draws is that item's, in steps of half a pixel. */
  const reachOf = (e, b) => {
    const side = bars[0].dataset.rail !== undefined;
    const own = (d) => e.contains(document.elementFromPoint(b.x + b.w / 2 + (side ? 0 : d), b.y + b.h / 2 + (side ? d : 0)));
    let [from, to] = [0, 0];
    while (own(from - 0.5)) from -= 0.5;
    while (own(to + 0.5)) to += 0.5;
    return to - from;
  };
  const item = (e) => {
    const signs = all(SIGN, e).filter((x) => x.parentElement.closest("[data-net-sign]") === null).map(ink);
    // one with a ground of its own is as large as that
    const filled = !["rgba(0, 0, 0, 0)", "transparent"].includes(getComputedStyle(e).backgroundColor);
    const said = letters(e);
    const own = of(e.getBoundingClientRect());
    const parts = [...(filled ? [own] : []), ...signs, ...said];
    const drawn = parts.length > 0 ? round(parts) : own;
    const name = (e.getAttribute("aria-label") ?? e.innerText).replace(/:.*$/, "").replace(/\\s+/g, " ").slice(0, 24);
    return {
      name: e.matches("[data-not-kept]") ? "Not saved" : name,
      mark: e.id === "ngfxe-diag-mark",
      ...drawn,
      empty: parts.length === 0,
      status: e.closest("[data-meters]") !== null,
      worded: said.length > 0,
      // two signs of one item lie across the bar, their middle on its line
      sign: signs.length > 0 ? round(signs) : null,
      presses: e.contains(pressed(signs[0] ?? drawn)),
      reach: bars[0].matches("[data-status-line]") ? reachOf(e, drawn) : null,
    };
  };
  const bars = all("[data-status-line], [data-status-bar], [data-status-bar-end]");
  const items = bars.flatMap((b) =>
    all("[data-meters] > *, [data-diag-slot] > *, [data-phone-controls] > *", b)
      .concat(b.matches("[data-status-bar-end]") ? all("button", b) : [])
      .filter((e) => !e.matches("[data-sep]")),
  );
  const rules = bars.flatMap((b) => all("[data-sep]", b)).map((e) => of(e.getBoundingClientRect()));
  const arrow = all("[data-bar-corner]:not([data-away])")[0];
  const sign = arrow === undefined ? null : ink(all("svg", arrow)[0]);
  return {
    line: bars[0]?.matches("[data-status-line]") ?? false,
    rail: bars[0]?.dataset.rail ?? null,
    gap: Number.parseFloat(bars[0]?.style.getPropertyValue("--gap") || "0"),
    bars: bars.map((b) => of(b.getBoundingClientRect())),
    items: items.map(item),
    rules,
    arrow: sign === null ? null : { name: "the arrow", ...sign, sign, presses: arrow.contains(pressed(sign)) },
  };
})()`;

const said = (v) => Math.round(v * 10) / 10;

/** On a page's side, the steps from one control's middle to the next, each with a word under its sign. */
function stepsOf({ rail, items }) {
  if (rail === null) return [];
  const middles = items.filter((i) => i.worded && !i.status).map((i) => i.y + i.h / 2);
  return middles.slice(1).map((m, n) => said(Math.abs(m - middles[n])));
}

/** What is uneven in a bar as it was read, by the check's name. */
export function uneven({ line, rail, gap: wanted, bars, items, rules, arrow }) {
  const bad = [];
  if (items.length === 0) return [{ bar: "none" }];
  // along the bar and across it; a rail at the right begins at the page's foot
  const along =
    rail === null ? (b) => [b.x, b.x + b.w] : rail === "right" ? (b) => [-(b.y + b.h), -b.y] : (b) => [b.y, b.y + b.h];
  const across = rail === null ? (b) => b.y + b.h / 2 : (b) => b.x + b.w / 2;
  const all = [...items, ...(arrow === null ? [] : [arrow])].sort((a, b) => along(a)[0] - along(b)[0]);
  if (arrow !== null && all.at(-1) !== arrow) bad.push({ past: `${all.at(-1).name} after the arrow` });
  const gaps = all.slice(1).map((b, i) => ({
    after: all[i].name,
    before: b.name,
    from: along(all[i])[1],
    to: along(b)[0],
    free: line && all[i].status === true && b.status !== true,
  }));
  const wide = gaps.filter((g) => !g.free).map((g) => g.to - g.from);
  const told = () => gaps.map((g) => `${g.after} ${g.free ? "free " : ""}${said(g.to - g.from)}`).join(", ");
  if (Math.max(...wide) - Math.min(...wide) > EVEN || Math.min(...wide) < LEAST)
    bad.push({ gaps: `${told()}, ${all.at(-1).name}` });
  if (gaps.some((g) => g.free && g.to - g.from < Math.min(...wide) - EVEN)) bad.push({ free: told() });
  if (line && arrow !== null) {
    const [from, to] = along(bars[0]);
    const ends = [along(all[0])[0] - from, to - along(arrow)[1]];
    if (Math.abs(ends[0] - ends[1]) > 1.5) bad.push({ ends: ends.map(said) });
  }
  const steps = stepsOf({ rail, items });
  if (Math.max(0, ...steps) - Math.min(...steps, Infinity) > EVEN) bad.push({ steps });
  for (const r of rules) {
    const at = (along(r)[0] + along(r)[1]) / 2;
    const gap = gaps.find((g) => g.from < at && at < g.to);
    // the line between the words at a computer's bar's start and what follows has no item before it
    if (gap === undefined) {
      if (at > along(all[0])[0]) bad.push({ rule: "on an item", at: said(at) });
      continue;
    }
    const off = at - (gap.from + gap.to) / 2;
    if (Math.abs(off) > OFF) bad.push({ rule: `${said(off)} px off the middle`, between: [gap.after, gap.before] });
  }
  const signs = all.filter((i) => i.sign !== null).map((i) => ({ name: i.name, at: across(i.sign) }));
  const middle = signs.map((s) => s.at).sort((a, b) => a - b)[Math.floor(signs.length / 2)];
  const off = signs.filter((s) => Math.abs(s.at - middle) > OFF);
  if (off.length > 0) bad.push({ line: off.map((s) => `${s.name} ${said(s.at - middle)}`) });
  for (const i of all) {
    const inside = (b) =>
      i.x >= b.x - 0.5 && i.y >= b.y - 0.5 && i.x + i.w <= b.x + b.w + 0.5 && i.y + i.h <= b.y + b.h + 0.5;
    if (!bars.some(inside)) bad.push({ past: i.name, is: [i.x, i.y, i.w, i.h].map(said) });
    if (i.empty === true) bad.push({ empty: i.name });
    if (!i.presses) bad.push({ press: i.name });
  }
  const alone = (i) => i?.status === true && i.sign !== null && !i.worded;
  // by what it is: where its sign stands alone its words aren't drawn, and one put in by this scene says them nowhere else
  const release = !all.some((i) => i.mark === true);
  if (line && release && (rail === null || wanted >= SIDE_GAP))
    for (const [n, i] of all.entries())
      if (i.reach != null && i.reach < FINGER && !(alone(i) && alone(all[n + 1])))
        bad.push({ finger: `${i.name} ${said(i.reach)}` });
  return bad;
}

/** The items but the speed whose place or size is not the same in two readings. */
function moved(a, b) {
  const box = (i) => [i.x, i.y, i.w, i.h, i.sign?.x ?? 0, i.sign?.y ?? 0];
  if (a.items.length !== b.items.length) return [`${a.items.length} items, then ${b.items.length}`];
  return a.items.flatMap((i, n) =>
    i.name !== "Speed" && box(i).some((v, k) => Math.abs(v - box(b.items[n])[k]) > 0.1) ? [i.name] : [],
  );
}

/** What of a camera and a microphone in use is seen: whole in the window and under nothing. */
const LIVE = `[...document.querySelectorAll("[data-live-lamp], [data-live]")].filter((e) => {
  const r = e.getBoundingClientRect();
  const over = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
  const own = e.closest("button") ?? e;
  return r.width >= 8 && r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight && own.contains(over);
}).map((e) => e.dataset.liveLamp ?? "LIVE")`;

/** Every item's place by its name, but that of what is live and of the speed, which it moves; on a phone's bar the
 *  network's too, which leaves its place to it where there is no room for both. */
const places = ({ line, items, arrow }) =>
  Object.fromEntries(
    [...items, ...(arrow === null ? [] : [arrow])]
      .filter((i) => !/^(LIVE|Stop your|Camera|Microphone|Speed)/.test(i.name) && !(line && i.name === "Network"))
      .map((i) => [i.name, [i.x, i.y, i.w, i.h]]),
  );

/** The camera and the microphone in a phone's use in each of the windows, then let go: what is wrong. */
async function live({ page, url, windows, finger, settled, shots }) {
  const at = new URL(url);
  at.search = "?core=demo&skins=wide";
  const media = ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--window-size=1440,900"];
  const { b, p, errors } = await page({ at: at.href, extra: finger ? media : [MOUSE, ...media], preload: DIAG });
  const bad = [];
  const read = {};
  const name = "Wide phone";
  const walk = async (how) => {
    for (const mark of ["marked", "plain"]) {
      // the mark is put away and back by its place alone: the collector's own watches the page
      await p.eval(`document.documentElement.toggleAttribute("data-no-mark", ${mark === "plain"})`);
      for (const w of windows) {
        await windowOf(p, WINDOWS[w]);
        await settled(p);
        await barBack(p);
        await marked(p);
        await p.eval(says("99 %"));
        const what = `live ${w} ${mark}`;
        const bar = await settled(p);
        const now = places(bar);
        bad.push(...uneven(bar).map((x) => ({ at: how === "in use" ? what : `${what}, ${how}`, ...x })));
        if (how === "in use") {
          read[what] = now;
          const seen = await p.eval(LIVE);
          // a phone's bar has a sign for each, a larger window's one mark for both
          if (seen.length !== (bar.line ? 2 : 1)) bad.push({ at: what, seen });
          if (shots !== null) {
            const { data } = await p.send("Page.captureScreenshot", { format: "png" });
            writeFileSync(join(shots, `${what.replace(/ +/g, "-")}.png`), Buffer.from(data, "base64"));
            writeFileSync(join(shots, `${what.replace(/ +/g, "-")}.json`), JSON.stringify(bar));
          }
          continue;
        }
        const off = Object.keys(now).filter((n) =>
          now[n].some((v, k) => Math.abs(v - (read[what][n]?.[k] ?? 1e9)) > 0.5),
        );
        if (off.length > 0)
          bad.push({ at: what, moves: off.map((n) => [n, now[n].map(said), read[what][n]?.map(said)]) });
      }
    }
  };
  try {
    await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
    await p.eval(`document.head.insertAdjacentHTML("beforeend",
      "<style>[data-no-mark] [data-diag-slot] { display: none !important }</style>")`);
    await configure(p, name);
    for (const kind of ["camera", "mic"]) {
      await choose(p, kind, "ask");
      await until(async () => (await state(p))?.live[kind].chosen ?? null, 30000, `the browser's ${kind}`);
    }
    await saveConfig(p);
    await powerOn(p, 1, name);
    const used = async () => {
      const now = (await state(p))?.live.status;
      return Boolean(now?.camera && now.mic);
    };
    await until(async () => (await used()) || null, 30000, "the phone's status naming both");
    await walk("in use");
    // the computer's bar has the button that lets them go
    await windowOf(p, WINDOWS["1280x800"]);
    await until(
      () => p.eval(`(() => { const b = document.querySelector("[data-live-stop]"); b?.click(); return b && true; })()`),
      5000,
      "LIVE",
    );
    await until(async () => !(await used()) || null, 15000, "both let go");
    await walk("let go");
    if (errors.length > 0) bad.push({ at: "live", errors: errors.slice(0, 3) });
  } catch (e) {
    bad.push({ at: "live", failed: String(e.message ?? e) });
  } finally {
    await b.close();
  }
  return { bad, looks: Object.keys(read).length };
}

/** The bar once it stands still. */
async function settled(p) {
  let last = "";
  return until(
    async () => {
      const now = await p.eval(READ);
      const text = JSON.stringify(now);
      if (text === last) return now;
      last = text;
      await sleep(120);
      return null;
    },
    8000,
    "the bar at rest",
  );
}

export async function barEven({ page, url, opt }) {
  const some = (name, list) => opt(name, null)?.split(",") ?? Object.keys(list);
  const shots = opt("--shots", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const bad = [];
  const steps = {};
  let looks = 0;
  for (const id of some("--phones", { ...PHONES, live, ...SAYS }))
    for (const finger of [true, false]) {
      const phone = id in SAYS ? PHONES.wide : PHONES[id];
      const windows = some("--windows", WINDOWS).filter((w) => WINDOWS[w].finger === finger);
      if (windows.length === 0) continue;
      if (id === "live") {
        const looked = await live({ page, url, windows, finger, settled, shots });
        bad.push(...looked.bad);
        looks += looked.looks;
        continue;
      }
      const at = new URL(address(url, phone));
      for (const [k, v] of Object.entries(SAYS[id]?.search ?? {})) at.searchParams.set(k, v);
      const { b, p, errors } = await page({ at: at.href, extra: finger ? [] : [MOUSE], preload: DIAG });
      /** Every window with the bar as it is now: `what` says how. */
      const look = async (what) => {
        for (const w of windows) {
          await windowOf(p, WINDOWS[w]);
          await settled(p);
          await barBack(p);
          if (what[1] === "marked") await marked(p);
          const at = [id, w, ...what].join(" ");
          let first = null;
          for (const figure of FIGURES) {
            // where there is no room for the gauge beside a figure, it stands there only while there is none
            if (figure === "" && !(await p.eval(GAUGED))) continue;
            await p.eval(says(figure));
            const now = await settled(p);
            looks++;
            for (const x of uneven(now)) bad.push({ at: `${at}, ${figure === "" ? "no figure" : figure}`, ...x });
            first ??= now;
            const off = moved(first, now);
            if (off.length > 0) bad.push({ at: `${at}, ${figure}`, moves: off });
            if (now.rail !== null && what[1] === "marked") steps[at] = stepsOf(now);
            if (shots !== null) {
              const name = join(
                shots,
                `${[at, figure === "" ? "none" : figure.replace(" %", "")].join(" ").replace(/ +/g, "-")}`,
              );
              const { data } = await p.send("Page.captureScreenshot", { format: "png" });
              writeFileSync(`${name}.png`, Buffer.from(data, "base64"));
              writeFileSync(`${name}.json`, JSON.stringify(now));
            }
          }
          const missing = await p.eval(
            `${JSON.stringify(SAYS[id]?.seen ?? [])}.filter((m) => document.querySelector("footer " + m) === null)`,
          );
          if (missing.length > 0) bad.push({ at, missing });
        }
      };
      try {
        await windowOf(p, WINDOWS[windows[0]]);
        // the phone stands still (`still`), so no report of its own writes the figure anew
        await start(p, phone);
        // as it is met, its lid's button in full where there is room, then opened, then closed again
        const steps = phone.opens === true ? ["new", "open", "closed"] : ["new"];
        for (const mark of ["marked", "plain"]) {
          if (mark === "plain") {
            await p.eval(`document.getElementById("ngfxe-diag-mark")?.remove()`);
            await sleep(200);
          }
          for (const step of mark === "marked" ? steps : steps.slice(-1)) {
            if (step !== "new" && mark === "marked") {
              await p.eval(`document.querySelector("[data-pose-switch]").click()`);
              await sleep(700);
            }
            await look([step, mark]);
          }
        }
        // a computer's full screen, its bar brought back: the arrow stands at that bar's end too
        if (!finger) {
          await openView(p);
          await click(p, '[data-item="immersive"]', "");
          await until(() => p.eval(`document.querySelector("[data-bar-corner]") !== null || null`), 5000, "the arrow");
          await look(["full", "plain"]);
        }
        if (errors.length > 0) bad.push({ at: `${id} ${finger ? "finger" : "mouse"}`, errors: errors.slice(0, 3) });
      } finally {
        await b.close();
      }
    }
  // of each kind the first ones, and how many there are
  const kinds = {};
  for (const x of bad) (kinds[Object.keys(x).find((k) => k !== "at") ?? ""] ??= []).push(x);
  const shown = Object.values(kinds).flatMap((list) => list.slice(0, 10));
  const wrong = Object.fromEntries(Object.entries(kinds).map(([k, list]) => [k, list.length]));
  return { ok: bad.length === 0, looks, bad: shown, wrong, steps };
}

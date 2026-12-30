// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `one-page` scene, on the demo core: the app's page is one page for every phone. Each of the demo core's
// phones (drawn, a photo, of two positions, a communicator, of one wide display) is started in a phone's windows,
// upright and on their sides, and a computer's, and looked at in every way its View lists. In each:
//
// - `bar`: the bar holds the same items in the same order, but for the lid's button, which only a phone that opens has;
//   none overlaps another, none is cut, none has a ground of its own;
// - `turned`: in a window that stands no part of the app is turned;
// - `centred`: the phone stands in the middle of its room, within a pixel;
// - `notes`: no note lies over a display or a key;
// - `display`: nothing of the app is over a display at rest;
// - `edge`: the lid's edge overlaps no key and no display;
// - `steady`: a sign beside the case changes for its own key and its own pointer alone.
//
// Over all of them, `rows`: View's rows and App's tabs have one order and one set of names, a phone without a use for
// one leaves it out. And on the phone that opens, `lid`: its button has the same box open and closed; it and the word
// beside the edge stand out until the first use, also after a reload; a double click opens it and presses no key; Enter
// opens and closes it. `lights`: a key shown twice lights once, where it is pressed. `touched`: a tap on a
// display brings nothing of the app's own, whether it takes touch or not, and moves nothing of the phone. And `said`:
// what the app has to say of a phone stands in one place, one line at a time, over the bar and as wide as the stage, on
// no display and no key; that the sound waits for a tap moves nothing and goes with a tap anywhere, also one on a
// display that takes no touch; a phone switched off, by its own key or the menu, says so and comes back by the button there, as
// large as it was.
//
// `--phones`, `--windows`, `--parts`: some of them, by commas (the parts: `pages`, which `lid` and `touched` follow, and
// `said`); `--shots DIR`: a picture of each look. `--dies DIR,…`: real phones in place of the demo core's, each made from
// the flash image in its folder (`final.nor`, with `final.nand` where it has one); by hand, as it takes some minutes a
// phone.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { pictured } from "./communicator.mjs";
import {
  barBack,
  click,
  closeView,
  key,
  keyCentre,
  makePhone,
  menuAway,
  menuSection,
  openView,
  powerOn,
  settledCentre,
  state,
} from "./drive.mjs";

export const MOUSE =
  "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";

/** The demo core's phones: the skins each is there with (`?skins=`), its card, whether it opens, and whether
 *  it has *Screen and keys* then. */
export const PHONES = {
  drawn: { skins: null, name: "Everyday phone" },
  photo: { skins: null, name: "Photo Phone" },
  poses: { skins: "poses", name: "Two-pose phone", opens: true },
  communicator: { skins: "communicator", name: "Communicator", opens: true, large: true },
  wide: { skins: "wide", name: "Wide phone" },
};

/** The windows: phones' upright, phones' on their sides, a computer's. */
const WINDOWS = {
  "320x568": { width: 320, height: 568, finger: true },
  "360x640": { width: 360, height: 640, finger: true },
  "393x700": { width: 393, height: 700, finger: true },
  "430x800": { width: 430, height: 800, finger: true },
  "734x343": { width: 734, height: 343, finger: true },
  "852x393": { width: 852, height: 393, finger: true },
  "1440x900": { width: 1440, height: 900, finger: false },
};

/** The bar's items by their marks, in the one order; the lid's is not on every phone. The speed stands beside the bar's
 *  free room: that lies before the status on a computer and after it on a phone, where the network is the first. */
const ITEMS = {
  speed: "[data-speed]",
  network: "[data-net]",
  lid: "[data-pose-switch]",
  view: "[data-stage-view]",
  size: "[data-size-control]",
  app: "[data-menu-toggle]",
  hide: "[data-bar-toggle]",
};

/** The longest a real phone takes to its own first picture, ms. */
const FIRST_PICTURE_MS = 300_000;

/** What the page has of the app beside the phone, over the stage. */
const OVER = `:is([data-pill], [data-lid-edge], [data-note-strip], [data-hint], [data-telephone-note], [data-start-line],
  [data-bar-corner], [data-stage-corner] button)`;

/** The page as it stands: boxes in the glass's CSS pixels, however the page lies. */
const READ = `(() => {
  const of = (r) => ({ x: r.left, y: r.top, w: r.width, h: r.height });
  const box = (e) => of(e.getBoundingClientRect());
  const shown = (e) => {
    if (e.getClientRects().length === 0 || e.closest("[inert]") !== null) return false;
    if (getComputedStyle(e).visibility === "hidden") return false;
    for (let at = e; at !== null; at = at.parentElement) if (Number(getComputedStyle(at).opacity) < 0.02) return false;
    return true;
  };
  const all = (s, at = document) => [...at.querySelectorAll(s)].filter(shown);
  // how far an element is turned on the glass, whole degrees: its own transform and all it stands in
  const turn = (e) => {
    let deg = 0;
    for (let at = e; at instanceof Element; at = at.parentElement) {
      const s = getComputedStyle(at);
      if (s.transform !== "none") {
        const m = new DOMMatrix(s.transform);
        deg += (Math.atan2(m.b, m.a) * 180) / Math.PI;
      }
      if (s.rotate !== "none") deg += parseFloat(s.rotate) || 0;
    }
    return ((Math.round(deg) % 360) + 360) % 360;
  };
  const clear = (c) => /^(transparent|rgba\\(.*, 0\\)|.*\\/ 0\\))$/.test(c);
  // the words of an element, line by line
  const words = (e) => {
    const lines = [];
    const at = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
    while (at.nextNode()) {
      const p = at.currentNode.parentElement;
      if (at.currentNode.textContent.trim() === "" || !shown(p) || p.closest(".sr-only") !== null) continue;
      const range = document.createRange();
      range.selectNodeContents(at.currentNode);
      lines.push(...[...range.getClientRects()].filter((r) => r.width > 0).map(of));
    }
    return lines;
  };
  // the letters of an element's words, in one box: a line's own box is higher than what is written in it
  const letters = (e) => {
    const pen = document.createElement("canvas").getContext("2d");
    const s = getComputedStyle(e);
    pen.font = [s.fontStyle, s.fontWeight, s.fontSize, s.fontFamily].join(" ");
    const m = pen.measureText(e.textContent);
    const lines = words(e);
    const [first, last] = [lines[0], lines.at(-1)];
    const y = first.y + m.fontBoundingBoxAscent - m.actualBoundingBoxAscent;
    const x = Math.min(...lines.map((l) => l.x));
    return {
      x,
      y,
      w: Math.max(...lines.map((l) => l.x + l.w)) - x,
      h: last.y + m.fontBoundingBoxAscent + m.actualBoundingBoxDescent - y,
    };
  };
  // a computer's bar has the phone's status and, at its end, the controls
  const bars = all("[data-status-line], [data-status-bar], [data-status-bar-end]");
  const bar = bars[0];
  // the arrow stands over the bar's end
  const ends = all("[data-bar-corner]:not([data-away])");
  const items = Object.entries(${JSON.stringify(ITEMS)}).flatMap(([id, mark]) =>
    [...bars, ...ends].flatMap((b) => all(mark, b)).slice(0, 1).map((e) => {
      const ground = e.closest("button") ?? e;
      return { id, ...box(e), words: words(e), ground: clear(getComputedStyle(ground).backgroundColor) ? null : getComputedStyle(ground).backgroundColor };
    }));
  const over = all(${JSON.stringify(OVER)}).filter((e) => e.childElementCount > 0 || e.innerText !== "");
  // the keys that lie under a box, by their own shapes: a drawn key takes the pointer, one on a photo is an outline
  const outlines = all("[data-phone-keys] svg [data-key]").flatMap((e) => {
    const line = e instanceof SVGGeometryElement ? e : e.querySelector("path, rect, circle, ellipse, polygon");
    if (line === null) return [];
    const [at, back] = [line.getBoundingClientRect(), line.getScreenCTM().inverse()];
    const holds = (x, y) =>
      x >= at.left && x <= at.right && y >= at.top && y <= at.bottom && line.isPointInFill(new DOMPoint(x, y).matrixTransform(back));
    return [{ id: e.dataset.key, holds }];
  });
  const keysAt = (x, y) => [
    ...document.elementsFromPoint(x, y).flatMap((e) => (e.dataset.key === undefined ? [] : [e.dataset.key])),
    ...outlines.filter((o) => o.holds(x, y)).map((o) => o.id),
  ];
  const keysUnder = (r) => {
    const found = new Set();
    for (let x = r.x + 1; x <= r.x + r.w - 1; x += 4)
      for (let y = r.y + 1; y <= r.y + r.h - 1; y += 4) for (const id of keysAt(x, y)) found.add(id);
    return [...found];
  };
  const displays = all("[data-lcd], [data-sub-display]").map((e) => ({ id: e.dataset.subDisplay ?? "main", ...box(e) }));
  // the displays and the keys that the lid's edge takes presses of, asked at its points: its box reaches past its shape
  const taken = (e) => {
    const r = box(e);
    const found = new Set();
    for (let x = r.x + 1; x < r.x + r.w; x += 2)
      for (let y = r.y + 1; y < r.y + r.h; y += 2) {
        if (document.elementFromPoint(x, y) !== e) continue;
        for (const id of keysAt(x, y)) found.add(id);
        for (const d of displays)
          if (x - d.x > 0.5 && d.x + d.w - x > 0.5 && y - d.y > 0.5 && d.y + d.h - y > 0.5) found.add(d.id);
      }
    return [...found];
  };
  /** Whether a press in the middle of it is its own. */
  const pressed = (e) => {
    const r = e.getBoundingClientRect();
    return e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
  };
  const phone = all("[data-phone-keys]")[0];
  const area = all("[data-stage-area]")[0];
  return {
    bar: bar === undefined ? null : { rail: bar.dataset.rail ?? null, stowed: bar.closest("[inert]") !== null, boxes: bars.map(box) },
    items,
    turned: [...bars.flatMap((b) => all("button, [data-slot]", b)), ...over.flatMap((e) => (e.dataset.pill === undefined ? [e, ...all("button, svg, span", e)] : all("svg", e)))]
      // the arrow's sign points the way its bar goes
      .filter((e) => e.closest("[data-bar-sign]") === null)
      .map((e) => ({ what: (e.getAttribute("aria-label") ?? e.innerText ?? e.tagName).slice(0, 24), deg: turn(e) }))
      ,
    phoneTurn: phone === undefined ? 0 : turn(phone),
    over: over.map((e) => ({ id: Object.keys(e.dataset).find((k) => k !== "slot") ?? e.tagName, name: (e.getAttribute("aria-label") ?? e.innerText ?? "").replace(/\\s+/g, " ").slice(0, 40), ...box(e), keys: keysUnder(box(e)), pressed: pressed(e) })),
    phone: phone === undefined ? null : box(phone),
    stage: area === undefined ? null : { way: area.dataset.closeUp ?? "whole", ...box(area) },
    displays,
    keys: all("[data-phone-keys] [data-key], [data-pill] [data-key]").map((e) => ({ id: e.dataset.key, place: e.dataset.place ?? null, pill: e.closest("[data-pill]") !== null, ...box(e) })),
    edge: all("[data-lid-edge] button").map((e) => ({ name: e.getAttribute("aria-label"), ...box(e), takes: taken(e) }))[0] ?? null,
    lid: all("[data-lid-handle], [data-lid-told]").map((e) => {
      const [id, is] = e.dataset.lidHandle === undefined ? ["word", letters(e)] : ["handle", box(e)];
      return { id, ...is, keys: keysUnder(is) };
    }),
  };
})()`;

/** Two boxes over each other by more than `by`, px. */
const meet = (a, b, by = 0.5) =>
  a.x + a.w - b.x > by && b.x + b.w - a.x > by && a.y + a.h - b.y > by && b.y + b.h - a.y > by;
const near = (a, b, by) => Math.abs(a - b) <= by;
const say = (b) => [b.x, b.y, b.w, b.h].map((v) => Math.round(v * 10) / 10).join(" ");

/** The displays and the keys of a page as it was read that lie under `over`, a box of the page's own over the stage. A key
 *  that the page has a button for is used at that button: its outline at the case's edge may lie under the box, the
 *  button may not. */
function hidden(at, over) {
  const own = (id) => at.keys.filter((k) => k.pill && k.id === id);
  const keys = over.keys.filter((id) => own(id).length === 0 || own(id).some((k) => meet(over, k)));
  return [...at.displays.filter((k) => meet(over, k)).map((k) => k.id), ...keys];
}

/** One box in another, by `by` px. */
const within = (a, b, by) =>
  a.x >= b.x - by && a.y >= b.y - by && a.x + a.w <= b.x + b.w + by && a.y + a.h <= b.y + b.h + by;

/** What is wrong with a page as it was read, by the check's name. */
function wrongWith(at, { opens, finger, lies = 0 }) {
  const bad = [];
  const { bar, items } = at;
  if (bar === null) return [{ bar: "none" }];
  // along the bar as it is read: a rail at the right begins at the page's foot, which on a page turned clockwise in its
  // window is at the window's left
  const along = (i) => {
    if (bar.rail === null) return i.x;
    if (lies !== 0) return (lies === 90) === (bar.rail === "right") ? i.x : -(i.x + i.w);
    return bar.rail === "right" ? -(i.y + i.h) : i.y;
  };
  const order = [...items].sort((a, b) => along(a) - along(b)).map((i) => i.id);
  const due = Object.keys(ITEMS).filter((id) =>
    id === "lid" ? opens : id === "size" ? !finger : ["app", "hide"].includes(id) ? finger : true,
  );
  if (finger) due.unshift(...due.splice(1, 1));
  if (order.join() !== due.join()) bad.push({ bar: "its items", are: order.join(" "), due: due.join(" ") });
  for (const [n, a] of items.entries()) {
    // the arrow has a finger's breadth, over the end of the room beside the last item: none of what that says is under
    // it, but for the edge of a letter at the narrowest
    for (const b of items.slice(n + 1))
      if (b.id === "hide" ? a.words.some((w) => meet(w, b, 2)) : meet(a, b))
        bad.push({ bar: `${a.id} over ${b.id}`, a: say(a), b: say(b) });
    if (!bar.boxes.some((b) => within(a, b, 0.5)))
      bad.push({ bar: `${a.id} past its end`, is: say(a), of: bar.boxes.map(say) });
    // a line of words is measured with the room beside its first and last letter
    const cut = a.words.filter((w) => !within(w, a, 1) && !bar.stowed);
    if (cut.length > 0) bad.push({ bar: `${a.id}'s words cut`, words: cut.map(say), of: say(a) });
    if (a.ground !== null && a.id !== "size") bad.push({ bar: `${a.id} has a ground`, is: a.ground });
  }
  // the app lies as the glass is held: as the page says it is, else as the window stands
  const askew = at.turned.filter((t) => t.deg !== lies);
  if (askew.length > 0) bad.push({ turned: askew.slice(0, 4), due: lies });
  const { phone, stage } = at;
  if (phone !== null && stage !== null && stage.way === "whole") {
    // the strip of a note takes its height from the phone's room
    const strip = at.over.find((o) => o.id === "noteStrip");
    const room = { ...stage, h: strip !== undefined && lies === 0 ? strip.y - stage.y : stage.h };
    if (strip !== undefined && lies !== 0) return bad;
    const off = { x: phone.x + phone.w / 2 - (room.x + room.w / 2), y: phone.y + phone.h / 2 - (room.y + room.h / 2) };
    if (!near(off.x, 0, 1) || !near(off.y, 0, 1)) bad.push({ centred: say(phone), of: say(room) });
  }
  const notes = at.over.filter((o) => ["noteStrip", "hint", "telephoneNote", "startLine"].includes(o.id));
  for (const n of notes) {
    const under = hidden(at, n);
    if (under.length > 0) bad.push({ notes: `${n.id} "${n.name}"`, over: under.slice(0, 6) });
  }
  for (const o of at.over.filter((o) => !notes.includes(o))) {
    const under = at.displays.filter((d) => meet(o, d));
    if (under.length > 0) bad.push({ display: `${o.id} "${o.name}"`, is: say(o), over: say(under[0]) });
  }
  if (at.edge !== null) {
    if (at.edge.takes.length > 0) bad.push({ edge: say(at.edge), over: at.edge.takes });
    for (const l of at.lid) {
      const lies = [...at.displays.filter((k) => meet(l, k)).map((k) => k.id), ...l.keys];
      if (lies.length > 0) bad.push({ edge: `its ${l.id}`, is: say(l), over: lies });
      if (!within(l, at.stage, 0.5)) bad.push({ edge: `its ${l.id} cut`, is: say(l), of: say(at.stage) });
    }
  }
  return bad;
}

/** View's rows as they stand open, by their names: what is on, what waits and why. */
const ROWS = `[...document.querySelectorAll('[data-view-sheet] [data-item], [role="menu"] [data-item]')].map((e) => ({
  id: e.dataset.item,
  // its name alone: without the reason it waits for, and the size Fit comes to
  words: (e.getAttribute("aria-label") ?? e.innerText.split("\\n")[0]).replace(/ \\(.*\\)$/, "").replace(/\\s+/g, " ").trim(),
  waits: e.hasAttribute("data-disabled") || e.disabled === true || e.getAttribute("aria-disabled") === "true",
  on: ["aria-checked", "aria-pressed", "aria-selected"].some((a) => e.getAttribute(a) === "true"),
}))`;

/** The names of the View sheet's rows that take more than a line. */
const BROKEN = `[...document.querySelectorAll("[data-view-sheet] [data-sheet-row]")].flatMap((row) => {
  const at = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
  const out = [];
  while (at.nextNode()) {
    const range = document.createRange();
    range.selectNodeContents(at.currentNode);
    const lines = new Set([...range.getClientRects()].filter((r) => r.width > 0).map((r) => Math.round(r.top)));
    if (lines.size > 1) out.push(at.currentNode.textContent);
  }
  return out;
})`;

export async function onePage({ page, url, opt }) {
  const dies = opt("--dies", null);
  const phones =
    dies === null
      ? PHONES
      : Object.fromEntries(
          dies.split(",").map((die) => [basename(/^r\d+$/.test(basename(die)) ? dirname(die) : die), { die }]),
        );
  const some = (name, list) => {
    const only = opt(name, null);
    return only === null ? Object.keys(list) : only.split(",");
  };
  const shots = opt("--shots", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const bad = [];
  const rows = {};
  const tabs = {};
  let looks = 0;
  const all = [];
  let rounds = 0;
  const lids = [];
  const parts = some("--parts", { pages: 1, lid: 1, touched: 1, said: 1 });
  for (const id of parts.includes("pages") ? some("--phones", phones) : []) {
    const phone = phones[id];
    for (const finger of [true, false]) {
      const windows = some("--windows", WINDOWS).filter((w) => WINDOWS[w].finger === finger);
      if (windows.length === 0) continue;
      const { b, p, errors } = await page({ at: address(url, phone), extra: finger ? [] : [MOUSE] });
      try {
        const shot = async (label) => {
          if (shots === null) return;
          const { data } = await p.send("Page.captureScreenshot", { format: "png" });
          writeFileSync(join(shots, `${label.replace(/ +/g, "-")}.png`), Buffer.from(data, "base64"));
        };
        await sized(p, WINDOWS[windows[0]]);
        await start(p, phone);
        // the demo core's phones are known; a real one says so itself
        const opens =
          phone.die === undefined
            ? phone.opens === true
            : await p.eval(`!!document.querySelector("[data-pose-switch]")`);
        if (opens && !lids.includes(id)) lids.push(id);
        const poses = opens ? ["closed", "open"] : [null];
        for (const pose of poses) {
          if (pose !== null) await toPose(p, pose);
          for (const w of windows) {
            await sized(p, WINDOWS[w]);
            const sheet = await openView(p);
            const list = await p.eval(ROWS);
            const broken = finger && WINDOWS[w].width >= 360 ? await p.eval(BROKEN) : [];
            if (broken.length > 0) bad.push({ at: `${id} ${pose ?? ""} ${w}`, rows: "a name on two lines", broken });
            await closeView(p);
            rows[`${id} ${pose ?? ""} ${w}`] = { finger, list, sheet };
            const ways = list.filter((r) => r.id.startsWith("as-") && !r.waits).map((r) => r.id);
            for (const way of ways.length === 0 ? [null] : ways) {
              if (way !== null) await choose(p, way);
              await sleep(700);
              const read = await p.eval(READ);
              const label = [id, pose, w, way].filter((x) => x !== null).join(" ");
              looks++;
              all.push({ label, read });
              for (const x of wrongWith(read, { opens, finger })) bad.push({ at: label, ...x });
              await shot(label);
            }
            const now = `${id} ${pose ?? ""} ${w}`;
            for (const x of await lights(p, { finger })) bad.push({ at: now, ...x });
            for (const x of await steady(p, { finger })) bad.push({ at: now, ...x });
            if (!finger) continue;
            // the bar away: its tab alone is left, over nothing of the phone
            await tap(p, "[data-bar-toggle]");
            await sleep(900);
            const away = await p.eval(READ);
            all.push({ label: `${now} away`, read: away });
            await shot(`${now} away`);
            looks++;
            const tab = away.over.find((o) => o.id === "barCorner");
            const under =
              tab === undefined ? [] : [...away.displays.filter((k) => meet(tab, k)).map((k) => k.id), ...tab.keys];
            if (tab === undefined || under.length > 0)
              bad.push({ at: `${now} away`, tab: tab && say(tab), over: under });
            await tap(p, "[data-bar-toggle]");
            await sleep(900);
            tabs[`${id} ${pose ?? ""} ${w}`] = await appTabs(p);
            if (ways.includes("as-large")) await choose(p, "as-large");
            const { steps, wrong } = await round(p, { opens, finger });
            if (steps > 0) rounds++;
            for (const x of wrong) bad.push({ at: now, ...x });
          }
        }
        if (errors.length > 0) bad.push({ at: `${id} ${String(finger)}`, errors });
      } finally {
        await b.close();
      }
    }
  }
  if (shots !== null) writeFileSync(join(shots, "read.json"), JSON.stringify({ all, rows, tabs }, null, 1));
  for (const id of parts.includes("lid") ? lids : [])
    for (const w of ["393x700", "1440x900"].filter((x) => some("--windows", WINDOWS).includes(x)))
      for (const x of await lid({
        page,
        at: address(url, phones[id]),
        phone: phones[id],
        window: WINDOWS[w],
        large: Object.entries(rows).some(
          ([at, { list }]) => at.startsWith(`${id} `) && list.some((r) => r.id === "as-large"),
        ),
      }))
        bad.push({ at: `${id} ${w} lid`, ...x });
  for (const id of parts.includes("touched") ? some("--phones", phones) : [])
    for (const w of ["393x700", "1440x900"].filter((x) => some("--windows", WINDOWS).includes(x))) {
      const ways = new Set(
        Object.entries(rows)
          .filter(([at]) => at.startsWith(`${id} `) && at.endsWith(w))
          .flatMap(([, { list }]) =>
            list.filter((r) => ["as-large", "as-whole"].includes(r.id) && !r.waits).map((r) => r.id),
          ),
      );
      for (const way of ways.size === 0 ? [null] : ways)
        for (const x of await touched({
          page,
          at: address(url, phones[id]),
          phone: phones[id],
          window: WINDOWS[w],
          way,
        }))
          bad.push({ at: [id, w, way ?? ""].join(" "), ...x });
    }
  for (const id of parts.includes("said") ? some("--phones", phones) : [])
    for (const w of ["393x700", "852x393", "1440x900"].filter((x) => some("--windows", WINDOWS).includes(x))) {
      const picture = shots === null ? null : (what) => join(shots, `said-${id}-${w}-${what}.png`);
      for (const x of await said({
        page,
        at: address(url, phones[id]),
        phone: phones[id],
        window: WINDOWS[w],
        picture,
      }))
        bad.push({ at: `${id} ${w} said`, ...x });
    }
  bad.push(
    ...oneOrder(
      "View's rows",
      Object.entries(rows).map(([at, { list }]) => [at, list]),
    ),
  );
  bad.push(...oneOrder("App's tabs", Object.entries(tabs)));
  return { ok: bad.length === 0, looks, rounds, bad };
}

/** The demo core's page with a phone's `skins`, held still; a real phone's is the app's own. */
export function address(url, { die, skins }) {
  const at = new URL(url);
  if (die !== undefined) return at.href;
  at.search = "";
  for (const [k, v] of Object.entries({ core: "demo", still: "1", ...(skins && { skins }) })) at.searchParams.set(k, v);
  return at.href;
}

/** The page's window made so large, as a phone's held so or a computer's. */
export async function windowOf(p, { width, height, finger }) {
  await p.send("Emulation.setDeviceMetricsOverride", {
    width,
    height,
    deviceScaleFactor: 2,
    mobile: finger,
    screenOrientation: width > height ? { type: "landscapePrimary", angle: 90 } : { type: "portraitPrimary", angle: 0 },
  });
  if (finger) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
}

/** The same, once the page has settled in it, with its bar. */
async function sized(p, window) {
  await windowOf(p, window);
  await sleep(900);
  await barred(p);
}

/** The page with its bar: beside a phone held on its side it begins hidden in a phone's window on its side, which is
 *  `./bars.mjs`'s. */
async function barred(p) {
  await barBack(p);
  await sleep(900);
}

/** The lid's button and, where the phone has one, its edge, from the first use on, in a browser of its own. */
async function lid({ page, at, phone, window, large }) {
  const bad = [];
  const { b, p, errors } = await page({ at, extra: window.finger ? [] : [MOUSE] });
  const LID = `(() => {
    const e = document.querySelector("[data-pose-switch]");
    const r = e.getBoundingClientRect();
    const of = (v) => {
      const probe = document.body.appendChild(document.createElement("i"));
      probe.style.color = v;
      const c = getComputedStyle(probe).color;
      probe.remove();
      return c;
    };
    return {
      to: e.dataset.poseSwitch,
      words: e.innerText.trim(),
      accent: getComputedStyle(e).color === of("var(--primary)"),
      box: [r.left, r.top, r.width, r.height].map((v) => Math.round(v * 10) / 10),
      focused: document.activeElement === e,
      told: document.querySelector("[data-lid-told]")?.innerText.replace(/\\s+/g, " ") ?? null,
      way: document.querySelector("[data-stage-area]").dataset.closeUp ?? "whole",
      moving: document.getAnimations().filter((a) => a.playState === "running" && a.effect?.target?.closest?.("[data-phone-keys]")).length,
    };
  })()`;
  const enter = async () => {
    const k = { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13, text: "\r" };
    await p.key(k, true);
    await p.key(k, false);
  };
  /** The lid's moves are done and it takes a press again. */
  const settled = async (to) => {
    await until(async () => (await p.eval(LID)).to === to || null, 5000, `the lid's next move ${to}`);
    const { moving } = await p.eval(LID);
    if (moving > 0) bad.push({ lid: "moves by itself", to, moving });
    await sleep(900);
    return p.eval(LID);
  };
  const due = (what, is, should) => {
    if (JSON.stringify(is) !== JSON.stringify(should)) bad.push({ lid: what, is, due: should });
  };
  try {
    await sized(p, window);
    await start(p, phone);
    await sleep(700);
    const first = await p.eval(LID);
    due("before its first use it stands out", first.accent, true);
    // two clicks at one place: open, and it stays so; no key of the phone goes down
    const { x, y } = await settledCentre(p, "[data-pose-switch]", "");
    await p.click(x, y);
    await p.click(x, y);
    const down = (await state(p)).phone.keys_down;
    if (down.length > 0) bad.push({ lid: "a double click pressed", down });
    const open = await settled("closed");
    due("a double click opens it", open.to, "closed");
    if (large) due("the view it opens to", open.way === "whole", !window.finger);
    due("used, it is as the others", open.accent, false);
    await tap(p, "[data-pose-switch]");
    const closed = await settled("open");
    due("closed again it is as the others", closed.accent, false);
    due("its box closed and open", closed.box, open.box);
    // by the keyboard, which stays on it
    await p.eval(`document.querySelector("[data-pose-switch]").focus()`);
    await enter();
    due("Enter opens, the keyboard stays", (await settled("closed")).focused, true);
    await enter();
    due("Enter closes, the keyboard stays", (await settled("open")).focused, true);
    await p.eval("window.__before = true");
    await p.reload();
    // asked while the page goes, it does not answer
    await until(() => p.eval("window.__before === undefined || null").catch(() => null), 20000, "the page again");
    await start(p, phone);
    await sleep(700);
    const later = await p.eval(LID);
    due("at the next visit it is as the others", later.accent, false);
    due("nor are there words at its edge", later.told, null);
    if (errors.length > 0) bad.push({ errors });
  } catch (e) {
    bad.push({ lid: "it did not go through", why: String(e.message ?? e) });
  } finally {
    await b.close();
  }
  return bad;
}

/** A press of the page at a point: a finger's, or the mouse's. */
async function press(p, window, x, y) {
  if (window.finger) {
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 0 }] });
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  } else await p.click(x, y);
}

/** Taps on a phone's display, in a browser of its own: the page shows nothing of its own for them and nothing of the
 *  phone moves, whether that display takes touch or not. */
async function touched({ page, at, phone, window, way }) {
  const bad = [];
  const { b, p } = await page({ at, extra: window.finger ? [] : [MOUSE] });
  const boxes = () =>
    p.eval(`(() => {
      const of = (e) => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.width, r.height].map((v) => Math.round(v * 10) / 10).join(" "); };
      const seen = (e) => e.getClientRects().length > 0 && e.closest("[inert]") === null;
      return {
        phone: of(document.querySelector("[data-phone-keys]")),
        displays: [...document.querySelectorAll("[data-lcd], [data-sub-display]")].filter(seen).map(of),
        // the words of the app's on the stage and over the page, without the phone's own and what the sound waits for
        words: [...document.querySelectorAll('[data-note-strip] > :not([data-hint="sound"]), [data-hint]:not([data-hint="sound"]), [data-sonner-toast]')]
          .filter(seen)
          .map((e) => e.textContent.replace(/\\s+/g, " ").trim()),
        lit: document.querySelectorAll("[data-phone-keys] [data-down], [data-phone-keys][data-lit]").length,
      };
    })()`);
  try {
    await sized(p, window);
    await start(p, phone);
    await sleep(700);
    if (
      way === "as-large" &&
      (await p.eval(`document.querySelector("[data-pose-switch]")?.dataset.poseSwitch === "open"`))
    )
      await toPose(p, "open");
    if (way !== null) await choose(p, way);
    const before = await boxes();
    const { displays } = await p.eval(READ);
    const [d] = displays;
    const [x, y] = [d.x + d.w / 2, d.y + d.h / 2];
    for (const [n, ms] of [60, 300, 1700].entries()) {
      await press(p, window, x, y);
      await sleep(ms);
      const now = await boxes();
      if (JSON.stringify(now) !== JSON.stringify(before))
        bad.push({ touched: `something came of tap ${String(n + 1)}`, before, now });
    }
  } catch (e) {
    bad.push({ touched: "it did not go through", why: String(e.message ?? e) });
  } finally {
    await b.close();
  }
  return bad;
}

/** What stands in the strip of notes, with the page round it: the notes seen in it, its box, the bar's, the phone's and
 *  its displays'. */
const STRIP = `(() => {
  const of = (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; };
  const seen = (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
  const strip = document.querySelector("[data-note-strip]");
  const bar = document.querySelector("[data-status-line], [data-status-bar]");
  return {
    notes: [...strip.children].filter(seen).map((e) => e.innerText.replace(/\\s+/g, " ").trim()),
    strip: seen(strip) ? of(strip) : null,
    bar: of(bar),
    rail: bar.dataset.rail ?? null,
    stage: of(document.querySelector("[data-stage-area]")),
    phone: of(document.querySelector("[data-phone-keys]")),
    toasts: [...document.querySelectorAll("[data-sonner-toast]")].map((e) => e.innerText.replace(/\\s+/g, " ").trim()),
  };
})()`;

/** The app's one place for what it has to say of the phone, in a browser of its own: the sound held back as the phone
 *  starts without a press, then the phone, or its telephone, switched off and on again by the note. */
async function said({ page, at, phone, window, picture }) {
  const bad = [];
  const { b, p, errors } = await page({ at, extra: window.finger ? [] : [MOUSE] });
  const shot = async (what) => {
    if (picture === null) return;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(picture(what), Buffer.from(data, "base64"));
  };
  /** The one note there, in its one place. */
  const stands = (now, what, words) => {
    if (now.notes.length !== 1 || !now.notes[0].startsWith(words))
      bad.push({ said: what, notes: now.notes, due: words });
    if (now.toasts.some((t) => t.includes(words))) bad.push({ said: `${what}: in a toast too`, toasts: now.toasts });
    const { strip, stage, bar } = now;
    if (strip === null) return;
    const foot = now.rail === null ? bar.y : stage.y + stage.h;
    if (!near(strip.x, stage.x, 1) || !near(strip.w, stage.w, 1) || !near(strip.y + strip.h, foot, 1))
      bad.push({ said: `${what}: its place`, is: say(strip), stage: say(stage), bar: say(bar) });
    const high = window.finger ? [44, 76] : [36];
    if (!high.some((h) => near(strip.h, h, 1))) bad.push({ said: `${what}: its height`, is: strip.h, due: high });
    if (meet(strip, bar)) bad.push({ said: `${what}: over the bar`, is: say(strip), bar: say(bar) });
  };
  const still = (now, was, what) => {
    if (say(now.phone) !== say(was.phone)) bad.push({ said: what, is: say(now.phone), was: say(was.phone) });
  };
  try {
    await sized(p, window);
    // started by no press of a person's, so the browser holds the page's sound back; a phone that is made first is
    // made by presses
    const made = (await state(p)).phones.some((x) => x.name === phone.name);
    if (made) {
      await p.eval(`document.querySelector(${JSON.stringify(`button[aria-label="Start ${phone.name}"]`)}).click()`);
      // beside a phone on its side the bar begins hidden, and a note waits for it: had back by no press either
      if (window.finger) {
        await until(
          () => p.eval(`document.querySelector("[data-bar-toggle]") !== null || null`),
          20000,
          "the bar's arrow",
        );
        await sleep(500);
        await p.eval(`document.querySelector("[data-away] > [data-bar-toggle]")?.click()`);
      }
      await until(() => p.eval(`!!document.querySelector('[data-hint="sound"]') || null`), 20000, "the sound's note");
      await sleep(500);
      const held = await p.eval(STRIP);
      await shot("sound");
      stands(held, "the sound held back", window.finger ? "Tap anywhere for sound" : "Click for sound");
      // anywhere: on the phone's display, whether it takes touch or not
      const [d] = (await p.eval(READ)).displays;
      await press(p, window, d.x + d.w / 2, d.y + d.h / 2);
      await sleep(900);
      const after = await p.eval(STRIP);
      if (after.notes.some((n) => n.includes("for sound")))
        bad.push({ said: "the sound's note stays", notes: after.notes });
      if ((await state(p)).sound.held) bad.push({ said: "a tap on the display gives no sound" });
      still(after, held, "the phone moved for the sound's note");
    } else await start(p, phone);
    const before = await p.eval(STRIP);
    // by its own key, where one is in sight, and by the menu
    const power = await keyCentre(p, "power");
    for (const by of power === null ? ["menu"] : ["key", "menu"]) {
      let was = before;
      if (by === "key") await held(p, window, power, 1300);
      else {
        await menuSection(p, "actions");
        // beside a computer's stage the menu stays, as its person opened it
        if (!window.finger) {
          await sleep(600);
          was = await p.eval(STRIP);
        }
        await click(p, "[data-menu] button[data-power]", "");
        await menuAway(p);
      }
      await until(
        () => p.eval(`document.querySelector("[data-off-note]")?.dataset.offNote ?? null`),
        15000,
        `that it is off, by its ${by}`,
      );
      await sleep(1800);
      const off = await p.eval(STRIP);
      await shot(`off-by-${by}`);
      const what = await p.eval(`document.querySelector("[data-off-note]").dataset.offNote`);
      stands(off, `off by its ${by}`, `The ${what} is off`);
      const now = await p.eval(READ);
      for (const n of now.over.filter((o) => o.id === "noteStrip" || o.id === "offNote")) {
        const under = hidden(now, n);
        if (under.length > 0) bad.push({ said: `off by its ${by}: over the phone`, over: under.slice(0, 6) });
      }
      await tap(p, "[data-off-note] button");
      // no second press of it: it goes at once
      await sleep(200);
      if (await p.eval(`document.querySelector("[data-off-note]") !== null`)) bad.push({ said: "its button stays" });
      await until(
        async () => {
          const { phone: x } = await state(p);
          const { notes } = await p.eval(STRIP);
          return (x.powered && notes.length === 0) || null;
        },
        10000,
        "the phone on again, and nothing more to say",
      );
      await sleep(1800);
      still(await p.eval(STRIP), was, `on again after its ${by}, the phone is not as it was`);
    }
    if (errors.length > 0) bad.push({ errors });
  } catch (e) {
    bad.push({ said: "it did not go through", why: String(e.message ?? e) });
    await shot("lost").catch(() => undefined);
  } finally {
    await b.close();
  }
  return bad;
}

/** A key held for `ms`, by a finger or the mouse. */
async function held(p, { finger }, { x, y }, ms) {
  if (finger) await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 0 }] });
  else
    await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", buttons: 1, clickCount: 1 });
  await sleep(ms);
  if (finger) await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  else
    await p.send("Input.dispatchMouseEvent", {
      type: "mouseReleased",
      x,
      y,
      button: "left",
      buttons: 0,
      clickCount: 1,
    });
}

/** Lists of rows (`id`, `words`), each of its place, against one another: a row has one name everywhere, and no two rows
 *  stand in one order here and in the other there. */
function oneOrder(what, lists) {
  const bad = [];
  const words = new Map();
  const after = new Map();
  for (const [at, list] of lists)
    for (const [n, row] of list.entries()) {
      const was = words.get(row.id);
      if (was === undefined) words.set(row.id, { at, words: row.words });
      else if (was.words !== row.words) bad.push({ rows: what, at, is: row.words, elsewhere: was.words, in: was.at });
      for (const next of list.slice(n + 1)) {
        const other = after.get(`${next.id} ${row.id}`);
        if (other !== undefined) bad.push({ rows: what, at, order: `${row.id} before ${next.id}`, elsewhere: other });
        if (!after.has(`${row.id} ${next.id}`)) after.set(`${row.id} ${next.id}`, at);
      }
    }
  return bad.slice(0, 12);
}

/** A press of what `selector` finds, at its middle. */
async function tap(p, selector) {
  const { x, y } = await settledCentre(p, selector, "");
  await p.click(x, y);
}

/** App's tabs in the phone's sheet; the sheet closed again. */
async function appTabs(p) {
  await tap(p, "[data-phone-controls] [data-menu-toggle]");
  await until(() => p.eval(`!!document.querySelector('[role="tab"][data-section]') || null`), 5000, "App's tabs");
  await sleep(400);
  const list = await p.eval(`[...document.querySelectorAll('[role="tab"][data-section]')].map((e) => ({
    id: e.dataset.section,
    words: e.innerText.replace(/\\s+/g, " ").trim(),
  }))`);
  await escape(p);
  await until(
    () => p.eval(`!document.querySelector('[role="tab"][data-section]') || null`),
    5000,
    "App's sheet closed",
  );
  await sleep(300);
  return list;
}

async function escape(p) {
  const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
  await p.key(esc, true);
  await p.key(esc, false);
}

/** The page turned round by View's row, in a window that stands: all of the app lies as the phone does, one way and then
 *  the other, and the third press has the page as it was. */
async function round(p, how) {
  const row = async () => {
    const at = await openView(p);
    const there = await p.eval(
      `(() => { const e = document.querySelector('${at} [data-item="turn-round"]'); return e !== null && !e.disabled && e.getAttribute("aria-disabled") !== "true"; })()`,
    );
    if (there) await tap(p, `${at} [data-item="turn-round"]`);
    await sleep(300);
    await closeView(p);
    await sleep(900);
    await barred(p);
    return there;
  };
  const wrong = [];
  const sides = [];
  for (const step of [1, 2, 3]) {
    if (!(await row())) return { steps: step - 1, wrong };
    const at = await p.eval(READ);
    const lies = at.turned[0]?.deg ?? 0;
    sides.push(lies);
    for (const x of wrongWith(at, { ...how, lies })) wrong.push({ round: step, ...x });
    if (lies !== 0 && at.phoneTurn !== lies) wrong.push({ round: step, app: lies, phone: at.phoneTurn });
  }
  if (sides.join() !== "90,270,0" && sides.join() !== "270,90,0") wrong.push({ round: "its steps", are: sides });
  return { steps: 3, wrong };
}

/** Each key that is shown more than once, pressed at each of its places: one light, there. */
async function lights(p, { finger }) {
  const LIT = (
    id,
  ) => `[...document.querySelectorAll('[data-key="${id}"]')].filter((e) => e.getClientRects().length > 0 && e.closest("[inert]") === null)
    .map((e) => ({ place: e.dataset.place ?? "key", down: e.hasAttribute("data-down") }))`;
  const { keys } = await p.eval(READ);
  const twice = Map.groupBy(keys, (k) => k.id);
  const bad = [];
  for (const [id, at] of twice) {
    // a key's outline on a photo and its button beside the case are one place
    if (new Set(at.map((k) => k.place)).size < 2) continue;
    for (const k of at) {
      const [x, y] = [k.x + k.w / 2, k.y + k.h / 2];
      if (finger) await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 0 }] });
      else
        await p.send("Input.dispatchMouseEvent", {
          type: "mousePressed",
          x,
          y,
          button: "left",
          buttons: 1,
          clickCount: 1,
        });
      await sleep(150);
      const all = await p.eval(LIT(id));
      const lit = [...new Set(all.filter((e) => e.down).map((e) => e.place))];
      if (finger) await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      else await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
      await sleep(250);
      if (lit.length !== 1 || lit[0] !== (k.place ?? "key")) bad.push({ lights: id, pressed: k.place ?? "key", lit });
    }
  }
  if (!finger) await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 });
  return bad;
}

/** The signs beside the case as they are drawn: each one's ink, its ground and what else it shows. */
const SIGNS = `Object.fromEntries([...document.querySelectorAll("[data-pill], [data-lid-handle]")]
  .filter((e) => e.getClientRects().length > 0 && e.closest("[inert]") === null)
  .map((e) => [e.dataset.pill ?? "lid", [...e.querySelectorAll("svg, span")]
    .filter((x) => x.dataset.key === undefined && x.dataset.lidTold === undefined)
    .map((x) => { const s = getComputedStyle(x); return [s.color, s.opacity, s.fill, s.stroke].join(" "); }).join("; ")]))`;

/** A sign beside the case changes for its own key and its own pointer alone: read at rest, with the mouse over the phone,
 *  and while a key, the display, a key of the computer's and a sign itself are pressed. */
async function steady(p, { finger }) {
  const rest = await p.eval(SIGNS);
  if (Object.keys(rest).length === 0) return [];
  const bad = [];
  const { keys, displays } = await p.eval(READ);
  const mid = (b) => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });
  const move = ({ x, y }) => p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
  /** What differs from rest now, but for the sign of `own`. */
  const look = async (what, own = null) => {
    const now = await p.eval(SIGNS);
    for (const [id, was] of Object.entries(rest))
      if (now[id] !== was && !(own !== null && id.split(" ").includes(own)))
        bad.push({ steady: id, while: what, is: now[id], was });
    if (own !== null && Object.entries(rest).every(([id, was]) => !id.split(" ").includes(own) || now[id] === was))
      bad.push({ steady: own, while: what, is: "not lit" });
  };
  const during = async (what, at, own = null) => {
    const seen = held(p, { finger }, at, 500);
    await sleep(350);
    await look(what, own);
    await seen;
    if (!finger) await move({ x: 2, y: 2 });
    await sleep(400);
    await look(`${what}, let go`);
  };
  const plain = keys.filter((k) => !k.pill && k.place === null && k.id !== "power");
  const some = [plain[0], plain[Math.floor(plain.length / 2)], plain.at(-1)].filter((k) => k !== undefined);
  if (!finger)
    for (const [what, at] of [
      ["the mouse over a key", some[0]],
      ["the mouse over the display", displays[0]],
    ]) {
      if (at === undefined) continue;
      await move(mid(at));
      await sleep(350);
      await look(what);
    }
  for (const k of some) await during(`${k.id} pressed`, mid(k));
  if (displays[0] !== undefined) await during("the display pressed", mid(displays[0]));
  const five = { code: "Digit5", key: "5", text: "5", windowsVirtualKeyCode: 53 };
  await key(p, five, true);
  await sleep(350);
  await look("5 on the computer's keyboard");
  await key(p, five, false);
  await sleep(400);
  await look("5 on the computer's keyboard, let go");
  for (const k of keys.filter((k) => k.pill && k.id !== "power")) await during(`${k.id}'s sign pressed`, mid(k), k.id);
  return bad;
}

/** The phone started: the demo core's from its card, made first where there is only its flash image; a real one made
 *  from its flash image, or at a later visit from the card that left. */
export async function start(p, { die, name }) {
  const home = () =>
    until(
      async () => {
        const now = await state(p);
        return now?.phase === "ready" && !now.model.scanning ? now : null;
      },
      60000,
      "the app's Home",
    );
  let s = await home();
  if (die !== undefined) {
    if (!s.firmwareImages.some((i) => i.why === null)) {
      await p.setFiles(
        "ngfxe_open",
        ["final.nor", "final.nand"].map((x) => join(die, x)).filter((x) => existsSync(x)),
      );
      await until(
        async () => (s = await home()).firmwareImages.some((i) => i.why === null) || null,
        180000,
        "the flash image",
      );
    }
    const card =
      s.phones.find((ph) => ph.why === null) ??
      (await makePhone(
        p,
        s.firmwareImages.find((i) => i.why === null),
      ));
    await powerOn(p, 1, card.name);
    // a display that stays dark for most of the start has the page's own line over it meanwhile
    await until(() => pictured(p), FIRST_PICTURE_MS, "the phone's own picture");
    await barred(p);
    return;
  }
  if (!s.phones.some((ph) => ph.name === name)) {
    const image = s.firmwareImages.find((i) => i.key.includes("cd34"));
    await makePhone(p, image, name);
  }
  await powerOn(p, 1, name);
  await barred(p);
}

/** The phone in the position `pose`, by the bar's Lid. */
export async function toPose(p, pose) {
  if (await p.eval(`document.querySelector("[data-pose-switch]")?.dataset.poseSwitch !== ${JSON.stringify(pose)}`))
    return;
  await p.eval(`document.querySelector("[data-pose-switch]").click()`);
  await until(
    () =>
      p.eval(`document.querySelector("[data-pose-switch]")?.dataset.poseSwitch !== ${JSON.stringify(pose)} || null`),
    10000,
    `the phone ${pose}`,
  );
  await sleep(700);
  await barred(p);
}

/** A way of View's, by its row's id. */
export async function choose(p, way) {
  const at = await openView(p);
  await p.eval(`document.querySelector(${JSON.stringify(`${at} [data-item="${way}"]`)}).click()`);
  await sleep(300);
  await closeView(p);
}

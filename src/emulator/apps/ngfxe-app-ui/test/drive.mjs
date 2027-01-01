// SPDX-License-Identifier: MPL-2.0
// Driving the web app's page as a person does over the DevTools Protocol (tools/browser/cdp.mjs), shared by the web
// tier in Chrome (e2e.mjs) and the desktop tier in WebView2 (desktop-e2e.mjs): the page's state through its test hooks
// (`window.__ngfxe`), the mouse, the keys, the composited screen, and waits on the machine's own time where the machine
// must see something (a loaded host runs it late, so a wall-clock wait can be no machine time at all). `p` is a page as
// `openPage` (cdp.mjs) or the desktop's `attach` gives it: `send`, `eval`, `click`, `key`.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";

/** The page's state (`window.__ngfxe.state()`). */
export async function state(p) {
  return p.eval("window.__ngfxe ? window.__ngfxe.state() : null");
}

/** How long one read of `startFacts` waits for the page or a worker, ms: one that answers nothing is reported, and the
 *  failure is thrown all the same. */
const FACT_MS = 5000;

/** The files a page's start fetches, by name: the environment file and the core's (its adapter's, client's and worker's
 *  chunks, the machine's module and its glue), by the build's hashed names or the dev server's paths. */
const START_FILES = String.raw`/env\.json(\?|$)|ngfxe_web_|ngfxe-core|\/(wasm|client|worker|worker-lle)[-.]/`;

/** An expression for a scope's resource entries of `START_FILES`: each file's name, when it started and how long it
 *  took (ms since the scope's start), its HTTP status where the browser gives one, its bytes over the wire. */
const START_ENTRIES = `performance.getEntriesByType("resource")
  .filter((e) => new RegExp(${JSON.stringify(START_FILES)}).test(e.name))
  .map((e) => ({
    file: e.name.split("?")[0].split("/").pop(),
    at: Math.round(e.startTime),
    ms: Math.round(e.duration),
    status: e.responseStatus ?? null,
    bytes: e.transferSize ?? null,
  }))`;

/** `promise`, or what it was, after `ms` with no answer. */
function within(promise, ms, what) {
  return Promise.race([promise, sleep(ms).then(() => `no answer in ${String(ms)} ms (${what})`)]);
}

/** What a page that never started was showing and had fetched (a wait for Home that timed out): `#root`'s words (the
 *  starting view, or a start failure and its message), the resource entries of the environment file and the core's
 *  files in the page and each of its workers (an entry appears only once its response has ended), the service worker
 *  (its controller and registration states), and whether the test hooks were installed. Each read waits `FACT_MS` at
 *  most; only a failure reads it. */
export async function startFacts(p) {
  const page = await within(
    p.eval(`(async () => {
      const root = document.getElementById("root");
      const sw = navigator.serviceWorker;
      const reg = sw ? await sw.getRegistration().catch((e) => String(e)) : null;
      const worker = (w) => (w ? w.state : null);
      return {
        root: root ? root.innerText.replace(/\\s+/g, " ").trim().slice(0, 300) : null,
        files: ${START_ENTRIES},
        serviceWorker: sw
          ? {
              controller: sw.controller ? sw.controller.state : null,
              registration:
                typeof reg === "string"
                  ? reg
                  : reg
                    ? { active: worker(reg.active), waiting: worker(reg.waiting), installing: worker(reg.installing) }
                    : null,
            }
          : "none in this page",
        hooks: typeof window.__ngfxe !== "undefined",
      };
    })()`),
    FACT_MS,
    "the page",
  ).catch((e) => `not read: ${String(e)}`);
  // the page's workers (Chrome's driver lists them; Firefox's has none to ask)
  const workers = [];
  for (const w of typeof p.workers === "function" ? p.workers() : []) {
    const files = await within(p.evalIn(w.session, START_ENTRIES), FACT_MS, w.url).catch(
      (e) => `not read: ${String(e)}`,
    );
    workers.push({ worker: w.url.split("?")[0].split("/").pop(), type: w.type, files });
  }
  const read = typeof page === "object" && page !== null;
  const envAnswered = read && page.files.some((f) => f.file === "env.json");
  return {
    ...(read ? page : { page }),
    envJson: envAnswered ? "answered" : "no entry: not answered yet, or never asked",
    workers,
  };
}

/** A snapshot's restore in a phone's whole log (`log`: its folder's `session.log`) after its first `from` lines (its
 *  length when the load was asked): the driver's `restored <path> at step N` line, or null. The page's own log keeps
 *  only its last 40 lines (`state(p).log`), which a busy trace outruns between a load and the next look. */
export function restoredIn(log, from = 0) {
  return (
    log
      .split(/\r?\n/)
      .slice(from)
      .find((l) => /^restored\s+\S.* at step \d+/.test(l)) ?? null
  );
}

/** How long a wait on the machine lets everything stand still (machine time, an open phone, its session and state, the
 *  page's route and closing) before taking it for a hang, ms of the wall. A loaded host runs the machine late and
 *  slowly, never not at all for this long. */
export const STALL_MS = 120000;
/** The most wall time any one wait on the machine takes, however it moves: a hang guard far outside a loaded host's
 *  slowest run. */
export const MACHINE_WALL_MS = 1800000;

/** Waits until `f(state)` (awaited) gives something, as long as the machine moves: the wait counts the machine's own
 *  time, never the wall's alone, so what the phone must do takes as long as it needs however late a loaded host runs
 *  it. Gives up once the machine ran `guest` ms without it, once nothing moved for `stall` ms of the wall (`STALL_MS`),
 *  or after `wall` ms of the wall in all (`MACHINE_WALL_MS`). `f` may ignore the state (a screen compared, a download):
 *  it is read each round for the machine's progress all the same. */
export async function untilMachine(p, f, what, { guest = Infinity, stall = STALL_MS, wall = MACHINE_WALL_MS } = {}) {
  const t0 = Date.now();
  let mark = null;
  let movedAt = t0;
  // the machine's time when the wait began, in the session seen then (a new session counts from its own start)
  let start = null;
  let session = null;
  for (;;) {
    const s = await state(p).catch(() => null);
    const got = await f(s);
    if (got) return got;
    const open = s?.phone.open === true;
    const g = open ? (s.phone.guest_ms ?? 0) : null;
    const now = Date.now();
    const moving = JSON.stringify([g, open, s?.phone.session ?? null, s?.phone.state ?? null, s?.closing, s?.route]);
    if (moving !== mark) {
      mark = moving;
      movedAt = now;
    }
    if (open) {
      if (start === null || session !== s.phone.session || g < start) {
        start = g;
        session = s.phone.session;
      }
      if (g - start > guest) throw new Error(`${what}: not within ${guest} ms of the machine's time`);
    }
    if (now - movedAt > stall) {
      throw new Error(`${what}: nothing moved for ${stall / 1000} s (the machine's time ${g ?? "-"} ms)`);
    }
    if (now - t0 > wall) throw new Error(`${what}: not within ${wall / 1000} s`);
    await sleep(200);
  }
}

/** The frames a page draws during a wait on its drawing (`untilDrawn`) before the wait takes it for a hang: many times
 *  what any of its motions takes, however late a loaded host draws them. */
export const DRAWN_FRAMES = 60;

/** Waits until the page, its next frames drawn, says it is done: `expr` (a page expression) read after two of its
 *  frames, an object `{ done, … }` whose rest a failure reports. A loaded host draws a menu's fade or a sheet's slide
 *  late, so the wait counts the page's frames, not the wall's seconds alone: it gives up once the page drew `frames`
 *  frames (`DRAWN_FRAMES`) and `wall` ms went by, or after `backstop` ms of the wall however few it drew. Frames count
 *  only while the tab is in front (a hidden page draws none). `ms` is each frame's own wait. The failure gives the
 *  frames, the seconds, how many reads found the page hidden, and the last reading. Returns the reading. */
export async function untilDrawn(
  p,
  expr,
  what,
  { frames = DRAWN_FRAMES, wall = 5000, backstop = 60000, ms = 1000 } = {},
) {
  const t0 = Date.now();
  let drawn = 0;
  let reads = 0;
  let hidden = 0;
  for (;;) {
    const r = await p.eval(`new Promise((done) => {
      const read = (frames) => done({ frames, shown: document.visibilityState, at: (${expr}) });
      const none = setTimeout(() => read(0), ${ms});
      requestAnimationFrame(() => requestAnimationFrame(() => { clearTimeout(none); read(2); }));
    })`);
    if (r.at?.done) return r.at;
    reads++;
    // a page whose tab is not in front draws nothing of its own: none of its reads' frames counted
    if (r.shown === "hidden") hidden++;
    else drawn += r.frames;
    const took = Date.now() - t0;
    if ((drawn >= frames && took >= wall) || took >= backstop) {
      const said = { ...r.at };
      delete said.done;
      const away =
        hidden > 0
          ? `, the page hidden at ${String(hidden)} of ${String(reads)} reads (its tab not in front: it draws no frames)`
          : "";
      throw new Error(
        `timed out waiting for ${what}: ${drawn} frames drawn in ${(took / 1000).toFixed(1)} s${away}; ${JSON.stringify(said)}`,
      );
    }
    await sleep(100);
  }
}

/** The menus and sheets on the page (any `[role="menu"]`, a phone's View sheet), a page expression: each one's name,
 *  state and motion (`closed` with its fade done: one that never leaves; `open`: one never closed). */
const MENUS_SHOWN = `[...document.querySelectorAll('[role="menu"], [data-view-sheet]')].map((m) => ({
  name: m.getAttribute("aria-label") ?? (m.hasAttribute("data-view-sheet") ? "the View sheet" : ""),
  state: m.getAttribute("data-state"),
  motion: m.getAnimations().map((a) => (a.animationName ?? "a transition") + " " + a.playState),
}))`;

/** An element's centre, CSS pixels, by a selector and its text (the first whose text includes `text`), scrolled to the
 *  middle of its view first unless `scroll` is false. */
export async function centre(p, selector, text = "", scroll = true) {
  const r = await p.eval(`(() => {
    const el = [...document.querySelectorAll(${JSON.stringify(selector)})]
      .find((e) => e.textContent.includes(${JSON.stringify(text)}) || e.getAttribute("aria-label") === ${JSON.stringify(text)});
    if (!el) return null;
    if (${String(scroll)}) el.scrollIntoView({ block: "center" });
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2, w: b.width, h: b.height };
  })()`);
  if (!r) throw new Error(`no ${selector} "${text}" on the page`);
  return r;
}

/** An element's centre once the layout holds still (the same centre twice, 250 ms apart, within half a pixel) and the
 *  element is what is at that point (`elementFromPoint` it or inside it, or a slider's ground round it), so a press
 *  there lands on it; a row still being fitted can move a key after its first count. Scrolled to the middle at the first
 *  look, then only where something else is at its centre: in Firefox a target whose middle place is at half a pixel
 *  moves by one at every scroll. A slider's pointers are its ground's where the page's pointer is coarse: the input
 *  lets them through to the box it fills. */
export async function settledCentre(p, selector, text = "", ms = 10000) {
  let last = null;
  let hit = false;
  return until(
    async () => {
      const c = await centre(p, selector, text, !hit);
      hit = await p.eval(`(() => {
        const el = [...document.querySelectorAll(${JSON.stringify(selector)})]
          .find((e) => e.textContent.includes(${JSON.stringify(text)}) || e.getAttribute("aria-label") === ${JSON.stringify(text)});
        const at = document.elementFromPoint(${c.x}, ${c.y});
        return !!el && !!at && (el === at || el.contains(at) || !!at.closest('[data-slot="slider-ground"]')?.contains(el));
      })()`);
      const still = last !== null && Math.abs(last.x - c.x) <= 0.5 && Math.abs(last.y - c.y) <= 0.5;
      last = c;
      if (still && hit) return c;
      await sleep(250);
      return null;
    },
    ms,
    `${selector} settled under the pointer`,
  );
}

/** The element a press is for, a page expression: the first of `selector` whose words include `text` or whose
 *  accessible name is `text` (`centre`'s), or null. */
const byText = (selector, text) =>
  `([...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.textContent.includes(${JSON.stringify(text)}) || e.getAttribute("aria-label") === ${JSON.stringify(text)}) ?? null)`;

/** The element a press is for, a page expression: the first of `selector` for which `pred` (a page expression of `el`)
 *  holds (`clickWhere`'s), or null. */
const byPred = (selector, pred) =>
  `([...document.querySelectorAll(${JSON.stringify(selector)})].find((el) => ${pred}) ?? null)`;

/** How long a press is given to take before the page is looked at again, ms of the wall: a press shows within a few
 *  frames, but a loaded host draws them late (`untilDrawn`), so twice that. */
export const PRESS_TRY_MS = 10000;

/** How much longer a press that landed but has not taken is waited for, ms of the wall: the page changed, so it is
 *  never pressed again (a second Start could ask twice); what it brings may come slowly (a phone opening, an export's
 *  file). */
export const PRESS_LATE_MS = 60000;

/** The signs that a press landed (a page expression over its target `find`): the page's route and flow, its question
 *  (`dialog`), an open phone and its session, the open dialogs and menus, and the target's own state (its words,
 *  `aria-busy`, `disabled`, `aria-expanded`, `data-state`, or gone). Read before a press and again before it would be
 *  repeated: a difference means it landed. */
const landedSigns = (find) => `/* a press's signs */ JSON.stringify((() => {
  const s = window.__ngfxe ? window.__ngfxe.state() : null;
  const el = ${find};
  return {
    route: s ? s.route : null,
    flow: s ? s.flow : null,
    dialog: s ? s.dialog : null,
    phone: s && s.phone ? [s.phone.open, s.phone.session ?? null] : null,
    dialogs: document.querySelectorAll('[role="dialog"], [role="alertdialog"]').length,
    menus: [...document.querySelectorAll('[role="menu"]')].filter((m) => m.getAttribute("data-state") !== "closed").length,
    target: el ? [el.textContent.trim().slice(0, 60), el.getAttribute("aria-busy"), el.disabled === true, el.getAttribute("aria-expanded"), el.getAttribute("data-state")] : null,
  };
})())`;

/** What the page is where a press did not take (a page expression over `find`): its route and flow, what overlays it (a
 *  dialog, menu, toast, the pointer held), whether its tab is in front, the target's box, and what is at its centre. */
const pressFacts = (find) => `/* a press's facts */ (() => {
  const s = window.__ngfxe ? window.__ngfxe.state() : null;
  const el = ${find};
  const r = el ? el.getBoundingClientRect() : null;
  const at = r ? document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) : null;
  const words = (e) => (e.getAttribute("aria-label") || e.textContent || "").trim().replace(/\\s+/g, " ").slice(0, 60);
  const named = (e) => e.tagName.toLowerCase() + [...e.attributes].filter((a) => a.name.startsWith("data-")).map((a) => "[" + a.name + "]").join("") + " " + JSON.stringify(words(e));
  return {
    route: s ? s.route : null,
    flow: s ? s.flow : null,
    dialogs: [...document.querySelectorAll('[role="dialog"], [role="alertdialog"]')].map(words),
    menus: ${MENUS_SHOWN},
    toasts: [...document.querySelectorAll("[data-sonner-toast]")].map(words),
    pointer: document.body.style.pointerEvents || "auto",
    shown: document.visibilityState,
    target: r ? [r.left, r.top, r.width, r.height].map((v) => Math.round(v)) : null,
    at: at ? named(at) : null,
    on_target: !!el && !!at && el.contains(at),
  };
})()`;

/** The error the page shows now (`state(p)`'s): its notice (by number) or message line, `{ key, text }`, or null; a
 *  press's refusal is one shown after it (`pressAt`'s `refusal`). */
function errorSaid(s) {
  if (s?.notice?.error) return { key: `notice ${String(s.notice.id)}`, text: s.notice.text };
  if (s?.message?.error) return { key: `message ${s.message.text}`, text: s.message.text };
  return null;
}

/** `find`'s centre once the layout holds still (the same centre twice, 250 ms apart, within half a pixel) and the
 *  target is what is at that point (`settledCentre`, for any target). */
async function settledAt(p, find, what, ms) {
  let last = null;
  return until(
    async () => {
      const c = await p.eval(`/* a press's point */ (() => {
        const el = ${find};
        if (!el) return null;
        if (${String(last?.hit !== true)}) el.scrollIntoView({ block: "center" });
        const b = el.getBoundingClientRect();
        const x = b.left + b.width / 2;
        const y = b.top + b.height / 2;
        const at = document.elementFromPoint(x, y);
        return { x, y, hit: !!at && (el === at || el.contains(at)) };
      })()`);
      if (c === null) {
        last = null;
        return null;
      }
      const still = last !== null && Math.abs(last.x - c.x) <= 0.5 && Math.abs(last.y - c.y) <= 0.5;
      last = c;
      if (still && c.hit) return c;
      await sleep(250);
      return null;
    },
    ms,
    `${what} still and under the pointer`,
  );
}

/** What a press's `taken` reads now: a page expression's value, or a test of the app's state (`state(p)`). */
const takenBy = async (p, taken) => (typeof taken === "function" ? taken(await state(p)) : p.eval(taken));

/** What a press brought, read now: what `taken` reads (`takenBy`), as `{ got }`; or, with `refusal`, an error the page
 *  did not show before the press (`said`), as `{ refused }`; or null. */
async function broughtBy(p, taken, refusal, said) {
  const got = await takenBy(p, taken);
  if (got) return { got };
  if (!refusal) return null;
  const now = errorSaid(await state(p));
  return now !== null && now.key !== said?.key ? { refused: now.text } : null;
}

/** One press as a person makes it: the pointer moved off the toasts, the target pressed where it stands still and is
 *  what is at its centre (`at(ms)`: its point, or null within `tryMs`), then what it brought (`broughtBy`) waited for,
 *  `tryMs`; `signs` (a page expression, or null) and, with `refusal`, the page's error are read just before. Returns
 *  `{ got }`, `{ refused }`, or `{ pressed, before, said }` (not taken). `pressAt` and `toHome` are made of it. */
async function pressOnce(p, at, { taken, tryMs, what, signs = null, refusal = false }) {
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 0, y: 0 });
  const point = await at(tryMs).catch(() => null);
  if (point === null) return { pressed: false };
  const before = signs === null ? null : await p.eval(signs);
  const said = refusal ? errorSaid(await state(p)) : null;
  await p.click(point.x, point.y);
  const r = await until(() => broughtBy(p, taken, refusal, said), tryMs, what).catch(() => null);
  return r ?? { pressed: true, before, said };
}

/** A press as a person makes it, checked to have taken: one press (`pressOnce`) of the target (`find`, at `at`), its
 *  `taken` (a page expression, or a test of `state(p)`) waited for `tryMs` (`PRESS_TRY_MS`). Not taken, the page is
 *  looked at again: where a sign shows the press landed (`landedSigns`), it is never repeated (a second Start could ask
 *  twice) and `taken` is waited for `lateMs` more (`PRESS_LATE_MS`), noted in `driveNotes` when it comes; where none
 *  shows, the press was lost and is made again, three presses at most. A press never taken fails with the page's facts
 *  at each try (`pressFacts`). `refusal`: an error the page shows after the press (`errorSaid`) fails it at once in the
 *  page's words. `once`: a press never made twice (an image's export), its `taken` waited for `lateMs` more whatever
 *  the page shows. Returns what `taken` read. */
async function pressAt(
  p,
  find,
  at,
  what,
  { taken, tryMs = PRESS_TRY_MS, lateMs = PRESS_LATE_MS, tries = 3, refusal = false, once = false },
) {
  const refused = (r) =>
    new Error(`${what}: refused, in the page's words ${JSON.stringify(r.refused)} (pressed once, never again)`);
  const missed = [];
  for (let i = 0; i < tries; i++) {
    const r = await pressOnce(p, at, { taken, tryMs, what, signs: landedSigns(find), refusal });
    if (r.refused !== undefined) throw refused(r);
    if (r.got !== undefined) return r.got;
    if (!r.pressed) {
      missed.push({ pressed: false, page: await p.eval(pressFacts(find)) });
      continue;
    }
    const after = await p.eval(landedSigns(find));
    if (after !== r.before || once) {
      // it landed, or it is never pressed twice: what it brings is late, and it is never pressed again
      const t0 = Date.now();
      const late = await until(() => broughtBy(p, taken, refusal, r.said), lateMs, what).catch(() => null);
      if (late?.refused !== undefined) throw refused(late);
      if (late !== null) {
        driveNotes.push(`${what}: taken late, ${String(tryMs + Date.now() - t0)} ms after its press (pressed once)`);
        return late.got;
      }
      const facts = JSON.stringify(await p.eval(pressFacts(find)));
      const secs = String((tryMs + lateMs) / 1000);
      throw new Error(
        after !== r.before
          ? `${what}: the press landed (the page then ${after}, before it ${r.before}) but was not taken in ${secs} s; ` +
              `never pressed again: ${facts}`
          : `${what}: pressed once (never twice: \`once\`), the page showing no sign of it, and not taken in ${secs} s: ${facts}`,
      );
    }
    missed.push({ pressed: true, page: await p.eval(pressFacts(find)) });
  }
  const pressed = missed.filter((m) => m.pressed).length;
  throw new Error(
    `${what} never taken: ${String(pressed)} presses, none landed` +
      `${missed.length > pressed ? `, ${String(missed.length - pressed)} times never still and uncovered` : ""}: ` +
      JSON.stringify(missed),
  );
}

/** A phone card's *Start* taken, a test of the app's state (`pressTaken`'s `taken`): the phone opening, or the page's
 *  question about it (its kept state, the phone open in another tab). */
export const startTaken = (s) => s?.phone.open || s?.dialog != null || null;

/** A flash image's *Start* taken (`id`: its row's image), a page expression made before the press: the new-phone dialog
 *  open, the page's question (where the download would replace the person's own image), or the row's transfer changed
 *  (`images.transfers`, read now). A registry image not here downloads in the row first (its button showing a
 *  percentage, not busy), and the dialog opens at the download's end; a refused download ends with no dialog. */
export async function imageStartTaken(p, id) {
  const before = JSON.stringify((await state(p))?.images.transfers[id] ?? null);
  return `/* an image's Start taken */ (() => {
    if (document.querySelector("[data-new-phone]") || document.querySelector('[role="alertdialog"]')) return true;
    const s = window.__ngfxe ? window.__ngfxe.state() : null;
    const t = s ? s.images.transfers[${JSON.stringify(id)}] ?? null : null;
    return JSON.stringify(t) !== ${JSON.stringify(before)} || null;
  })()`;
}

/** A press on the first of `selector` whose words include `text` (or whose accessible name is `text`), made where it
 *  stands still and is what is at its centre, and checked to have taken (`taken`: `pressAt`'s). */
export function pressTaken(p, selector, text, { taken, what = `${selector} "${text}"`, ...opts }) {
  return pressAt(p, byText(selector, text), (ms) => settledCentre(p, selector, text, ms), what, { taken, ...opts });
}

/** A press on the first of `selector` for which `pred` holds (a page expression of `el`, `clickWhere`'s), made where it
 *  stands still and is what is at its centre, and checked to have taken (`pressAt`'s). */
export function pressWhere(p, selector, pred, what, { taken, ...opts }) {
  const find = byPred(selector, pred);
  return pressAt(p, find, (ms) => settledAt(p, find, what, ms), what, { taken, ...opts });
}

/** The stage and the window's status bar (a phone's status line on a phone's window), measured in the page (`shell`:
 *  the page's shell). The stage: how many things stand in its middle (the phone alone), any of the phone's status on it
 *  (none), what its corner holds (the install queue while open), keys outside the phone (none), meters left in the top
 *  bar (none), and the phone's box. The bar: its height, its items' words (`null` where this width drops one, empty
 *  where its sign stays; `*` for a lit indicator), how many are buttons (five) beside the gateway's sign, that sign's
 *  state (`relay`: `null` while the gateway answers or the phone does not use it), whether it is one line and whole,
 *  any sideways scroll (never), and the hint's width (1 where it is left to assistive technology). */
export function stageFacts(p) {
  return p.eval(`(() => {
    const area = document.querySelector("[data-stage-area]");
    const phone = document.querySelector("[data-phone-keys]");
    const ph = phone.getBoundingClientRect();
    const foot = document.querySelector("footer");
    const group = foot?.querySelector("[data-meters]") ?? null;
    // what an item shows: its text less what is not seen (a slot's widest, the words left to assistive technology)
    const shown = (el) => {
      const copy = el.cloneNode(true);
      for (const x of copy.querySelectorAll("[aria-hidden='true'], .sr-only")) x.remove();
      return copy.textContent.replace(/\\s+/g, " ").trim();
    };
    const text = (s) => { const el = group.querySelector(s); return el ? shown(el) : null; };
    // the network is a sign: what it says is its name
    const said = (el) => (el === null ? null : (el.getAttribute("aria-label") ?? ""));
    const bar = () => {
      const fb = foot.getBoundingClientRect();
      const gb = group.getBoundingClientRect();
      const boxes = [...group.querySelectorAll("button, [data-live]")].map((e) => e.getBoundingClientRect());
      return {
        height: Math.round(fb.height),
        dsp: text("[data-dsp]"),
        speed: text("[data-speed]"),
        net: said(group.querySelector("[data-net]")),
        live: text("[data-live]"),
        buttons: group.querySelectorAll("button:not([data-relay])").length,
        relay: group.querySelector("button[data-relay]")?.dataset.relay ?? null,
        one_line: boxes.every((b) => b.height > 0 && b.top >= fb.top - 0.5 && b.bottom <= fb.bottom + 0.5),
        whole: gb.left >= fb.left - 0.5 && gb.right <= fb.right + 0.5,
        sideways: document.documentElement.scrollWidth > innerWidth || foot.scrollWidth > foot.clientWidth + 1,
        hint: Math.round(foot.querySelector("[data-hint]")?.getBoundingClientRect().width ?? 0),
      };
    };
    return {
      shell: document.querySelector("[data-shell]")?.dataset.shell ?? null,
      things: [...phone.parentElement.children].filter((c) => !c.matches("[inert][aria-hidden='true']")).length,
      on_stage: area.querySelectorAll(
        "[data-status-panel], [data-panel-toggle], [data-dsp], [data-speed], [data-net], [data-live]",
      ).length,
      // what stands beside the phone: the install queue while it is open, and in the strip of notes that it waits for a
      // restart and what it wants of this device (the stage's controls are the bar's)
      corner: (() => {
        const c = area.querySelector("[data-stage-corner]");
        if (!c) return null;
        const cards = "[data-install-panel], [data-restart-bar], [data-media-ask], [data-compass-ask]";
        return area.querySelectorAll(cards).length;
      })(),
      size_control: !!document.querySelector("[data-status-bar-end] [data-size-control]"),
      keys: [...area.querySelectorAll("[data-key]")].filter((k) => !phone.contains(k)).length,
      in_top_bar: document.querySelectorAll("header [data-dsp], header [data-speed], header [data-net], header [data-live]").length,
      phone: [ph.left, ph.top, ph.width, ph.height].map((v) => Math.round(v * 100) / 100),
      scale: window.__ngfxe.state().phone?.scale ?? null,
      bar: group ? bar() : null,
    };
  })()`);
}

/** Whether the stage is the phone alone and the bar a status bar (`stageFacts`), as every journey with a phone expects:
 *  none of its status on the stage or in the top bar, the bar one line with its three buttons (32 px high, 40 in the
 *  comfortable density; a phone's status line its two, 44 px high), whole, nothing scrolling sideways. The gateway's
 *  sign may stand among them: a test's browser reaches no site, a person's may. */
export function stageAlone(f) {
  const line = f.shell === "phone";
  return (
    f.things === 1 &&
    f.on_stage === 0 &&
    f.keys === 0 &&
    f.in_top_bar === 0 &&
    f.bar !== null &&
    f.bar.buttons === (line ? 2 : 3) &&
    f.bar.one_line &&
    f.bar.whole &&
    !f.bar.sideways &&
    (line ? f.bar.height >= 44 && f.bar.height <= 48 : f.bar.height >= 28 && f.bar.height <= 40)
  );
}

/** A real mouse click (the browser's user activation: the audio context may start). */
export async function click(p, selector, text) {
  const { x, y } = await centre(p, selector, text);
  await p.click(x, y);
}

/** A step of the phone's size (`which`: "Larger" or "Smaller") from the bar's size control as it stands: its button, or
 *  the menu of its one button where the bar folds it; on a phone's window the View sheet's stepper. A step in an
 *  overlay is pressed where its item stands still, and done once the phone is a step larger or smaller (`untilDrawn`)
 *  and the menu has gone. */
export async function sizeStep(p, which) {
  const larger = which === "Larger";
  const { scale: before = null, size: was = null } = (await state(p))?.phone ?? {};
  // what the step brings: the phone's scale past the one it had, the way it was asked (and `also`); between a fit that
  // stands between two scales, drawn at the upper one, and that scale whole, another size at the same scale
  const stepped = (also) =>
    untilDrawn(
      p,
      `(() => {
        const scale = window.__ngfxe.state().phone?.scale ?? null;
        const menus = ${MENUS_SHOWN};
        const whole = scale === ${String(before)} && window.__ngfxe.state().phone.size !== ${JSON.stringify(was)};
        return { done: scale !== null && (scale ${larger ? ">" : "<"} ${String(before)} || whole) && (${also}), scale, before: ${String(before)}, menus };
      })()`,
      `the phone a step ${larger ? "larger" : "smaller"}`,
    );
  // a phone's window: the View sheet's stepper, its end (the sheet closed again)
  if (!(await p.eval(`!!document.querySelector("[data-size-control]")`))) {
    const at = await openView(p);
    const pressed = await settledCentre(p, `${at} [data-item="${larger ? "size-more" : "size-less"}"]`, "");
    await p.click(pressed.x, pressed.y);
    await stepped("true");
    await closeView(p);
    return;
  }
  const folded = await p.eval(`!!document.querySelector("[data-size-control] [data-size-compact]")`);
  if (!folded) {
    await click(p, `[data-size-control] [data-size-step="${larger ? "1" : "-1"}"]`, "");
    return;
  }
  await click(p, "[data-size-control] [data-size-compact]", "");
  await untilDrawn(
    p,
    `(() => { const menus = ${MENUS_SHOWN}; return { done: menus.length > 0, menus }; })()`,
    "the size control's menu",
  );
  const pressed = await settledCentre(p, '[role="menu"] [role="menuitem"]', which);
  await p.click(pressed.x, pressed.y);
  await stepped("menus.length === 0");
}

/** The phone's size, or its display's, brought back to Fit: by the bar's size control, on a phone's window by View's row.
 *  (Its shortcut is no way on a phone with a Ctrl key of its own.) */
export async function sizeFit(p) {
  const bar = await p.eval(`!!document.querySelector("[data-size-control]")`);
  const at = bar ? '[role="menu"]' : await openView(p);
  if (bar) await click(p, "[data-size-control] [data-size-words]", "");
  const item = await settledCentre(p, bar ? `${at} [role="menuitemradio"]` : `${at} [data-item="fit"]`, "Fit");
  await p.click(item.x, item.y);
  await stateWhen(p, (s) => s.phone?.size === "fit", 5000, "Fit");
  await closeView(p);
}

/** The control in the corner of a phone window's bars, that sends them away and brings them back: its middle. */
export async function barsCorner(p) {
  const reached = `(() => {
    for (const e of document.querySelectorAll("[data-bars-handle], [data-bar-toggle]")) {
      const r = e.getBoundingClientRect();
      const [x, y] = [r.left + r.width / 2, r.top + r.height / 2];
      if (e.contains(document.elementFromPoint(x, y))) return { x, y };
    }
    return null;
  })()`;
  return until(() => p.eval(reached), 5000, "the control in the bar's corner");
}

/** A key typed with the DevTools' keyboard: `code`, and what `key`, `text` and the Windows key code are. */
export async function key(p, k, down, modifiers = 0) {
  await p.key(k, down, { modifiers });
}

export const KEYS = {
  numpadMultiply: {
    code: "NumpadMultiply",
    key: "*",
    windowsVirtualKeyCode: 106,
    nativeVirtualKeyCode: 106,
    location: 3,
  },
  alt: { code: "AltLeft", key: "Alt", windowsVirtualKeyCode: 18, location: 1 },
  shift: { code: "ShiftLeft", key: "Shift", windowsVirtualKeyCode: 16, location: 1 },
  p: { code: "KeyP", key: "P", windowsVirtualKeyCode: 80 },
  t: { code: "KeyT", key: "T", windowsVirtualKeyCode: 84 },
  enter: { code: "Enter", key: "Enter", windowsVirtualKeyCode: 13 },
};

/** Alt+Shift+letter, as a person presses it. */
export async function altShift(p, letter) {
  await key(p, KEYS.alt, true, 1);
  await key(p, KEYS.shift, true, 9);
  await key(p, letter, true, 9);
  await key(p, letter, false, 9);
  await key(p, KEYS.shift, false, 1);
  await key(p, KEYS.alt, false);
}

/** A phone of the page's state (`phones`) that came in as a phone folder imported earlier: its memory its own, its
 *  source unknown (its panel's Source row). */
export function imported(ph) {
  return ph.memory && (ph.source ?? "").startsWith("unknown (imported");
}

/** The phone's key `name` down in the machine's view (`keys_down`, the keys' indices). */
export function isDown(s, name) {
  return s.phone.keys_down.includes(s.phone.names.indexOf(name));
}

/** How many quarters the phone lies turned to the right in the window, by itself or the page with it: 0, 1 or -1. A page
 *  expression. */
export const QUARTERS = `(() => {
  let n = 0;
  for (let e = document.querySelector("[data-phone-keys]"); e; e = e.parentElement) {
    const m = new DOMMatrix(getComputedStyle(e).transform);
    n += Math.round((Math.atan2(m.b, m.a) * 2) / Math.PI);
  }
  return n;
})()`;

/** The centre of phone key `name` as the scene lays it out (client pixels; the middle of the first box that places it
 *  off the displays, else of the first: a key may stand twice, on the case and as its word on a display) and its box's
 *  size: where a finger is aimed (the touch areas are the scene's, `model/skin/touch.ts`; the mouse's the keys' own
 *  elements), also where the phone, or the page with it, lies on its side in the window. Null where no view places it. */
export async function keyCentre(p, name) {
  return p.eval(`(() => {
    const sc = window.__ngfxe.scene();
    const k = window.__ngfxe.state().phone.names.indexOf(${JSON.stringify(name)});
    const found = [];
    for (const item of sc.scene.items) {
      for (const pl of item.places) {
        if (pl.key !== k) continue;
        const s = pl.shape;
        const b = s.rect ?? s.ellipse ?? (() => {
          const xs = s.polygon.map((q) => q[0]);
          const ys = s.polygon.map((q) => q[1]);
          const x = Math.min(...xs), y = Math.min(...ys);
          return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
        })();
        const [x, y] = [b.x + b.w / 2, b.y + b.h / 2];
        const word = item.screens.some(
          ({ box: d }) => x > d.x && x < d.x + d.w && y > d.y && y < d.y + d.h,
        );
        found.push({ x, y, w: b.w, h: b.h, word });
      }
    }
    const at = found.find((f) => !f.word) ?? found[0];
    if (at === undefined) return null;
    const { x, y, w, h } = at;
    // the scene is the phone's own, the pointer the window's
    const quarters = ${QUARTERS};
    const r = document.querySelector("[data-phone-keys]").getBoundingClientRect();
    if (quarters === 1) return { x: r.right - y, y: r.top + x, w: h, h: w };
    if (quarters === -1) return { x: r.left + y, y: r.bottom - x, w: h, h: w };
    return { x: sc.origin[0] + x, y: sc.origin[1] + y, w, h };
  })()`);
}

/** The phone's keys the pointers hold drawn pressed (`data-down` on the stage's keys), by name, sorted, space-joined. */
export function drawnDown(p) {
  return p.eval(
    `[...new Set([...document.querySelectorAll("[data-phone-keys] [data-key][data-down]")].map((e) => e.getAttribute("data-key")))].sort().join(" ")`,
  );
}

/** Whether the phone of the page's state reads one key at a time: a press lets go of the short one before it there (its
 *  face's `one_at_a_time`, as the generated cases of its board have it). */
export function oneAtATime(s) {
  const { product } = s.phones.find((ph) => ph.key === s.phone.key);
  const at = `../../../libs/app/ngfxe-core/src/generated/skin-cases/${product.toLowerCase()}.json`;
  const { faces } = JSON.parse(readFileSync(new URL(at, import.meta.url), "utf8"));
  if (faces.length === 0) throw new Error(`no generated face of the ${product}`);
  return faces.some((f) => f.face.one_at_a_time !== undefined);
}

/** The mouse on phone key `a` and then a finger on key `b` (the DevTools' mouse and touch, separate pointers): both down
 *  in `keys_down` and drawn pressed; the mouse's release lets go of `a` alone, the finger's lift of `b`. A phone that
 *  reads one key at a time lets go of `a` as `b` goes down (it stays drawn pressed, as its pointer still presses it),
 *  and the mouse's release changes nothing there. The machine runs on meanwhile. Returns what each step found. */
export async function mouseAndFinger(p, a, b) {
  const one = oneAtATime(await state(p));
  // the mouse at its key's own element, the finger where the scene lays its key out
  const ca = await settledCentre(p, `[data-phone-keys] [data-key="${a}"]`);
  const cb = await keyCentre(p, b);
  const downs = (s) => [a, b].filter((k) => isDown(s, k)).join(" ");
  const when = (want, what) =>
    until(
      async () => {
        const s = await state(p);
        return s && downs(s) === want ? true : null;
      },
      // no longer: a key held on meanwhile is a long press to the phone
      5000,
      what,
    ).catch(() => false);
  const mouse = (type, buttons) =>
    p.send("Input.dispatchMouseEvent", { type, x: ca.x, y: ca.y, button: "left", buttons, clickCount: 1 });
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: ca.x, y: ca.y });
  await mouse("mousePressed", 1);
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: cb.x, y: cb.y, id: 0 }] });
  const both = await when(one ? b : `${a} ${b}`, `${b} (a finger) down after ${a} (the mouse)`);
  const drawn = await drawnDown(p);
  await mouse("mouseReleased", 0);
  await sleep(300);
  const first = both && (await when(b, `${a} up with the mouse's button, ${b} still down`));
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  const second = await when("", `${b} up with the finger's lift`);
  const ok = both && first && second && drawn === [a, b].sort().join(" ");
  return { ok, one_at_a_time: one, both, drawn, first, second };
}

/** The menu's panel beside the stage folded where it stands open, and the phone still again; returns what opens it as it
 *  was. */
async function panelFolded(p) {
  const toggle = '[data-menu="rail"] [data-menu-toggle]';
  const open = () => p.eval(`!!document.querySelector('[data-menu="expanded"]')`);
  const there = await p.eval(`!!document.querySelector(${JSON.stringify(toggle)})`);
  if (!there || !(await open())) return () => null;
  const turn = async (want) => {
    await click(p, toggle, "");
    await until(async () => (await open()) === want || null, 5000, `the menu's panel ${want ? "open" : "folded"}`);
    await sleep(400);
    let was = null;
    const still = async () => {
      const now = await p.eval(`JSON.stringify(document.querySelector("[data-phone-keys]").getBoundingClientRect())`);
      const same = now === was;
      was = now;
      return same || null;
    };
    await until(still, 5000, "the phone still");
  };
  await turn(false);
  return () => turn(true);
}

/** A point `mm` millimetres (CSS's 96 an inch) outside phone key `name`'s box, on its side away from the phone's
 *  middle, pressed by the mouse and then by a finger (3 mm round): a finger's touch area reaches past the key's
 *  outline, the mouse's exact outline does not; returns what the machine got from each (`keys_down`). Where the point
 *  is out of the stage's view (the phone above its fit), the stage is scrolled to it first and back after; where it
 *  lies under the menu even so, the menu's panel is folded meanwhile. Nothing is pressed off the stage. The keyboard
 *  is the phone's after it. */
export async function mouseAndFingerBeside(p, name, mm = 2) {
  const point = () =>
    p.eval(`(() => {
    const sc = window.__ngfxe.scene();
    const k = window.__ngfxe.state().phone.names.indexOf(${JSON.stringify(name)});
    for (const item of sc.scene.items) {
      for (const pl of item.places) {
        if (pl.key !== k) continue;
        const s = pl.shape;
        const b = s.rect ?? s.ellipse ?? (() => {
          const xs = s.polygon.map((q) => q[0]);
          const ys = s.polygon.map((q) => q[1]);
          const x = Math.min(...xs), y = Math.min(...ys);
          return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
        })();
        const d = ${mm} * 96 / 25.4;
        const left = b.x + b.w / 2 < item.body.x + item.body.w / 2;
        return { x: sc.origin[0] + (left ? b.x - d : b.x + b.w + d), y: sc.origin[1] + b.y + b.h / 2 };
      }
    }
    return null;
  })()`);
  // the stage's scroll as it was, and the stage scrolled where the point is out of its view
  const intoView = async () =>
    p.eval(`(() => {
    const at = ${JSON.stringify(await point())};
    const el = document.querySelector("[data-phone-scroll]");
    if (!at || !el) return null;
    const r = el.getBoundingClientRect();
    const was = [el.scrollLeft, el.scrollTop];
    const inside = at.x >= r.left + 8 && at.x <= r.right - 8 && at.y >= r.top + 8 && at.y <= r.bottom - 8;
    if (inside) return null;
    el.scrollBy({ left: at.x - (r.left + r.width / 2), top: at.y - (r.top + r.height / 2), behavior: "instant" });
    return was;
  })()`);
  const onStage = (c) => p.eval(`!!document.elementFromPoint(${c.x}, ${c.y})?.closest("[data-phone-scroll]")`);
  const scrolled = await intoView();
  if (scrolled) await sleep(100);
  let at = await point();
  if (!at) return { ok: false, error: `no ${name} placed` };
  let unfold = () => null;
  if (!(await onStage(at))) {
    unfold = await panelFolded(p);
    if (await intoView()) await sleep(100);
    at = await point();
  }
  const back = async () => {
    await unfold();
    await p.eval(`(() => {
      const was = ${JSON.stringify(scrolled)};
      if (was) {
        const el = document.querySelector("[data-phone-scroll]");
        el?.scrollTo({ left: was[0], top: was[1], behavior: "instant" });
      }
      document.querySelector("[data-phone-keys]")?.focus({ preventScroll: true });
    })()`);
  };
  if (!(await onStage(at))) {
    await back();
    return { ok: false, error: `the point beside ${name} is not on the stage`, at };
  }
  const down = async () => {
    const s = await state(p);
    return s?.phone.keys_down ?? [];
  };
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  await p.send("Input.dispatchMouseEvent", {
    type: "mousePressed",
    x: at.x,
    y: at.y,
    button: "left",
    buttons: 1,
    clickCount: 1,
  });
  await sleep(600);
  const mouse = await down();
  await p.send("Input.dispatchMouseEvent", {
    type: "mouseReleased",
    x: at.x,
    y: at.y,
    button: "left",
    buttons: 0,
    clickCount: 1,
  });
  await p.send("Input.dispatchTouchEvent", {
    type: "touchStart",
    touchPoints: [{ x: at.x, y: at.y, radiusX: 11, radiusY: 11, id: 0 }],
  });
  const finger = await until(
    async () => {
      const s = await state(p);
      return s && isDown(s, name) ? true : null;
    },
    5000,
    `${name} down under a finger beside it`,
  ).catch(() => false);
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  const up = await until(async () => ((await down()).length === 0 ? true : null), 10000, `${name} up`).catch(
    () => false,
  );
  await back();
  return { ok: mouse.length === 0 && finger && up, at, mouse_keys_down: mouse, finger, up };
}

/** The screen as the browser shows it (a PNG of the LCD's box, the compositor's). */
export async function screen(p) {
  const r = await p.eval(`(() => {
    const b = document.querySelector("[data-lcd]").getBoundingClientRect();
    return { x: b.left, y: b.top, width: b.width, height: b.height, scale: 1 };
  })()`);
  const { data } = await p.send("Page.captureScreenshot", { format: "png", clip: r });
  return data;
}

/** The operator's settings notes each phone the scenes start shows on its first start (ngfxe-vnet's `ota_registered`,
 *  on the app's GPRS cell), by product, and the keys that save each: the 6610i's (RM-37) three (internet, Sync and MMS
 *  settings, OTA format), each Options, then Save, the second of its list; the 6220's (RH-20) and the 5140's (NPL-5)
 *  one (client provisioning), Options › Save; the 3220's (RH-37) one, Show, then Save in its details; the 6230's
 *  (RH-12) one, Options › Show, then Save in its details. */
export const SETTINGS_NOTE = {
  "RM-37": [
    ["lsk", "down", "lsk"],
    ["lsk", "down", "lsk"],
    ["lsk", "down", "lsk"],
  ],
  "RH-20": [["lsk", "down", "lsk"]],
  "NPL-5": [["lsk", "down", "select"]],
  "RH-37": [["select", "select"]],
  "RH-12": [["lsk", "select", "select"]],
};

/** The operator's settings notes a phone of `product` shows and their keys (`SETTINGS_NOTE`), given by each caller of
 *  e2e.mjs's `answerSettings`; a product the table lacks fails in words, never counted as no note. */
export function takesSettingsNote(product) {
  if (!Object.hasOwn(SETTINGS_NOTE, product)) {
    throw new Error(`${product}: whether it takes the operator's settings note is not known (takesSettingsNote)`);
  }
  return SETTINGS_NOTE[product];
}

/** The operator's settings messages in a phone's whole log (`log`: its folder's `session.log`), by the network's own
 *  lines: `sent`, how many it queued for the phone, each in short messages of its own; `taken`, how many of them the
 *  phone has whole. */
export function settingsIn(log) {
  const lines = log.split(/\r?\n/);
  const last = (l) => /^NET\s+settings delivered to the phone \(message (\d+) of (\d+)\)$/.exec(l);
  return {
    sent: lines.filter((l) => /^NET\s+settings for the phone from \S.* octets in \d+ message\(s\)$/.test(l)).length,
    taken: lines.map(last).filter((m) => m !== null && m[1] === m[2]).length,
  };
}

/** Waits until the phone has every settings message the operator sent it, and says how many: they are queued together
 *  as it first registers, and a note that comes while another is answered would take its keys. Read from the phone's
 *  whole log, as the page's own (`state(p).log`) keeps only its last 40 lines; a read that meets the log being written
 *  is made again. `guest`: the machine's time they may take. */
export async function settingsTaken(p, guest = 120000) {
  return untilMachine(
    p,
    async (s) => {
      if (!s?.phone.key) return null;
      const { sent, taken } = settingsIn(await sessionLog(p, s.phone.key).catch(() => ""));
      return sent > 0 && taken >= sent ? sent : null;
    },
    "the operator's settings on the phone",
    { guest },
  );
}

/** The least spread between a screen middle's darkest and lightest (luminance, 0 to 255) that has a shape
 *  (`middleShape`): a third of the dimmed idle screen's spread (2 to 102 with the light out; the darkest dimmed screen
 *  seen, a menu, 2 to 96; a blank screen at the start, 0). */
export const SHAPE_FLOOR = 32;

/** A screen's middle as a shape at any display light (`pic`: `pngPixels`'), the indicator columns at its sides left
 *  out, each pixel dark (1) or light (0) against the midpoint of the middle's darkest and lightest: the idle screen
 *  dimmed, lit again or with its signal bars moved is the same shape. Null where the middle spreads less than
 *  `SHAPE_FLOOR` (a blank, uniform or half-drawn screen). The indicators are the frame's first and last 12 columns; the
 *  band left out is 13 of 130 on each side, which covers them on the 128 x 128 frame and on the 130 x 130 glass round
 *  it, at any whole scale. */
export function middleShape({ w, h, px }) {
  const [x0, x1] = [Math.ceil((w * 13) / 130), Math.floor((w * 116) / 130)];
  const lum = new Float64Array(h * (x1 - x0));
  let i = 0;
  for (let y = 0; y < h; y++) {
    for (let x = x0; x < x1; x++, i++) {
      const at = (y * w + x) * 4;
      lum[i] = 0.299 * px[at] + 0.587 * px[at + 1] + 0.114 * px[at + 2];
    }
  }
  let lo = Infinity;
  let hi = -Infinity;
  for (const v of lum) {
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  if (!(hi - lo >= SHAPE_FLOOR)) return null;
  const mid = (lo + hi) / 2;
  return Uint8Array.from(lum, (v) => (v < mid ? 1 : 0));
}

/** Whether two screens (`pngPixels`') are of other shapes (`middleShape`): more than 5% of the middle's pixels apart (a
 *  note or a menu over the idle screen is 11% to 50%, an accessory icon under 1%). A screen without a shape is never
 *  taken for a change. */
export function otherShape(a, b) {
  const [s, t] = [middleShape(a), middleShape(b)];
  if (!s || !t) return false;
  if (s.length !== t.length) return true;
  let apart = 0;
  for (let i = 0; i < s.length; i++) apart += s[i] === t[i] ? 0 : 1;
  return apart > s.length * 0.05;
}

/** Two screens (`pngPixels`') the same shape (`middleShape`), whatever the display's light: every pixel of their
 *  middles dark or light alike — the idle screen greyed by its light going out, or lit again, the same as it was. A
 *  screen without a shape (under `SHAPE_FLOOR`) is neither the same as another nor changed from it: a wait for either
 *  keeps waiting. */
export function sameShape(a, b) {
  const [s, t] = [middleShape(a), middleShape(b)];
  return !!s && !!t && s.length === t.length && s.every((v, i) => v === t[i]);
}

/** The luminance's spread (its standard deviation, 0-255, to two places) of a picture's (`pngPixels`') pixels at
 *  `points`, each placed in the picture by `at` (its column and row); `null` when none of them is in the picture. */
export function spreadAt({ w, px }, points, at) {
  let n = 0;
  let s = 0;
  let s2 = 0;
  for (const point of points) {
    const [x, y] = at(point);
    const i = (y * w + x) * 4;
    if (px[i] === undefined) continue;
    const l = 0.2126 * px[i] + 0.7152 * px[i + 1] + 0.0722 * px[i + 2];
    n++;
    s += l;
    s2 += l * l;
  }
  if (n === 0) return null;
  const mean = s / n;
  return Math.round(Math.sqrt(Math.max(0, s2 / n - mean * mean)) * 100) / 100;
}

/** Two screens (`pngPixels`') whose shapes differ at all (`middleShape`), whatever the display's light: an accessory's
 *  icon come on the idle screen, a tuner's frequency moved. A screen without a shape is neither (`sameShape`). */
export function changedShape(a, b) {
  const [s, t] = [middleShape(a), middleShape(b)];
  return !!s && !!t && (s.length !== t.length || s.some((v, i) => v !== t[i]));
}

/** The sections a phone's sheet may keep under its ⋯ rather than as tabs, by the ⋯'s item. */
const UNDER_MORE = { keyboard: "Keyboard map", logs: "Logs", developer: "Developer" };

/** The bars brought where they are hidden, as a person has them: by their arrow. A phone held on its side has the whole
 *  of a phone's window on its side, where they begin hidden. */
export async function barBack(p) {
  const hidden = () => p.eval(`document.querySelector("[data-bar-corner]")?.hasAttribute("data-away") ?? false`);
  if (!(await hidden())) return;
  const { x, y } = await settledCentre(p, "[data-bar-toggle]");
  await p.click(x, y);
  await until(async () => !(await hidden()) || null, 5000, "the bar back");
  // slid into its place, where a press is for
  const still = `(() => {
    const bars = [...document.querySelectorAll("header, footer")];
    return document.getAnimations().every((a) => !bars.some((b) => a.effect?.target?.contains(b))) || null;
  })()`;
  await until(() => p.eval(still), 5000, "the bar in its place");
  // and the phone out of its way: a bar at the side comes where the drawn keys lie until they are laid out anew
  if (await p.eval(`document.querySelector("[data-stage-view]") !== null`)) await settledCentre(p, "[data-stage-view]");
}

/** The running phone's menu at its section `id` (`actions`, `files`, `config`, `keyboard`, `snapshots`, `status`, `logs`),
 *  as a person opens it: on the desktop its icon on the rail (the panel then shows it — over a narrower window in a
 *  sheet), the top bar's toggle first where the window has no rail; on a phone's window the controls' Menu (the
 *  menu's sheet), then its tab, or its item under the sheet's ⋯. Clicked again where a click did not open it. */
export async function menuSection(p, id) {
  const open = () =>
    p.eval(
      `!!document.querySelector('[data-menu="expanded"] [data-section-body="${id}"], [data-menu="sheet"] [data-section-body="${id}"]')`,
    );
  for (let i = 0; i < 4; i++) {
    if (await open()) return;
    await barBack(p);
    const shape = await p.eval(`(() => {
      if (document.querySelector('[data-menu="sheet"]')) return "sheet";
      if (document.querySelector('[data-menu-toggle="controls"]')) return "controls";
      if (document.querySelector('[data-menu="rail"]')) return "rail";
      return "bar";
    })()`);
    const tab = `[data-menu="sheet"] [role="tab"][data-section="${id}"]`;
    if (shape === "sheet" && UNDER_MORE[id] && !(await p.eval(`!!document.querySelector(${JSON.stringify(tab)})`))) {
      await click(p, "[data-sheet-more]", "");
      await click(p, '[role="menuitem"]', UNDER_MORE[id]);
    } else if (shape === "sheet") await click(p, tab, "");
    else if (shape === "controls") await click(p, '[data-menu-toggle="controls"]', "");
    else if (shape === "rail") await click(p, `[data-menu="rail"] [data-section="${id}"]`, "");
    else await click(p, '[data-menu-toggle="bar"]', "");
    await until(async () => ((await open()) ? true : null), 3000, `the menu's ${id} section`).catch(() => null);
  }
  if (!(await open())) throw new Error(`the menu's ${id} section did not open`);
}

/** The running phone started again from its snapshot `name`, a row of the Snapshots section shown: its Restore, then yes
 *  to the question. */
export async function restoreSnapshot(p, name) {
  await clickSettled(p, `[aria-label=${JSON.stringify(name)}] button`, "Restore");
  await clickSettled(p, "[data-restore-ask] button", "Restore");
}

/** Puts the menu away where it is a sheet over the page (from the left on a narrower window, the bottom on a phone's)
 *  by Escape, so the phone under it can be clicked; beside the stage it stays. */
export async function menuAway(p) {
  const sheet = () => p.eval(`!!document.querySelector('[role="dialog"] [data-menu="expanded"], [data-menu="sheet"]')`);
  if (!(await sheet())) return;
  const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
  await p.send("Input.dispatchKeyEvent", { type: "keyDown", ...esc });
  await p.send("Input.dispatchKeyEvent", { type: "keyUp", ...esc });
  await until(async () => ((await sheet()) ? null : true), 5000, "the menu's sheet closed");
}

/** The phone the test made or started last (its name on its card): `powerOn`'s, `stop`'s, `configure`'s by default. */
let current = null;

/** A new page: no phone made or started yet. */
export function forgetPhone() {
  current = null;
  started = null;
}

/** Clicks the first element of `selector` for which `pred` (a JavaScript expression of `el`, run in the page) holds. */
export async function clickWhere(p, selector, pred, what) {
  const r = await p.eval(`(() => {
    const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((el) => ${pred});
    if (!el) return null;
    el.scrollIntoView({ block: "center" });
    const b = el.getBoundingClientRect();
    return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
  })()`);
  if (!r) throw new Error(`no ${what} on the page`);
  await p.click(r.x, r.y);
}

/** The new phone's dialog open (what a firmware image's *Start* opens over the page: its name, then every setting). */
export async function newPhoneDialog(p, ms = 30000) {
  return until(() => p.eval(`!!document.querySelector("[data-new-phone]")`), ms, "the new phone's dialog");
}

/** Opens the configuration section holding the first element of `selector` where it is closed (a new phone's form opens
 *  with every section closed), by its heading as a person does; nothing where the element is in no section or it is
 *  open. */
export async function reveal(p, selector) {
  const closed = await p.eval(`(() => {
    const s = document.querySelector(${JSON.stringify(selector)})?.closest("[data-config-section]");
    return s && !s.hasAttribute("data-open") ? s.dataset.configSection : null;
  })()`);
  if (closed === null) return;
  const head = `[data-config-section="${closed}"] h3 button`;
  await clickSettled(p, head, "");
  await until(
    () => p.eval(`document.querySelector(${JSON.stringify(head)})?.getAttribute("aria-expanded") === "true" || null`),
    5000,
    `the section ${closed} open`,
  );
}

/** What a page is where its way back to Home did not take (`toHome`'s failure, a page expression): its route and flow,
 *  what overlays it (a dialog, menu or sheet, a toast, the pointer held), the header's way back's box, and what is
 *  at its centre. */
const HOME_FACTS = `/* Home's facts */ (() => {
  const s = window.__ngfxe ? window.__ngfxe.state() : null;
  const b = [...document.querySelectorAll("header button")]
    .find((e) => e.textContent.includes("All phones") || e.getAttribute("aria-label") === "All phones");
  const r = b ? b.getBoundingClientRect() : null;
  const at = r ? document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) : null;
  const words = (e) => (e.getAttribute("aria-label") || e.textContent || "").trim().replace(/\\s+/g, " ").slice(0, 60);
  const named = (e) => e.tagName.toLowerCase() + [...e.attributes].filter((a) => a.name.startsWith("data-")).map((a) => "[" + a.name + "]").join("") + " " + JSON.stringify(words(e));
  return {
    route: s ? s.route : null,
    flow: s ? s.flow : null,
    dialogs: [...document.querySelectorAll('[role="dialog"], [role="alertdialog"]')].map(words),
    menus: ${MENUS_SHOWN},
    toasts: [...document.querySelectorAll("[data-sonner-toast]")].map(words),
    pointer: document.body.style.pointerEvents || "auto",
    home: r ? [r.left, r.top, r.width, r.height].map((v) => Math.round(v)) : null,
    at: at ? named(at) : null,
    at_home: !!b && !!at && b.contains(at),
  };
})()`;

/** Home, as a person comes back to it: the model's page's Home (a new-phone dialog over it given up first), pressed
 *  where it stands still and is what is at its centre (`settledCentre`), after any toast over the bar or a leaving
 *  sheet, the pointer moved off the toasts. A press not taken within `tryMs` is repeated, three at most; one never
 *  taken fails with the page's facts at each press (`HOME_FACTS`). */
export async function toHome(p, { tryMs = 10000 } = {}) {
  const missed = [];
  for (let i = 0; i < 3; i++) {
    const s = await state(p);
    if (s.route === "home") break;
    if (s.flow?.configuring) {
      await click(p, "[data-new-phone] button", "Cancel");
      await stateWhen(p, (x) => !x.flow.configuring, 10000, "the new phone's dialog closed");
    }
    // the dialog gone from the page, and the page its pointer's again (a modal dialog holds it until it is unmounted)
    await until(
      () =>
        p.eval(`!document.querySelector("[data-new-phone]") && document.body.style.pointerEvents !== "none" || null`),
      10000,
      "the new phone's dialog gone",
    );
    // the scenes' one press (`pressOnce`): where the way back stands still and is what is at its centre, then
    // another page
    const r = await pressOnce(p, (ms) => settledCentre(p, "header button", "All phones", ms), {
      taken: (x) => (x && x.route !== s.route ? x : null),
      tryMs,
      what: "another page",
    });
    if (r.got === undefined) missed.push({ pressed: r.pressed, page: await p.eval(HOME_FACTS) });
  }
  const home = await stateWhen(p, (s) => s.route === "home", tryMs, "Home").catch(() => null);
  if (home !== null) return home;
  const pressed = missed.filter((m) => m.pressed).length;
  throw new Error(
    `Home never reached: ${String(pressed)} presses of the way back, none taken` +
      `${missed.length > pressed ? `, ${String(missed.length - pressed)} times never uncovered` : ""}: ` +
      JSON.stringify(missed),
  );
}

/** The model `product`'s page, from Home's gallery. */
export async function toModel(p, product) {
  const s = await state(p);
  if (s.route === "model" && s.flow.product === product) return s;
  await toHome(p);
  await until(
    () =>
      p.eval(
        `[...document.querySelectorAll("button[data-product]")].some((e) => e.dataset.product === ${JSON.stringify(product)})`,
      ),
    60000,
    `the model ${product} in Home's gallery`,
  );
  await pressWhere(
    p,
    "button[data-product]",
    `el.dataset.product === ${JSON.stringify(product)}`,
    `the model ${product}`,
    {
      taken: (s) => (s?.route === "model" && s.flow.product === product) || null,
    },
  );
  return stateWhen(p, (x) => x.route === "model" && x.flow.product === product, 10000, `the page of ${product}`);
}

/** The phone a flash image's Start or a new-phone dialog started (`startImage`, `create`): its name and session, which
 *  `powerOn` waits on rather than starting it again. */
let started = null;

/** The phone made after `before` (the phones' keys then), on its model's page and opened: its card and its session,
 *  kept for `powerOn`. */
async function madeAndOpened(p, before, ms = 60000) {
  const made = await until(
    async () => {
      const s = await state(p);
      const card = s?.route === "model" ? (s.phones.find((ph) => !before.includes(ph.key)) ?? null) : null;
      return card && s.phone.open && s.phone.key === card.key ? { card, session: s.phone.session } : null;
    },
    ms,
    "the new phone made, on its model's page, and opened",
  );
  current = made.card.name;
  started = { name: made.card.name, session: made.session };
  return made.card;
}

/** The new-phone dialog (open, from a flash image's *Start*): the name typed (else the dialog's), the operator network
 *  set (off unless asked: a registered phone shows the operator's settings note over its screen first, so only a test
 *  that reads the network asks for it), the DSP the scene was written on chosen (`dsp`: the page's by default, as a
 *  person who keeps it picks it; a new phone's own default is LLE; null: the dialog's), then its *Start*: the phone made
 *  and started, its card once its model's page lists it. */
export async function create(p, name = null, { network = false, dsp = "page" } = {}) {
  await newPhoneDialog(p);
  if (name !== null) await typeInto(p, "new_phone_name", name);
  await setOption(p, "network", network);
  await chooseDsp(p, dsp === "page" ? (await state(p)).dsp : dsp);
  const before = (await state(p)).phones.map((ph) => ph.key);
  await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
  return madeAndOpened(p, before);
}

/** A flash image's *Start* on its model's page (`id`: its row's `data-image`), then the dialog's *Start*: a phone with
 *  the defaults and its name, made and started (a registry image not here downloads in its row first, `ms` at most),
 *  its card once its model's page lists it. */
export async function startImage(p, id, ms = 60000) {
  const before = (await state(p)).phones.map((ph) => ph.key);
  await pressWhere(
    p,
    "li[data-image] button[data-start-new]",
    `el.closest("li").dataset.image === ${JSON.stringify(id)}`,
    `${id}'s Start`,
    { taken: await imageStartTaken(p, id), lateMs: ms },
  );
  await newPhoneDialog(p, ms);
  await clickSettled(p, "[data-new-phone] button[type=submit]", "Start");
  return madeAndOpened(p, before, ms);
}

/** The new-phone dialog's DSP set to `dsp` where its build offers it (nothing where `dsp` is null or not offered). */
async function chooseDsp(p, dsp) {
  if (dsp !== "hle" && dsp !== "lle") return;
  const sel = `[data-new-phone] [role="radio"][value="${dsp}"]`;
  if (!(await p.eval(`!!document.querySelector('${sel}')`))) return;
  await reveal(p, sel);
  const chosen = `document.querySelector('${sel}')?.getAttribute("aria-checked") === "true"`;
  if (!(await p.eval(chosen))) await click(p, sel, "");
  await until(() => p.eval(`${chosen} || null`), 10000, `DSP › ${dsp.toUpperCase()} chosen`);
}

/** How long a phone just made has to be listed with its memory card, ms (put in before the page said it was made). */
const CARD_LISTED_MS = 5000;

/** A flash image kept here made into a phone, not started, for a scene whose subject is not making it
 *  (`window.__ngfxe.make`; the scenes that test making press the page's buttons: `create`): its card on its model's
 *  page. Its DSP is the page's, as the scenes were written (a new phone's own default is LLE). Made once the module
 *  that runs it has listed the image, as the page's own buttons wait for it: before that the page knows of no memory
 *  card's slot and makes the phone without a card. A phone whose model has a slot and that shows no card in it fails,
 *  saying so. */
export async function makePhone(p, image, name = null) {
  await toModel(p, image.product);
  const slotOf = (s) => s.firmwareImages.find((i) => i.key === image.key)?.card_slot;
  const ready = await stateWhen(
    p,
    (s) => !s.dspBusy && slotOf(s) !== null,
    120000,
    `the ${image.model}'s flash image (${image.key}) listed by the module that runs it`,
  );
  const before = ready.phones.map((ph) => ph.key);
  const key = await p.eval(
    `window.__ngfxe.make(${JSON.stringify(image.key)}, ${JSON.stringify(name ?? "")}, window.__ngfxe.state().dsp)`,
  );
  if (key === null) throw new Error(`no phone made of ${image.key}: ${(await state(p)).flow.error}`);
  const made = await until(
    async () => {
      const s = await state(p);
      return s?.route === "model" ? (s.phones.find((ph) => ph.key === key && !before.includes(ph.key)) ?? null) : null;
    },
    60000,
    "the new phone on its model's page",
  );
  current = made.name;
  if (slotOf(ready) !== true) return made;
  let seen = null;
  const withCard = await until(
    async () => {
      seen = await state(p);
      return seen?.phones.find((ph) => ph.key === key && ph.card_slot?.card) ?? null;
    },
    CARD_LISTED_MS,
    "its memory card",
  ).catch(() => null);
  if (withCard === null) {
    const notices = (seen?.diag?.notices ?? []).slice(-4).map((n) => n.text);
    throw new Error(
      `${made.name} was made without a memory card: the ${image.model} has a slot, and a new phone comes with a card in it (the page's last notices: ${JSON.stringify(notices)})`,
    );
  }
  return withCard;
}

/** A phone to start: the page's first that can, else one made from its first runnable flash image (the mock core has
 *  none yet). */
export async function ensurePhone(p) {
  const s = await state(p);
  const card = s.phones.find((ph) => ph.why === null);
  if (card) {
    current = card.name;
    return card;
  }
  const image = s.firmwareImages.find((i) => i.why === null);
  if (!image) throw new Error("no flash image that runs on this page");
  return makePhone(p, image);
}

/** Starts phone `name` (the current one, else the page's first) with its card's Start and waits until this session runs
 *  past `atLeast` steps, however long the machine takes (`untilMachine`). A kept phone with no record of the machine
 *  that wrote it (an imported phone folder) is asked about first: kept. */
export async function powerOn(p, atLeast = 1, name = current) {
  const phone = name ?? (await ensurePhone(p)).name;
  current = phone;
  // the phone a firmware image's Start or a new phone's dialog started: its session, still open — no Start again
  const now = await state(p);
  const opened = started?.name === phone && now?.phone.open && now.phone.session === started.session ? started : null;
  started = null;
  if (opened !== null) {
    return untilMachine(
      p,
      (s) => {
        if (s?.phone.open && s.phone.state.startsWith("failed")) {
          throw new Error(`the phone failed: ${s.phone.state}\n${s.log.join("\n")}`);
        }
        return s?.phone.open &&
          s.phone.session === opened.session &&
          s.phone.state === "running" &&
          s.phone.steps >= atLeast
          ? s
          : null;
      },
      `the phone past step ${atLeast}`,
    );
  }
  await showPhone(p, phone);
  // the session before (none when no phone runs): the wait below is on the new one's steps, never a last one's
  const before = (await state(p))?.phone.session ?? null;
  // no Start takes a press while a module loads (a phone brought in may need another than the page runs)
  const start = byText("button", `Start ${phone}`);
  await until(() => p.eval(`${start}?.disabled !== true || null`), 60000, `${phone}'s Start to be pressed`);
  // pressed where it stands still and is what is at its centre (Home's cards move while its skins come in), taken
  await pressTaken(p, "button", `Start ${phone}`, { what: `${phone}'s Start`, taken: startTaken, refusal: true });
  const asked = await until(
    async () => {
      const s = await state(p);
      if (s?.dialog === "kept") return "asked";
      return s?.phone.open ? "opening" : null;
    },
    60000,
    "the phone opening, or the question about its kept state",
  );
  if (asked === "asked") await clickSettled(p, '[role="alertdialog"] button', "Keep it and start");
  return untilMachine(
    p,
    (s) => {
      if (s?.phone.open && s.phone.state.startsWith("failed")) {
        throw new Error(`the phone failed: ${s.phone.state}\n${s.log.join("\n")}`);
      }
      return s?.phone.open && s.phone.session !== before && s.phone.state === "running" && s.phone.steps >= atLeast
        ? s
        : null;
    },
    `the phone past step ${atLeast}`,
  );
}

/** Stop's choices (each a row of the dialog, a button named by its title), by the answers the trials give. */
export const STOP_CHOICES = {
  Stop: "now",
  "Stop now": "now",
  "Switch off and stop": "off",
  "Save snapshot and stop": "snapshot",
  "Stop and delete this phone instance": "delete",
};

/** Stop's dialog as it stands: its choices in order (each one's name, title, the line saying what is kept, whether it
 *  is the default or the one that keeps nothing, and its row's place), which has the keyboard's focus, and whether
 *  anything scrolls sideways, and what it says of a snapshot not saved and of a phone that isn't being saved; null while
 *  there is none. */
export function stopDialog(p) {
  return p.eval(`(() => {
    const d = document.querySelector("[data-stop-dialog]");
    if (!d) return null;
    const rows = [...d.querySelectorAll("[data-stop-choice]")].map((b) => {
      const r = b.getBoundingClientRect();
      return {
        choice: b.dataset.stopChoice,
        title: document.getElementById(b.getAttribute("aria-labelledby"))?.textContent ?? "",
        words: document.getElementById(b.getAttribute("aria-describedby"))?.textContent ?? "",
        recommended: "default" in b.dataset,
        destructive: !!b.closest('[aria-label="Stop and keep nothing"]'),
        disabled: b.disabled,
        top: Math.round(r.top),
        left: Math.round(r.left),
        width: Math.round(r.width),
      };
    });
    return {
      title: d.querySelector('[data-slot="alert-dialog-title"]')?.textContent ?? "",
      rows,
      focus: document.activeElement?.dataset?.stopChoice ?? (document.activeElement?.textContent ?? "").trim(),
      sideways: d.scrollWidth > d.clientWidth + 1,
      problem: d.querySelector("[data-stop-problem]")?.textContent ?? null,
      unsaved: d.querySelector("[data-stop-unsaved]")?.textContent ?? null,
    };
  })()`);
}

/** Whether Stop's dialog (`stopDialog`'s) is laid out for a running instance with memory and a power key, each check by
 *  name: its title; four choices in order, each saying what is kept; the recommended one first, alone marked and
 *  focused; the one that keeps nothing last and apart, never the default; the rows stacked; nothing scrolling sideways.
 */
export function stopJudged(d) {
  const rows = d?.rows ?? [];
  const safe = rows.filter((r) => !r.destructive);
  const gone = rows.filter((r) => r.destructive);
  const says = (choice, re) => re.test(rows.find((r) => r.choice === choice)?.words ?? "");
  return {
    title: d?.title === "Stop this phone?",
    four_choices:
      rows.map((r) => r.title).join("|") ===
      "Switch off and stop|Stop now|Save snapshot and stop|Stop and delete this phone instance",
    each_says_what_is_kept:
      says("off", /^Shuts down first; everything saved is kept\.$/) &&
      says("now", /^What it saved stays; anything open is lost\.$/) &&
      says("snapshot", /^Saves this moment, then stops\.$/) &&
      says("delete", /^Deletes it and everything in it; can't be undone\. Its flash image stays\.$/),
    recommended_first_and_focused:
      rows[0]?.recommended === true && rows.filter((r) => r.recommended).length === 1 && d?.focus === rows[0]?.choice,
    destructive_last_and_apart:
      gone.length === 1 &&
      gone[0].choice === "delete" &&
      rows[rows.length - 1] === gone[0] &&
      !gone[0].recommended &&
      safe.every((r) => r.top < gone[0].top),
    stacked: rows.every((r, i) => i === 0 || (r.top > rows[i - 1].top && r.left === rows[0].left)),
    nothing_sideways: d?.sideways === false,
  };
}

/** A model page's flash image lists: the registry's rows (each id, its state `download`, `here`, `update`, `replace` or
 *  `kept`, the key of the image here it stands for, its buttons' words), the person's own image files' rows by key, and
 *  the two headings. */
export function imageLists(p) {
  return p.eval(`(() => {
    const panel = document.querySelector('[data-view-panel="image"]');
    if (!panel) return null;
    // a button by its words, an icon button by its name's first word (Export, Remove, Delete, Cancel)
    const words = (b) => b.textContent.trim() || (b.getAttribute("aria-label") ?? "").split(" ")[0];
    return {
      heads: [...panel.querySelectorAll("h3")].map((h) => h.textContent),
      ready: [...panel.querySelectorAll('li[data-kind="premade"]')].map((li) => ({
        id: li.dataset.image,
        state: li.dataset.ready,
        key: li.dataset.key ?? null,
        buttons: [...li.querySelectorAll("button")].map(words),
      })),
      built: [...panel.querySelectorAll('li[data-kind="built"]')].map((li) => li.dataset.key ?? li.dataset.image),
      own: [...panel.querySelectorAll('li[data-kind="imported"]')].map((li) => li.dataset.key ?? li.dataset.image),
    };
  })()`);
}

/** A registry image fetched as a person fetches one: its row's *Start* (downloaded in the row, then the new-phone
 *  dialog opens). */
export async function askImage(p, id) {
  await pressWhere(
    p,
    "li[data-image] button[data-start-new]",
    `el.closest("li").dataset.image === ${JSON.stringify(id)}`,
    `${id}'s Start`,
    { taken: await imageStartTaken(p, id) },
  );
}

/** The new phone's dialog, once it opens (within `ms`), given up — nothing made —: whether it opened. */
export async function closeDialog(p, ms = 20000) {
  const open = await until(
    () => p.eval(`!!document.querySelector("[data-new-phone]") || null`),
    ms,
    "the dialog",
  ).catch(() => null);
  if (!open) return false;
  await click(p, "[data-new-phone] button", "Cancel");
  await until(
    () => p.eval(`!document.querySelector("[data-new-phone]") && document.body.style.pointerEvents !== "none" || null`),
    10000,
    "the new phone's dialog gone",
  );
  return true;
}

/** An image of the registry got (`askImage`), its download's end awaited and the dialog it opens given up: the end. */
export async function getImage(p, id, what = `${id}'s download`) {
  await askImage(p, id);
  const r = await transferEnd(p, id, what);
  if (r.end.kind === "done") await closeDialog(p);
  return r;
}

/** Whether a registry image here (`id`: its index row's, `key`: its image's) is listed once, in its registry row with
 *  its buttons, and not among the imported ones. */
export function listedOnce(lists, id, key) {
  const rows = (lists?.ready ?? []).filter((r) => r.id === id || r.key === key);
  return (
    rows.length === 1 &&
    rows[0].state === "here" &&
    rows[0].key === key &&
    rows[0].buttons.includes("Start") &&
    // its file exported by Export flash image (an icon button: its name's first word)
    rows[0].buttons.includes("Export") &&
    rows[0].buttons.includes("Remove") &&
    !(lists?.own ?? []).includes(key)
  );
}

/** Answers Stop's dialog (every Stop asks): `answer` ("Stop", "Switch off and stop", "Save snapshot and stop", "Stop
 *  and delete this phone instance", or "Cancel": done once the dialog is gone, as its fade takes the clicks meant for
 *  the page), its row clicked once the dialog stands still (the row that keeps nothing takes no click in the dialog's
 *  first moments). */
export async function answerStop(p, answer = "Stop") {
  await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
  if (answer === "Cancel") {
    await clickSettled(p, '[data-stop-dialog] [data-slot="alert-dialog-footer"] button', "Cancel");
    await until(
      () =>
        p.eval(`!document.querySelector("[data-stop-dialog]") && document.body.style.pointerEvents !== "none" || null`),
      10000,
      "Stop's dialog gone",
    );
    return;
  }
  const choice = STOP_CHOICES[answer];
  if (!choice) throw new Error(`Stop's dialog has no answer "${answer}"`);
  if (choice === "delete") await sleep(700);
  await clickSettled(p, `[data-stop-dialog] [data-stop-choice="${choice}"]`, "");
}

/** Clicks Stop until its dialog asks (or the phone is stopping: a failed one stops at once): the way Home, which asks
 *  as Stop asks, the top bar's on the desktop, the menu sheet's on a phone's window (opened first), clicked again where
 *  a click did nothing (the first click on a narrow window closes the menu's sheet). */
export async function askStop(p) {
  // the menu's sheet out of the way first where it is open (a narrow window): it comes from the left over Stop, and a
  // person closes it to reach the button
  await menuAway(p);
  for (let i = 0; i < 3; i++) {
    // a phone's window: the way Home is the menu's sheet's
    const phoneWindow = await p.eval(`!!document.querySelector('[data-menu-toggle="controls"]')`);
    if (phoneWindow && !(await p.eval(`!!document.querySelector('[data-menu="sheet"]')`))) {
      await click(p, '[data-menu-toggle="controls"]', "");
      await until(() => p.eval(`!!document.querySelector('[data-menu="sheet"]') || null`), 5000, "the menu's sheet");
    }
    if (phoneWindow) await clickSettled(p, '[data-menu="sheet"] [data-way-home]', "All phones");
    else await clickSettled(p, "[data-top-bar] [data-way-home]", "All phones");
    const stopping = await until(
      async () => {
        const s = await state(p);
        // stopped, stopping, or Stop's dialog
        const asked = await p.eval(`!!document.querySelector("[data-stop-dialog]")`);
        return s && (!s.phone.open || s.closing || asked) ? true : null;
      },
      5000,
      "the phone stopping",
    ).catch(() => false);
    if (stopping) break;
  }
}

/** Stops the running phone (its memory kept) and returns to Home, whichever page it was started from: the top bar's
 *  Home (or a phone's window's Stop), then Stop's dialog's `answer`. */
export async function stop(p, answer = "Stop") {
  await askStop(p);
  if (await p.eval(`!!document.querySelector("[data-stop-dialog]")`)) await answerStop(p, answer);
  return until(
    async () => {
      const s = await state(p);
      return s && !s.phone.open && s.route === "home" ? s : null;
    },
    30000,
    "Home again",
  );
}

/** A list and a list's item by their role, whichever markup gives it: the role named, or the element whose role it is
 *  (`ul`, `ol`; `li`). */
export const LIST = ':is([role="list"], ul, ol)';
export const LIST_ITEM = ':is([role="listitem"], li)';

/** The instance `name`'s row on Home, a selector: the list's item of that name. */
export const phoneRow = (name) => `${LIST_ITEM}[aria-label="${name}"]`;

/** The instance `name`'s row on Home's *Saved*, all of them shown where it is not among the first. */
export async function showPhone(p, name) {
  const shown = () => p.eval(`!!document.querySelector(${JSON.stringify(phoneRow(name))})`);
  if (await shown()) return;
  await until(async () => (await state(p)).phones.find((ph) => ph.name === name) ?? null, 30000, `${name} listed`);
  if ((await state(p)).route !== "home") await toHome(p);
  if (await until(shown, 3000, `${name} among the phone instances`).catch(() => false)) return;
  if (await p.eval(`[...document.querySelectorAll("button")].some((b) => b.textContent.startsWith("Show all ("))`)) {
    await pressTaken(p, "button", "Show all (", {
      what: "Home's Show all",
      taken: `!!document.querySelector(${JSON.stringify(phoneRow(name))}) || null`,
    });
  }
  await until(shown, 10000, `${name} among all the phone instances`);
}

/** Waits until the button `label` (its words or accessible name) is what a click at its centre reaches, giving a toast
 *  over it its few seconds as a person would. The pointer is moved off the toasts first: sonner holds its toasts while
 *  the pointer rests on them, and toasts held so can cover a card's button for good. Gives up after 15 s; the click
 *  then reports. */
export async function uncovered(p, label, what) {
  const l = JSON.stringify(label);
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 0, y: 0 });
  await until(
    () =>
      p.eval(`(() => {
        const b = [...document.querySelectorAll("button")].find((e) => e.textContent.includes(${l}) || e.getAttribute("aria-label") === ${l});
        if (!b) return true;
        b.scrollIntoView({ block: "center" });
        const r = b.getBoundingClientRect();
        return b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)) ? true : null;
      })()`),
    15000,
    `${what} uncovered`,
  ).catch(() => null);
}

/** The menus open on the page and their items, a page expression: each menu's name, state and motion (`MENUS_SHOWN`),
 *  and every menu item's words. */
const MENU_ITEMS = `{ menus: ${MENUS_SHOWN}, items: [...document.querySelectorAll('[role="menu"] [role="menuitem"]')].map((e) => e.textContent.trim().slice(0, 40)) }`;

/** What the drivers did that no check asks of them but a reader of a run should know (a menu opened again after the
 *  window lost focus, `phoneMenu`), a line each; a scene's result takes and empties them (`desktop-e2e.mjs`). */
export const driveNotes = [];

/** A card's menu after its item was pressed (`phoneMenu`), from what the page saw (`seen`: whether the item took the
 *  press, the window's blurs since its button was pressed) and how many times it was reopened (`reopened`): `done`, the
 *  item chosen; `reopen`, the menu closed by the window losing focus, so opened and pressed once more; `blurred`,
 *  closed so a second time; `closed`, closed without its item or a blur, nothing to retry. */
export function afterPress(seen, reopened) {
  if (seen.chosen) return "done";
  if (seen.blurs.length === 0) return "closed";
  return reopened === 0 ? "reopen" : "blurred";
}

/** The window's blurs since a card's menu button was pressed (ms after), counted from before the press (a blur that
 *  closes the menu comes a few tens of ms after it opens), read after the item's press (`window.__menuSeen`). Only the
 *  window's own blur counts: an element's (the open menu taking the focus) is no loss of the window's focus. */
const MENU_BLURS = `(() => {
  window.__menuSeen = { blurs: [], chosen: false, at: performance.now() };
  if (!window.__menuBlurs) {
    window.__menuBlurs = true;
    window.addEventListener("blur", (e) => {
      if (e.target === window) window.__menuSeen?.blurs.push(Math.round(performance.now() - window.__menuSeen.at));
    });
  }
  return true;
})()`;

/** Whether the open menu's item `item` takes the press: its pointer release or click, marked in `window.__menuSeen`. */
const itemWatch = (item) => `(() => {
  const s = window.__menuSeen;
  const el = [...document.querySelectorAll('[role="menu"] [role="menuitem"]')].find((e) => e.textContent.includes(${JSON.stringify(item)}));
  for (const type of ["pointerup", "click"]) el?.addEventListener(type, () => { s.chosen = true; }, { once: true, capture: true });
  return !!el;
})()`;

/** What took the window's focus as the desktop's host last saw it (its answer's `focus`: the foreground program and its
 *  window's title): "<program> (<title>)", else "another window" (the web's browser, or no record). */
export function lostTo(host) {
  const lost = host?.focus?.at(-1) ?? null;
  return lost ? `${lost.program} (${lost.title})` : "another window";
}

/** Chooses a phone card's menu item (Configure…, Snapshots…, Export phone, …). It waits for any open menu to close
 *  (`untilDrawn`), presses the card's menu button where it stands still (`settledCentre`; up to three presses if the
 *  menu does not open), then the item, and returns once the menu has closed and the caller's `done` expression, if
 *  given, holds. A menu closed by a window blur (Radix closes on blur) is reopened once and noted in `driveNotes` with
 *  what took the focus (`lostTo`). A second blur, or a close without the item and without a blur, fails. A failure
 *  lists the open menus and items, how long the menu was open, and the blurs. */
export async function phoneMenu(p, name, item, { done = null } = {}) {
  await showPhone(p, name);
  const none = (what) =>
    untilDrawn(p, `(() => { const m = ${MENU_ITEMS}; return { done: m.menus.length === 0, ...m }; })()`, what);
  const withItem = `(() => {
    const m = ${MENU_ITEMS};
    return { done: m.menus.some((x) => x.state !== "closed") && m.items.some((t) => t.includes(${JSON.stringify(item)})), ...m };
  })()`;
  let openedAt = null;
  const said = async (e, seen = null) => {
    const m = await p.eval(`(${MENU_ITEMS})`).catch(() => null);
    const open = openedAt === null ? "-" : `${((Date.now() - openedAt) / 1000).toFixed(1)} s`;
    const blurs = seen ? `; the window's blurs after its button was pressed, ms: ${JSON.stringify(seen.blurs)}` : "";
    return new Error(`${String(e.message ?? e)} (the card's menu open ${open}${blurs}; ${JSON.stringify(m)})`);
  };
  for (let reopened = 0; ; reopened++) {
    await none("no menu open");
    openedAt = null;
    for (let i = 0; i < 3 && openedAt === null; i++) {
      await uncovered(p, `Actions for ${name}`, "the card's menu button");
      const button = await settledCentre(p, "button", `Actions for ${name}`);
      await p.eval(MENU_BLURS);
      await p.click(button.x, button.y);
      const open = await untilDrawn(p, withItem, `the card's menu with ${item}`, { wall: 3000 }).catch((e) => {
        if (i === 2) throw e;
        return null;
      });
      if (open) openedAt = Date.now();
    }
    await p.eval(itemWatch(item));
    // the item where it stands still, pressed; the menu then gone — a blur may have taken it first (the item gone)
    const at = await settledCentre(p, '[role="menu"] [role="menuitem"]', item).catch(() => null);
    if (at) await p.click(at.x, at.y);
    await none(`the card's menu gone, ${item} chosen`).catch(async (e) => {
      throw await said(e, await p.eval("window.__menuSeen").catch(() => null));
    });
    const seen = await p.eval("window.__menuSeen");
    const next = afterPress(seen, reopened);
    if (next === "done") break;
    if (next === "reopen") {
      // read with peek: the scene goes on, and reads what was asked and opened later
      const to = lostTo(await p.host?.({ peek: true }).catch(() => null));
      driveNotes.push(
        `phoneMenu ${item}: reopened after the window lost focus to ${to} (+${String(seen.blurs[0])} ms)`,
      );
      continue;
    }
    if (next === "blurred") {
      // what took the focus, where the desktop's host keeps its record (the foreground at each blur)
      const to = lostTo(await p.host?.({}).catch(() => null));
      throw await said(
        new Error(`${item}: the window lost focus to ${to} at +${String(seen.blurs.at(-1))} ms, the menu closed again`),
        seen,
      );
    }
    throw await said(new Error(`${item}: the card's menu closed without its item and without a blur`), seen);
  }
  if (done !== null) {
    await until(() => p.eval(done), 10000, `what ${item} brings`).catch(async (e) => {
      throw await said(e);
    });
  }
}

/** The log of the phone `key`'s last session, whole, over or still running, read from the origin's storage: no export
 *  holds it. */
export function sessionLog(p, key) {
  const folder = `phones/${key.slice("phone:".length)}`;
  return p.eval(`(async () => {
    let d = await (await navigator.storage.getDirectory()).getDirectoryHandle("ngfxe");
    for (const x of ${JSON.stringify(folder)}.split("/")) d = await d.getDirectoryHandle(x);
    return (await (await d.getFileHandle("session.log")).getFile()).text();
  })()`);
}

/** *Export phone instance…*'s dialog answered: the phone exported whole (`history: false`: without its snapshots,
 *  replays, screenshots, captured sounds and sent messages). */
export async function answerExport(p, { history = true } = {}) {
  await until(
    () => p.eval(`!!document.querySelector("[data-export-instance]") || null`),
    10000,
    "Export phone instance's dialog",
  );
  if (!history) await clickSettled(p, "[data-without-history]", "");
  await clickSettled(p, "[data-export-instance-run]", "");
}

/** A phone card's *Export phone instance…*, answered. */
export async function exportCard(p, name, options = {}) {
  await phoneMenu(p, name, "Export phone instance", { done: `!!document.querySelector("[data-export-instance]")` });
  await answerExport(p, options);
}

/** A phone's Configure sheet open (the options are a phone's configuration), known by its Look row: a select where the
 *  phone has looks to choose, else the one look's words. */
export async function configure(p, name = current) {
  await phoneMenu(p, name, "Configure", {
    done: `!!document.querySelector('[role="dialog"] [data-config-row="look"]')`,
  });
  // in place (it slides in): a click on it before would land where it was, outside it — and close it
  let last = null;
  await until(
    async () => {
      const x = await p.eval(`document.querySelector('[role="dialog"]')?.getBoundingClientRect().left ?? null`);
      const still = x !== null && last !== null && Math.abs(x - last) < 0.5;
      last = x;
      await sleep(100);
      return still;
    },
    10000,
    "the Configure sheet in place",
  );
}

/** The form's checkbox `name` (`[data-option]`) set to `on`: clicked only when it is not so already. */
export async function setOption(p, name, on) {
  const sel = `[data-option="${name}"]`;
  await reveal(p, sel);
  const now = await p.eval(`document.querySelector('${sel}')?.getAttribute("aria-checked") ?? null`);
  if (now === null) throw new Error(`no option ${name} in the form`);
  if ((now === "true") !== on) await click(p, sel, "");
  await until(
    async () => (await p.eval(`document.querySelector('${sel}')?.getAttribute("aria-checked")`)) === String(on),
    10000,
    `the option ${name} ${on ? "on" : "off"}`,
  );
}

/** The Configure sheet's Save: the configuration kept, the sheet closed. */
export async function saveConfig(p) {
  await clickSettled(p, '[role="dialog"] button', "Save");
  await until(async () => !(await p.eval(`!!document.querySelector('[role="dialog"]')`)), 10000, "the sheet closed");
}

/** Phone `name` (Home shown) set to start without the operator network: a registered phone shows the operator's settings
 *  note on its idle screen 15 s after it first registers, and a menu walk begun then, or once it is back there, would
 *  open the note's Options for the Menu. A scene that needs the network (a call) answers the note first instead
 *  (e2e.mjs's `answerSettings`). */
export async function withoutNetwork(p, name = current) {
  await configure(p, name);
  await setOption(p, "network", false);
  await saveConfig(p);
}

/** Sets the form's segmented choice `name` (`[data-option]`, a radio group) to `value` by clicking its segment. */
export async function chooseSegment(p, name, value) {
  const sel = `[data-option="${name}"] [role="radio"][value="${value}"]`;
  await reveal(p, sel);
  await click(p, sel, "");
  await until(
    async () => (await p.eval(`document.querySelector('${sel}')?.getAttribute("aria-checked")`)) === "true",
    10000,
    `${name} set to ${value}`,
  );
}

/** Types `text` into the form's field `name` as a person does: a click in it, its text selected, the new typed. */
export async function typeInto(p, name, text) {
  await reveal(p, `input[name="${name}"]`);
  await clickSettled(p, `input[name="${name}"]`, "");
  await p.eval(`document.querySelector('input[name="${name}"]').select()`);
  await p.send("Input.insertText", { text });
}

/** The PC tools' `link` (`fbus`, `ir`) turned on at `port` in the configuration: its switch, then its port, which the
 *  form takes as the field is left. */
export async function linkOn(p, link, port) {
  await linkSwitched(p, link);
  await linkAt(p, link, port);
}

/** `linkOn`'s first half: the link's switch alone. A running phone's page looks for the bridge from here on. */
export async function linkSwitched(p, link) {
  const at = `[data-link-switch="${link}"]`;
  await reveal(p, at);
  await clickSettled(p, at, "");
}

/** `linkOn`'s second half: the link's port typed. In a running phone's page that ends a look for the bridge under way and
 *  begins another. */
export async function linkAt(p, link, port) {
  await typeInto(p, `${link}_tcp`, String(port));
  await p.eval(`document.querySelector('input[name="${link}_tcp"]').blur()`);
}

/** The names in a zip's central directory. */
export function zipNames(zip) {
  let eocd = -1;
  for (let i = zip.length - 22; i >= Math.max(0, zip.length - 65557); i--) {
    if (zip.readUInt32LE(i) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) return null;
  const count = zip.readUInt16LE(eocd + 10);
  let at = zip.readUInt32LE(eocd + 16);
  const names = [];
  for (let k = 0; k < count && zip.readUInt32LE(at) === 0x02014b50; k++) {
    const [n, x, c] = [zip.readUInt16LE(at + 28), zip.readUInt16LE(at + 30), zip.readUInt16LE(at + 32)];
    names.push({ name: zip.toString("utf8", at + 46, at + 46 + n), size: zip.readUInt32LE(at + 24) });
    at += 46 + n + x + c;
  }
  return names;
}

/** The page's state once `pred` holds of it. */
export async function stateWhen(p, pred, ms, what) {
  return until(
    async () => {
      const s = await state(p);
      return s && pred(s) ? s : null;
    },
    ms,
    what,
  );
}

/** Chooses a select's option as the keyboard does: its value set, `change` dispatched (a select's list is the browser's
 *  own popup, which the DevTools' mouse does not reach). */
export async function choose(p, name, value) {
  const ok = await p.eval(`(() => {
    const s = document.querySelector('select[name="${name}"]');
    if (!s || ![...s.options].some((o) => o.value === ${JSON.stringify(value)})) return false;
    s.focus();
    s.value = ${JSON.stringify(value)};
    s.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  })()`);
  if (!ok) throw new Error(`no option "${value}" in the ${name} select`);
}

/** A row of a model's page's registry's firmware by its image's id: its button whose text holds `text`, clicked. */
export async function clickImage(p, id, text) {
  // the row's one button that makes a phone: *Start*, or *Download and start* on an image of the registry not here
  if (text === "Start") {
    await pressTaken(p, `[data-image="${id}"] button[data-start-new]`, "", {
      what: `${id}'s Start`,
      taken: await imageStartTaken(p, id),
    });
    return;
  }
  await click(p, `[data-image="${id}"] button`, text);
}

/** A model's page's tab chosen (`image`, *New from image*; `package`, *New from firmware files*), its part shown. */
export async function modelView(p, view) {
  const sel = `[data-view="${view}"]`;
  await until(() => p.eval(`!!document.querySelector(${JSON.stringify(sel)})`), 30000, `the ${view} option`);
  if ((await p.eval(`document.querySelector(${JSON.stringify(sel)}).getAttribute("aria-selected")`)) !== "true") {
    await clickSettled(p, sel, "");
  }
  await until(
    () => p.eval(`!!document.querySelector(${JSON.stringify(`[data-view-panel="${view}"]`)})`),
    10000,
    `the ${view} part shown`,
  );
}

/** The registry's firmware of the model the catalogue's row `id` is of, on its page (the catalogue listed first: Home
 *  asks for it). */
export async function toReadyMade(p, id) {
  const row = await until(
    async () => (await state(p))?.images.rows.find((r) => r.id === id) ?? null,
    60000,
    `${id} in the catalogue`,
  );
  await toModel(p, row.product);
  await modelView(p, "image");
  await until(() => p.eval(`!!document.querySelector('[data-image=${JSON.stringify(id)}]')`), 30000, `${id}'s row`);
  return row;
}

/** An image's download once ended (done, failed or cancelled), with its transfer's largest `done` (`most`) and
 *  `resumed`: from the page's record of every change (`window.__ngfxe.transfers()`), since polled states can miss a
 *  download cut, resumed and ended between two reads. */
export async function transferEnd(p, id, what) {
  const end = await until(
    async () => {
      const t = (await state(p)).images.transfers[id];
      return t && t.kind !== "running" ? t : null;
    },
    120000,
    what,
  );
  const seen = await p.eval(`window.__ngfxe.transfers()[${JSON.stringify(id)}] ?? null`);
  return { end, resumed: seen?.resumed ?? 0, most: seen?.most ?? 0 };
}

/** The PC keys that press phone keys as a person types them (the built-in map: Enter the left soft key, Backspace the
 *  right one, the arrows the navigation key, Escape the red key). */
export const PHONE_KEYS = {
  lsk: KEYS.enter,
  rsk: { code: "Backspace", key: "Backspace", windowsVirtualKeyCode: 8 },
  up: { code: "ArrowUp", key: "ArrowUp", windowsVirtualKeyCode: 38 },
  down: { code: "ArrowDown", key: "ArrowDown", windowsVirtualKeyCode: 40 },
  // the red key: F4 in both maps (the native map binds Escape too; the web's leaves Escape to the browser)
  end: { code: "F4", key: "F4", windowsVirtualKeyCode: 115 },
  // the same key by the name the internet trial's steps give it
  hangup: { code: "F4", key: "F4", windowsVirtualKeyCode: 115 },
  // the navigation key's centre (`Space = select`)
  select: { code: "Space", key: " ", windowsVirtualKeyCode: 32 },
  // the volume key's upper half (`PageUp = volup`, both maps)
  volup: { code: "PageUp", key: "PageUp", windowsVirtualKeyCode: 33 },
  // the star key: the numeric keypad's * (both maps)
  "*": { code: "NumpadMultiply", key: "*", windowsVirtualKeyCode: 106 },
};
for (let d = 0; d <= 9; d++) {
  PHONE_KEYS[String(d)] = { code: `Digit${d}`, key: String(d), windowsVirtualKeyCode: 48 + d };
}
/** A driver's key whose phone key has another name (the face's `names`, which `keys_down` points into). */
const FACE_NAMES = { hangup: "end" };

/** The PC key that presses phone key `name` (`PHONE_KEYS`); an unknown name is an error, since a key event without a
 *  code is dropped by the page. */
function phoneKey(name) {
  if (!Object.hasOwn(PHONE_KEYS, name)) throw new Error(`no such key: ${name}`);
  return PHONE_KEYS[name];
}

/** How long a clock must read the same while its context reads `running` to count as standing still, ms: a context
 *  whose device is slow to start reads 0 for a few hundred ms (the page waits two seconds before replacing it); a
 *  suspended one stands still by right. */
const STILL_MS = 1000;

/** What the first audio context's clock did over the windows the sound tap heard (e2e.mjs's `heard`, its `clocks`), in
 *  words with the figures: frozen from the start (the same through `STILL_MS` or more of `running`: a running context
 *  that renders nothing), not started yet (the same, but not that long running), moving, or moving then stopped (while
 *  running, or with the state it read); and how many later contexts (the page replaces one whose clock stands still)
 *  were frozen from the start. */
export function clockSaid(clocks) {
  if (!clocks || clocks.length === 0) return "no context's clock heard";
  const s = (t) => `${t.toFixed(3)} s`;
  const at = (ms) => `+${(ms / 1000).toFixed(1)} s`;
  const frozen = (c) => c.moved_ms === null && c.still_running_ms >= STILL_MS;
  const [c, ...rest] = clocks;
  let first;
  if (c.readings < 2) first = `the first context's clock read once: ${s(c.first)} at ${at(c.ms[0])} (${c.state})`;
  else if (frozen(c))
    first = `the first context's clock frozen from the start: ${s(c.first)} at ${at(c.ms[0])}, still ${s(c.last)} at ${at(c.ms[1])}, ${c.still_running_ms} ms of it running (${c.readings} readings)`;
  else if (c.moved_ms === null)
    first = `the first context's clock not started yet: ${s(c.first)} over ${c.ms[1] - c.ms[0]} ms (${c.state})`;
  else if (c.ms[1] - c.moved_ms >= STILL_MS) {
    const how = c.still_running_ms >= STILL_MS ? "stopped while running" : `stopped (${c.still_states.join(", ")})`;
    first = `the first context's clock moving, then ${how}: ${s(c.first)} at ${at(c.ms[0])}, ${s(c.last)} from ${at(c.moved_ms)} to ${at(c.ms[1])}`;
  } else first = `the first context's clock moving: ${s(c.first)} at ${at(c.ms[0])}, ${s(c.last)} at ${at(c.ms[1])}`;
  if (rest.length === 0) return first;
  return `${first}; ${rest.length} more context${rest.length === 1 ? "" : "s"}, ${rest.filter(frozen).length} of them frozen from the start`;
}

/** How the page's sound came to run, by the sound tap's windows since its start (`[ms, state, rms, peak, context, kind,
 *  clock]`, e2e.mjs's `SOUND_TAP`): those of its sinks, the newest context's only (one the page replaced goes on being
 *  read, closed). The first window and the first that reads `running` (`first`, `ran`), the time between and the states
 *  before; every change after, as [ms since `ran`, state, context, clock]; and `restarts`: each time a running context
 *  stopped or gave way to a new one, with the ms since `ran`, the state it went `to` (or `replaced`) and whether its
 *  clock had `moved` while it ran. */
export function soundStart(windows) {
  const w = windows.filter((x) => x[5] === "sink" && x[1] !== "closed");
  const at = w.findIndex((x) => x[1] === "running");
  const first = w[0]?.[0] ?? null;
  const ran = w[at]?.[0] ?? null;
  const before = [...new Set((ran === null ? w : w.slice(0, at)).map((x) => x[1]))];
  const after = [];
  const restarts = [];
  let was = null;
  let moved = false;
  for (const [ms, state, , , context, , clock] of ran === null ? [] : w.slice(at)) {
    if (was && context < was.context) continue;
    if (was && state === was.state && context === was.context) {
      moved ||= clock !== was.clock;
    } else {
      if (was?.state === "running") {
        restarts.push({ ms: ms - ran, to: context === was.context ? state : "replaced", moved });
      }
      after.push([ms - ran, state, context, clock]);
      moved = false;
    }
    was = { state, context, clock };
  }
  return { first, ran, starting_ms: ran === null ? null : ran - first, before, after, restarts };
}

/** How many restarts of a clock that has not moved yet the radio's scenes let pass (`keptRunning`): none. An audio
 *  device slow to start leaves a running context's clock at 0 for a second and more, and the page (`watchClock` in
 *  `src/app/audio.ts`) leaves that clock alone: a restart, or a new context, would begin the wait again and lose the
 *  first sound. */
export const STILL_CLOCK_RESTARTS = 0;

/** Whether the sound, once it ran (`soundStart`), was never stopped: no restart after its clock had moved, and no more
 *  than `STILL_CLOCK_RESTARTS` before. */
export function keptRunning(run) {
  return run.restarts.every((r) => !r.moved) && run.restarts.length <= STILL_CLOCK_RESTARTS;
}

/** Whether the sound ran from its start (`soundStart`): `running` within `within` ms and at the end, never stopped
 *  between (`keptRunning`). */
export function ranFromStart(run, within) {
  return run.ran !== null && run.starting_ms <= within && run.after.at(-1)?.[1] === "running" && keptRunning(run);
}

/** The machine's time, ms, as its status last said it (four times a second). */
export async function guestMs(p) {
  return (await state(p))?.phone.guest_ms ?? 0;
}

/** Waits for `ms` of the machine's time past `from`, however long the wall takes (`untilMachine`). */
export async function guestWait(p, from, ms) {
  await running(p);
  await untilMachine(
    p,
    (s) => (s?.phone.open && s.phone.guest_ms >= from + ms ? true : null),
    `${ms} ms of the machine's time`,
  );
}

/** Presses phone key `name` and holds it 300 ms of machine time, then waits 700 ms of it, so the phone sees the press
 *  whatever the host's load (a wall-clock hold can be no machine time at all). The hold counts from when the machine
 *  has the key down (`tapPhone`, its own `keys_down`), not from a status read before the key was sent. */
export async function pressPhone(p, name) {
  await tapPhone(p, name, 300, 700);
}

/** Runs the machine exactly `ms` ms of its own time from where it stands, then the core stops it (the test hook
 *  `runFor`, the protocol's `run_for`), however slowly the host runs; returns the status, paused. `0`: stopped now. A
 *  wait polled from the page overshoots by however long the page takes to look, under load long enough to turn a tap
 *  into a long press. */
export async function runFor(p, ms) {
  const from = (await state(p)).phone.guest_ms;
  await p.eval(`window.__ngfxe.runFor(${ms})`);
  return until(
    async () => {
      const s = await state(p);
      return s?.phone.paused && s.phone.guest_ms >= from + ms ? s : null;
    },
    60000 + ms * 20,
    `${ms} ms of the machine's time, then stopped`,
  );
}

/** What presses phone key `name` and lets it go: its PC key, or a press on the phone's face where it has none (the Menu
 *  key, the power key). */
async function pusher(p, name) {
  if (Object.hasOwn(PHONE_KEYS, name)) return (down) => key(p, PHONE_KEYS[name], down);
  const c = await keyCentre(p, name);
  if (!c) throw new Error(`no such key: ${name}`);
  return (down) =>
    p.send("Input.dispatchMouseEvent", {
      type: down ? "mousePressed" : "mouseReleased",
      x: c.x,
      y: c.y,
      button: "left",
      clickCount: 1,
    });
}

/** Presses phone key `name` while the machine stands still, holds it exactly `ms` of machine time (`runFor`) and lets
 *  go; returns the machine's times of both (`down`, `up`, ms). The machine is left stopped. */
export async function pressFor(p, name, ms) {
  const push = await pusher(p, name);
  // the phone's own name for the key (`hangup` is the end key as the web's map binds it: F4)
  const face = FACE_NAMES[name] ?? name;
  await runFor(p, 0);
  await push(true);
  // the key in the machine once its next slice takes it: what the machine does, waited for in its own time
  const down = await untilMachine(
    p,
    (s) => (s?.phone.open && isDown(s, face) ? s : null),
    `${name} down in the machine`,
    {
      guest: 20000,
    },
  );
  const held = await runFor(p, ms);
  await push(false);
  await untilMachine(p, (s) => (s?.phone.open && !isDown(s, face) ? s : null), `${name} up in the machine`, {
    guest: 20000,
  });
  return { down: down.phone.guest_ms, up: held.phone.guest_ms };
}

/** Taps phone key `name` as the machine sees it, whatever the host's load: held exactly `hold` ms of machine time
 *  (`pressFor`), then `after` ms of it before anything else. The machine is left running. */
export async function tapPhone(p, name, hold = 250, after = 250) {
  await pressFor(p, name, hold);
  await runFor(p, after);
  await resumed(p);
}

/** The machine running again where `runFor` left it stopped (the page's pause shortcut, which resumes a paused
 *  machine). */
async function resumed(p) {
  pausedBySteps.delete(p);
  await pauseToggled(p, false);
}

/** The pages whose machine `step` left paused (a menu's walk: no machine time between its steps but what they ask). */
const pausedBySteps = new WeakSet();

/** The machine running again where `step` left it paused (every wait on the machine's time and every key asks it). */
async function running(p) {
  if (!pausedBySteps.has(p)) return;
  pausedBySteps.delete(p);
  await pauseToggled(p, false);
}

/** Toggles the page's pause (Alt+Shift+P) and, when pausing, returns the machine's status after it: a paused status
 *  newer than `seen` ms of machine time (four statuses a second; waiting while paused costs no machine time), or the
 *  last one after 1.5 s. A pause that does not come within 20 s more fails, saying whether the page shows paused and
 *  its key log's last lines (each key and what the page did with it). */
async function pauseToggled(p, pausing, seen = -1) {
  await altShift(p, KEYS.p);
  if (!pausing) return null;
  const end = Date.now() + 1500;
  for (;;) {
    const s = await state(p);
    if (s?.phone.paused && (s.phone.guest_ms > seen || Date.now() > end)) return s;
    if (Date.now() > end + 20000) {
      // what the page made of the last keys (its key log: each key down or up, and what it did), for whoever reads this
      const keys = (s?.keys ?? [])
        .slice(-16)
        .map((k) => `${k.down ? "+" : "-"}${k.code}${k.action === "-" ? "" : `[${k.action}]`}`)
        .join(" ");
      throw new Error(`the pause did not come (the page says paused: ${s?.phone.paused}; its last keys: ${keys})`);
    }
    await sleep(40);
  }
}

/** A multi-tap letter's tap: held this long of the machine's time, exactly (never a long press). */
const TAP_HOLD_MS = 200;
/** The machine time between one tap's release and the next tap of a multi-tap letter, exactly (the firmware's multi-tap
 *  window is about a second; a key released and pressed again within a scan or two is one press to it). */
const TAP_GAP_MS = 150;

/** One multi-tap letter: `n` taps of phone key `name`, whatever the host's load. The firmware takes a tap as the same
 *  letter only within its multi-tap window (about a second of machine time), a release and press within a keypad scan
 *  as one press, and a long hold as the digit, so a driver waiting on the status through a loaded page misses all
 *  three. Each tap is held exactly TAP_HOLD_MS of machine time and followed by exactly TAP_GAP_MS (`pressFor`,
 *  `runFor`: the core stops the machine itself). The machine is left running. */
export async function tapLetter(p, name, n) {
  for (let i = 0; i < n; i++) {
    await pressFor(p, name, TAP_HOLD_MS);
    await runFor(p, TAP_GAP_MS);
  }
  await resumed(p);
}

/** Holds phone key `name` by page-time slices (the machine run 60 ms of page time, then paused until its status says
 *  enough), as `tapLetter` did before `runFor`: the key-hold scene's control, with the overshoot a loaded page gives.
 *  Held `ms` of machine time at least; returns the machine's times of press and release (`down`, `up`). The machine is
 *  left paused. */
export async function pressSliced(p, name, ms) {
  const k = phoneKey(name);
  const face = FACE_NAMES[name] ?? name;
  let s = await runFor(p, 0);
  const downAt = s.phone.guest_ms;
  await key(p, k, true);
  for (;;) {
    await pauseToggled(p, false);
    await sleep(60);
    s = await pauseToggled(p, true, s.phone.guest_ms);
    if (isDown(s, face) && s.phone.guest_ms >= downAt + ms) break;
    if (s.phone.guest_ms > downAt + 20000) throw new Error(`${name}: not down in the machine`);
  }
  await key(p, k, false);
  await until(
    async () => {
      const x = await state(p);
      return x && !isDown(x, face) ? x : null;
    },
    20000,
    `${name} up in the machine`,
  );
  return { down: downAt, up: s.phone.guest_ms };
}

/** Types text in a phone's editor by multi-tap, waiting on the screen, not on time: each letter's taps at once
 *  (`tapLetter`), each letter followed until the screen shows it, and before a letter of the key just used the editor's
 *  own commit of the last one waited for (the screen moving once more, within 3 s of machine time); the dot is key 1
 *  once, a slash 12 times and a colon 13 (RM-37 04.40's address editor: `. , ' ? ! " 1 - ( ) @ / : _` [C:run]), a digit
 *  its key held. */
export async function typePhone(p, text) {
  const taps = { a: 1, b: 2, c: 3, d: 1, e: 2, f: 3, g: 1, h: 2, i: 3, j: 1, k: 2, l: 3, m: 1, n: 2, o: 3 };
  Object.assign(taps, { p: 1, q: 2, r: 3, s: 4, t: 1, u: 2, v: 3, w: 1, x: 2, y: 3, z: 4, ".": 1, "/": 12, ":": 13 });
  const keyOf = (c) => (".:/".includes(c) ? "1" : "22233344455566677778889999".charAt(c.charCodeAt(0) - 97));
  let last = null;
  for (const c of text) {
    const k = /[0-9]/.test(c) ? c : keyOf(c);
    if (k === last) {
      // the multi-tap's commit of the letter before: the screen moves once more by itself
      await screenMoved(p, await screen(p), 3000);
      await guestWait(p, await guestMs(p), 300);
    }
    const before = await screen(p);
    if (/[0-9]/.test(c)) {
      await tapPhone(p, k, 1600, 300);
      last = null;
    } else {
      await tapLetter(p, k, taps[c]);
      last = k;
    }
    // the letter shown before the next one is begun
    await screenMoved(p, before, 3000);
  }
}

/** The words over the soft keys of a Series 60 phone (a 7610, a 6600): the share of dark pixels in the left and in the
 *  right third of its display's rows 191 to 206 (of 208), dark against the lightest there; 0 where no word stands. Read
 *  from the screen as the browser shows it, so at any scale and light. The first start's questions have a left one alone
 *  (*OK*), the idle screen (*Camera*, *Go to*) and a note over it (*Show*, *Exit*) both, each its own shares; the white
 *  screens of the start, the screen saver and a dark display have none. */
export async function softKeys(p) {
  const { w, h, px } = pngPixels(Buffer.from(await screen(p), "base64"));
  const [top, bottom] = [Math.ceil((h * 191) / 208), Math.floor((h * 207) / 208)];
  const light = (x, y) => {
    const i = 4 * (y * w + x);
    return 0.299 * px[i] + 0.587 * px[i + 1] + 0.114 * px[i + 2];
  };
  let most = 0;
  for (let y = top; y < bottom; y++) for (let x = 0; x < w; x++) most = Math.max(most, light(x, y));
  const word = (from, to) => {
    let [dark, all] = [0, 0];
    for (let y = top; y < bottom; y++) {
      for (let x = Math.ceil(w * from); x < Math.floor(w * to); x++) {
        all++;
        if (light(x, y) < 0.35 * most) dark++;
      }
    }
    return dark > 0.03 * all ? dark / all : 0;
  };
  return { left: word(0.01, 0.33), right: word(0.67, 0.99) };
}

/** Whether two looks at the soft keys (`softKeys`) saw the same words: *Show* and *Exit* are 0.035 from the idle screen's
 *  [C:run: `rh51-v4.0421.4`, `nhl10-v5.53.0`]. */
const sameWords = (a, b) => Math.abs(a.left - b.left) < 0.015 && Math.abs(a.right - b.right) < 0.015;

/** How long a Series 60 phone is given to its first idle screen, ms of the machine's time. */
const FIRST_IDLE_MS = 150_000;

/** A new Series 60 phone (a 7610, a 6600), just started, brought to its idle screen, whether its flash image asks for the
 *  time and the date first or not: *OK* pressed while a question stands (`softKeys`). Then left alone until `settled` ms
 *  of its time after this began: its clock is stored, the operator's settings have come, and the note of their message
 *  was closed as it came (*Exit*; the end key only puts it behind the idle screen). `press(key)` and `ran(ms)` are the
 *  scene's own. The idle screen stands at the end, its light on. Returns how many questions the phone asked. */
export async function firstIdle(p, { press, ran, settled }) {
  const from = await guestMs(p);
  const since = async () => (await guestMs(p)) - from;
  let asked = 0;
  // no key before: one that meets the start-up animation breaks the phone's start (core-gone.mjs's `STARTING_MS`)
  await ran(25_000);
  let idle = null;
  while (idle === null) {
    const before = await softKeys(p);
    await ran(1000);
    // S60 draws a view in parts, and a key before it stands is lost
    const words = await softKeys(p);
    if (sameWords(words, before) && words.left > 0) {
      if (words.right > 0) idle = words;
      else {
        if (asked === 2) throw new Error("the phone asks a third question at its first start");
        asked++;
        await press("lsk");
        await ran(3000);
      }
    }
    if ((await since()) > FIRST_IDLE_MS) {
      throw new Error(`no idle screen ${FIRST_IDLE_MS / 1000} s after the first start (${asked} questions answered)`);
    }
  }
  while ((await since()) < settled) {
    const words = await softKeys(p);
    if (words.left > 0 && words.right > 0 && !sameWords(words, idle)) await press("rsk");
    await ran(2000);
  }
  // the light on, the screen saver gone
  await press("end");
  await ran(1500);
  if (!sameWords(await softKeys(p), idle)) throw new Error("something stands over the idle screen of a new phone");
  return asked;
}

/** Waits until the screen is not `before` (within `guest` ms of the machine's time): the new screen, or null. */
export async function screenMoved(p, before, guest = 6000) {
  await running(p);
  const from = await guestMs(p);
  // (a machine whose time stands still — a resume the page never had — is waited for no longer than the stall's limit)
  const t0 = Date.now();
  for (;;) {
    const now = await screen(p);
    if (now !== before) return now;
    if ((await guestMs(p)) > from + guest) return null;
    if (Date.now() - t0 > STALL_MS) {
      const s = await state(p).catch(() => null);
      throw new Error(
        `the screen's move: the machine's time stood still for ${STALL_MS / 1000} s (paused: ${s?.phone.paused})`,
      );
    }
    await sleep(150);
  }
}

/** A navigation key in a walk through the phone's menus: pressed (`pressPhone`), the screen watched until it moves (6 s
 *  of machine time at most), `settle` ms of machine time, then the machine paused until the next step, so no more of
 *  its time passes between two keys than the steps ask (a menu item left highlighted a couple of seconds brings its
 *  help text up over the menu, which then takes the keys). Never pressed again (a press pressed twice went one item too
 *  far). `NGFXE_DRIVE_SHOTS=DIR` keeps each step's screen there (NNN-key.png). */
export async function step(p, name, settle = 600) {
  // the screen before, taken while paused where the step before left it so
  const before = await screen(p);
  // held 300 ms from when the machine has it down (pressPhone's hold), and nothing after but the screen's move
  await tapPhone(p, name, 300, 0);
  const after = await screenMoved(p, before);
  await guestWait(p, await guestMs(p), settle);
  await pauseToggled(p, true);
  pausedBySteps.add(p);
  if (process.env.NGFXE_DRIVE_SHOTS) {
    stepShots += 1;
    mkdirSync(process.env.NGFXE_DRIVE_SHOTS, { recursive: true });
    const name3 = `${String(stepShots).padStart(3, "0")}-${name}${after ? "" : "-unmoved"}.png`;
    writeFileSync(join(process.env.NGFXE_DRIVE_SHOTS, name3), Buffer.from(await screen(p), "base64"));
  }
}
let stepShots = 0;

/** The operator's internet and a site on it, as a person reaches them on RM-37 04.40 (the web tier's `internet` scene
 *  and the walkthrough): the phone just started on the operator network with *Enable internet* (the core's `internet`
 *  capability: a relay, or this computer's), the operator's settings saved (each of its notes, as many as the network
 *  sent: Options, Save), the clock set (the browser asks for it first where it was never set), Services › Go to
 *  address, `address` typed after the editor's `http://` by multi-tap, and the page asked for. Returns what the
 *  internet answered as the status counts it, the page's screen (one still for 3 s of machine time, not the editor's,
 *  within 90 s) and whether it held still. `snap(name)` keeps a step's screen. */
export async function openSite(p, address, snap = async () => {}, before = async () => {}) {
  // the operator's settings over the air (the first 22.6 s of machine time after power-on on this build), all of them
  // on the phone and the last one's note up; then each note in its turn, the next one coming up as one is saved
  const notes = await settingsTaken(p);
  await guestWait(p, await guestMs(p), 8000);
  await snap("0-note");
  for (let i = 1; i <= notes; i++) {
    await step(p, "lsk", 1000);
    await step(p, "down", 1000);
    await snap(`0-note-${i}-save`);
    await step(p, "lsk", 8000);
  }
  await snap("1-saved");
  // the clock (the scenarios' set-clock-rm37): the browser asks for it first where it was never set
  await step(p, "lsk", 3000);
  for (let i = 0; i < 4; i++) await step(p, "down");
  await step(p, "lsk", 1000);
  await step(p, "down");
  await step(p, "lsk", 1000);
  await step(p, "lsk", 1000);
  await step(p, "down");
  await step(p, "lsk", 1000);
  for (const d of "1000") await tapPhone(p, d);
  // "Time is set" for a moment, then Time and date with Clock highlighted: the note goes by itself (a key on it closes
  // it and is spent), then on at once (a highlight left a couple of seconds brings the item's help text up)
  await step(p, "lsk", 1000);
  await screenMoved(p, await screen(p), 4000);
  await step(p, "down");
  await step(p, "lsk", 1000);
  await step(p, "down");
  await step(p, "lsk", 1000);
  for (const d of "23092026") await tapPhone(p, d);
  await step(p, "lsk", 1000);
  await screenMoved(p, await screen(p), 4000);
  await step(p, "hangup", 3000);
  await snap("2-clock");
  // Services › Go to address, the address after the editor's http://
  await step(p, "lsk", 3000);
  for (let i = 0; i < 13; i++) await step(p, "down", 200);
  await step(p, "lsk", 1000);
  for (let i = 0; i < 5; i++) await step(p, "down", 200);
  await step(p, "lsk", 10000);
  await snap("3-editor");
  await typePhone(p, address);
  await guestWait(p, await guestMs(p), 2000);
  await snap("4-typed");
  // the caller's moment before the request goes (a trial that changes the network under it)
  await before();
  const typed = await screen(p);
  await pressPhone(p, "lsk");
  // the request asked and answered, as the status counts them: the phone's own doing, waited for in its time
  const net = await untilMachine(
    p,
    (s) => (s?.internet && s.internet.answered >= 1 ? s.internet : null),
    "the internet's answer",
  );
  // the page: a screen still for 3 s of machine time (the connection's progress bar moves), not the editor's, within 90
  // s
  const from = await guestMs(p);
  let shot = await screen(p);
  let still = false;
  while (!still && (await guestMs(p)) < from + 90000) {
    await guestWait(p, await guestMs(p), 3000);
    const again = await screen(p);
    still = again === shot && again !== typed;
    shot = again;
  }
  return { net, shot, still };
}

/** The colours a synthetic game fills its canvas with, as the phone's display shows them at full light: each a test on
 *  a pixel's red, green and blue (magenta: red and blue high, green low; green: green high, the others low). */
export const COLOURS = {
  magenta: (r, g, b) => r >= 0x90 && g <= 0x50 && b >= 0x90,
  green: (r, g, b) => r <= 0x50 && g >= 0x90 && b <= 0x50,
};

/** The share of the screen's pixels of `colour` (`COLOURS`): the LCD's box as composited, decoded here rather than in
 *  the page, so that one decoder serves both hosts. */
export async function colourShare(p, colour) {
  const { px } = pngPixels(Buffer.from(await screen(p), "base64"));
  let hit = 0;
  for (let i = 0; i < px.length; i += 4) if (COLOURS[colour](px[i], px[i + 1], px[i + 2])) hit++;
  return { hit, all: px.length / 4 };
}

/** The drop overlay's words while files are dragged over the page (`[data-drop-overlay]`, or the `dropOverlay` class in
 *  older builds): what the drop will do. */
export async function overlayWords(p) {
  return p.eval(`document.querySelector('[data-drop-overlay], [class*="dropOverlay"]')?.innerText ?? ""`);
}

/** Whether a menu item (Radix's `[role="menuitem"]`) with this text is greyed. */
export async function menuItemDisabled(p, text) {
  return p.eval(`(() => {
    const el = [...document.querySelectorAll('[role="menuitem"]')].find((e) => e.textContent.includes(${JSON.stringify(text)}));
    return el ? el.hasAttribute("data-disabled") : null;
  })()`);
}

/** Clicks an element once it stands still and is what is at its centre (`elementFromPoint` it or inside it): an opening
 *  dialog's button is not yet where its box says, and a leaving toast or scrim takes a press there. A target never so
 *  within `ms` fails, saying what is at its centre; nothing is pressed. */
export async function clickSettled(p, selector, text, ms = 10000) {
  let last = null;
  const find = byText(selector, text);
  const at = await until(
    async () => {
      const c = await centre(p, selector, text);
      const hit = await p.eval(`(() => {
        const el = ${find};
        const at = document.elementFromPoint(${c.x}, ${c.y});
        return !!el && !!at && (el === at || el.contains(at));
      })()`);
      const same = last !== null && Math.abs(c.x - last.x) < 0.5 && Math.abs(c.y - last.y) < 0.5;
      last = c;
      await sleep(100);
      return same && hit ? c : null;
    },
    ms,
    `${selector} "${text}" standing still and under the pointer`,
  ).catch(async (e) => {
    const f = await p.eval(pressFacts(find)).catch(() => null);
    throw new Error(`${e.message}: at its centre ${String(f?.at ?? "nothing")} (${JSON.stringify(f)})`, { cause: e });
  });
  await p.click(at.x, at.y);
}

/** The views of the phone shown, as its presenter laid them out: the skin's reference, the items'
 *  views in the row's order, the scale. */
export function shownViews(p) {
  return p.eval(`(() => {
    const s = window.__ngfxe.scene();
    return s ? { skin: s.skin, views: s.scene.items.map((i) => i.view), scale: s.scene.scale } : null;
  })()`);
}

/** Opens the View menu at the stage's View button (the desktop's menu beside the size control, or a phone's View sheet
 *  at the stage's foot); returns a selector for its items. */
export async function openView(p) {
  await viewGone(p);
  await barBack(p);
  await click(p, "[data-stage-view]", "");
  // there once the page has drawn the press's answer (`untilDrawn`: a loaded host draws it late)
  const { at } = await untilDrawn(
    p,
    `(() => {
      const at = document.querySelector("[data-view-sheet]") ? "[data-view-sheet]" : document.querySelector('[role="menu"]') ? '[role="menu"]' : null;
      return { done: at !== null, at, expanded: document.querySelector("[data-stage-view]")?.getAttribute("aria-expanded") ?? null };
    })()`,
    "the View menu",
  );
  return at;
}

/** The View menu closed, where it is still open (Escape), and gone. */
export async function closeView(p) {
  if (await p.eval(`!!document.querySelector('[role="menu"], [data-view-sheet]')`)) {
    const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
    await p.key(esc, true);
    await p.key(esc, false);
  }
  await viewGone(p);
}

/** No View or other menu open any more, its closing fade done (a press on the trigger before it is gone counts as a
 *  press outside the closing menu), counted in the page's frames (`untilDrawn`). */
async function viewGone(p) {
  await untilDrawn(
    p,
    `(() => { const menus = ${MENUS_SHOWN}; return { done: menus.length === 0, menus }; })()`,
    "no menu open",
  );
}

/** Whether the look `value` (a View menu item's: `photo:<skin>`, `drawn:<skin>`, `drawn:` the generic phone) is the
 *  phone's, a page expression: its options say so (a choice made), or for the one already shown the scene shows its
 *  skin. */
function lookIs(value) {
  const i = value.indexOf(":");
  const look = value.slice(0, i) === "drawn" ? "drawn" : "photo";
  const skin = value.slice(i + 1);
  return `(() => {
    const ph = window.__ngfxe.state().phone ?? {};
    if (ph.look === ${JSON.stringify(look)} && (${JSON.stringify(skin)} === "" || ph.skin === ${JSON.stringify(skin)})) return true;
    const s = window.__ngfxe.scene();
    return s !== null && s.skin === ${JSON.stringify(skin === "" ? null : skin)};
  })()`;
}

/** The look `value` (`name` in the View menu) is the phone's and the menu that chose it gone (`untilDrawn`). A failure
 *  says which is not so: the look not chosen (the menu still open: what the press at `pressed` met), or chosen with the
 *  menu still drawn. */
async function chosenAndGone(p, value, name, pressed = null) {
  const there = pressed
    ? `(() => { const e = document.elementFromPoint(${pressed.x}, ${pressed.y}); return e ? e.tagName.toLowerCase() + (e.getAttribute("role") ? "[role=" + e.getAttribute("role") + "]" : "") + (e.dataset.item ? "[data-item=" + e.dataset.item + "]" : "") : null; })()`
    : "null";
  await untilDrawn(
    p,
    `(() => {
      const menus = ${MENUS_SHOWN};
      const chosen = ${lookIs(value)};
      return { done: chosen && menus.length === 0, chosen, menus, pressed: ${JSON.stringify(pressed)}, there: ${there} };
    })()`,
    `the look ${name} (${value}) chosen and the View menu gone`,
  );
}

/** Ticks or unticks a view in the View menu's *Views* (a tick in the desktop's menu, a chip in a phone's sheet) and
 *  closes the menu: pressed where its item stands still, done once the phone's views change (`untilDrawn`). The last
 *  view shown cannot be unticked; its item and this say so. */
export async function tickView(p, id) {
  const at = await openView(p);
  const item = `${at} [data-item="view-${id}"]`;
  await until(
    () => p.eval(`!!document.querySelector(${JSON.stringify(item)}) || null`),
    5000,
    "the views' items",
  ).catch(async (e) => {
    // what the menu was, for the failure's words
    const was = await p.eval(`(() => {
        const m = document.querySelector(${JSON.stringify(at)});
        return { html: m?.outerHTML.slice(0, 600) ?? null, views: window.__ngfxe.scene()?.scene.items.map((i) => i.view) };
      })()`);
    throw new Error(`${String(e)}: ${JSON.stringify(was)}`);
  });
  // shown now (the scene's views), and whether its item can be pressed
  const now = await p.eval(`(() => {
    const el = document.querySelector(${JSON.stringify(item)});
    return {
      on: (window.__ngfxe.scene()?.scene.items ?? []).some((i) => i.view === ${JSON.stringify(id)}),
      disabled: el.hasAttribute("data-disabled") || el.disabled === true || el.getAttribute("aria-disabled") === "true",
    };
  })()`);
  if (now.disabled) throw new Error(`the view ${id} in the View menu: its item is disabled (the last one shown)`);
  const pressed = await settledCentre(p, item, "");
  await p.click(pressed.x, pressed.y);
  // what the press brings: the phone's views (its options') holding it, or not, as they did not
  await untilDrawn(
    p,
    `(() => {
      const views = window.__ngfxe.state().phone?.views ?? [];
      return { done: views.includes(${JSON.stringify(id)}) === ${String(!now.on)}, views, menus: ${MENUS_SHOWN} };
    })()`,
    `the view ${id} ${now.on ? "unticked" : "ticked"}`,
  );
  await closeView(p);
}

/** The looks the View menu offers (*Look*: the desktop's radio items by value, a phone's sheet's select), each with its
 *  name and whether it is shown; the menu closed again. */
export async function looks(p) {
  const at = await openView(p);
  const found = await until(
    () =>
      p.eval(`(() => {
        const sheet = document.querySelector('[data-view-sheet] [data-sheet-row="look"] select');
        const all = sheet
          ? [...sheet.options].filter((o) => !o.disabled).map((o) => ({ name: o.textContent.trim(), on: o.selected }))
          : [...document.querySelectorAll(${JSON.stringify(at + ' [role="menuitemradio"]')})]
              .filter((e) => /^(photo|drawn):/.test(e.dataset.item ?? ""))
              .map((e) => ({ name: e.textContent.trim(), on: e.getAttribute("aria-checked") === "true" }));
        return all.length > 0 ? all : null;
      })()`),
    5000,
    "the looks in the View menu",
  );
  await closeView(p);
  return found;
}

/** The name of the phone's first built-in photo look (`Phone photo`, or `Phone photo — <title>` where there are
 *  several), read from the View menu. */
export async function builtInPhotoName(p) {
  const names = (await looks(p)).map((l) => l.name);
  const name = names.find((t) => t.startsWith("Phone photo") && !t.endsWith("installed"));
  if (name === undefined) throw new Error(`no built-in photo among ${JSON.stringify(names)}`);
  return name;
}

/** Chooses the look `name` in the View menu (*Look*: the desktop's item, a phone's sheet's select) and closes it; done
 *  once the look is the phone's and the menu gone (`chosenAndGone`). */
export async function chooseSkin(p, name) {
  const at = await openView(p);
  if (at === "[data-view-sheet]") {
    const value = await p.eval(`(() => {
      const sel = document.querySelector('[data-view-sheet] [data-sheet-row="look"] select');
      const o = sel && [...sel.options].find((x) => x.textContent.trim() === ${JSON.stringify(name)});
      if (!o) return null;
      sel.value = o.value;
      sel.dispatchEvent(new Event("change", { bubbles: true }));
      return o.value;
    })()`);
    if (value === null) throw new Error(`the skin ${name} in the View sheet`);
    await closeView(p);
    await chosenAndGone(p, value, name);
    return;
  }
  const value = await until(
    () =>
      p.eval(`(() => {
        const el = [...document.querySelectorAll('[role="menu"] [role="menuitemradio"]')].find((e) => /^(photo|drawn):/.test(e.dataset.item ?? "") && e.textContent.trim() === ${JSON.stringify(name)});
        return el ? el.dataset.item : null;
      })()`),
    5000,
    `the skin ${name} in the View menu`,
  );
  // pressed where it stands: a menu is drawn above the window until placed, then grows into place, and a centre read
  // before it stands still is beside the item
  const pressed = await settledCentre(
    p,
    `[role="menu"] [role="menuitemradio"][data-item=${JSON.stringify(value)}]`,
    "",
  );
  await p.click(pressed.x, pressed.y);
  await chosenAndGone(p, value, name, { x: pressed.x, y: pressed.y });
}

/** Whether the screen's second placement (a view's copy) shows what the core draws: its pixels read back, some lit,
 *  with its size and how many. */
const COPY_LIT = `(() => {
  const c = document.querySelector("[data-screen-copy] canvas");
  if (!c) return null;
  const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
  let lit = 0;
  for (let i = 0; i < d.length; i += 4) if (d[i] + d[i + 1] + d[i + 2] > 90) lit++;
  return lit > 0 ? { w: c.width, h: c.height, lit } : null;
})()`;

/** The views' journey on a phone running the tiers' test package of four views (`tests/src/skin_views.rs`:
 *  `e2e-skin/main` on the RH-20): the View menu's views; the back and the left ticked beside the front (three items,
 *  the back a copy of the screen as the core draws it); the volume key pressed with the mouse on the left view; the
 *  View button focused, a digit typed not reaching the phone, Escape giving the keyboard back; the look changed to the
 *  built-in photo and back; `restart()` (each host's stop and start), the choice kept. Returns what it found. */
export async function viewsJourney(p, restart) {
  const r = {};
  // the View menu's views: the skin's four, each a tick
  const menu = await until(
    async () => ((await p.eval(`!!document.querySelector("[data-stage-view]")`)) ? true : null),
    20000,
    "the stage's View button",
  ).then(() => openView(p));
  r.views_offered = await until(
    () =>
      p.eval(
        `(() => { const v = [...document.querySelectorAll(${JSON.stringify(menu + ' [data-item^="view-"]')})].map((e) => e.dataset.item.slice(5)); return v.length > 1 ? v : null; })()`,
      ),
    20000,
    "the views in the View menu",
  ).catch(() => null);
  await closeView(p);
  await tickView(p, "back");
  await tickView(p, "left");
  r.ticked = await until(
    async () => {
      const s = await shownViews(p);
      return s?.views.length === 3 ? s : null;
    },
    20000,
    "three views shown",
  );
  r.saved = (await state(p)).phone.views;
  // the View button as assistive technology meets it: outside the phone's keys
  r.view_outside = await p.eval(`document.querySelector("[data-stage-view]")?.closest("[data-phone-keys]") === null`);
  r.copy = await untilMachine(p, () => p.eval(COPY_LIT), "the back's copy of the screen lit", { guest: 60000 }).catch(
    () => null,
  );
  // the volume key on the left view, held with the mouse: the machine's key down
  const vol = "volup";
  const at = await settledCentre(p, '[data-view="left"] [data-key="volup"]', "").catch(() =>
    centre(p, '[data-view="left"] [data-key="volup"]', ""),
  );
  await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  await p.send("Input.dispatchMouseEvent", { type: "mousePressed", x: at.x, y: at.y, button: "left", clickCount: 1 });
  r.side_key = await untilMachine(
    p,
    (s) => (s?.phone.open && isDown(s, vol) ? true : null),
    "the volume key held from the left view",
    { guest: 10000 },
  ).catch(() => false);
  await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: at.x, y: at.y, button: "left", clickCount: 1 });
  await untilMachine(p, (s) => (s?.phone.open && !isDown(s, vol) ? true : null), "the key up", { guest: 10000 });
  // the View button's keys are its own: a digit typed on it is not the phone's; Escape gives the keyboard back
  await p.eval(`document.querySelector("[data-stage-view]")?.focus()`);
  const digit = { code: "Digit5", key: "5", text: "5", windowsVirtualKeyCode: 53 };
  await p.key(digit, true);
  await sleep(300);
  const typed = isDown(await state(p), "5");
  await p.key(digit, false);
  const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
  await p.key(esc, true);
  await p.key(esc, false);
  r.view_keys = {
    digit_not_the_phones: !typed,
    escape_to_the_stage: await p.eval(`document.activeElement?.hasAttribute("data-phone-keys") === true`),
  };
  // the look changed and back: to the phone's built-in photo, "Phone photo" or named by its title where there are
  // several (the 6220's: "Phone photo — Dark grey")
  const builtIn = await builtInPhotoName(p);
  await chooseSkin(p, builtIn);
  r.other = await until(
    async () => {
      const s = await shownViews(p);
      return s && s.skin !== "e2e-skin/main" ? s : null;
    },
    20000,
    "the built-in photo",
  );
  await chooseSkin(p, "Phone photo — installed");
  r.again = await until(
    async () => {
      const s = await shownViews(p);
      return s?.skin === "e2e-skin/main" && s.views.length === 3 ? s : null;
    },
    20000,
    "the installed skin's views again",
  );
  // stopped and started: the choice kept
  await restart();
  r.kept = await until(
    async () => {
      const s = await shownViews(p);
      return s?.skin === "e2e-skin/main" && s.views.length === 3 ? s : null;
    },
    60000,
    "the skin and its views kept",
  ).catch(() => null);
  if (r.kept === null) {
    const st = (await state(p)).phone;
    r.not_kept = { shown: await shownViews(p), skin: st.skin, views: st.views };
  }
  r.ok =
    r.views_offered !== null &&
    ["front", "back", "left"].every((v) => r.views_offered.includes(v)) &&
    r.view_outside === true &&
    JSON.stringify(r.ticked.views) === JSON.stringify(["left", "front", "back"]) &&
    JSON.stringify(r.saved) === JSON.stringify(["front", "back", "left"]) &&
    r.copy !== null &&
    r.side_key === true &&
    r.view_keys.digit_not_the_phones &&
    r.view_keys.escape_to_the_stage &&
    r.other.views.length === 1 &&
    r.kept !== null;
  return r;
}

/** After the package is removed from the phone (stopped, then removed): the phone started by `start()` shows its
 *  default skin, and the hint line says once that the skin its options name is missing. Returns what it found. */
export async function removedSkin(p, start) {
  const [, said] = await Promise.all([
    start(),
    until(
      async () => {
        const n = (await state(p))?.notice?.text ?? "";
        return n.startsWith("Showing ") && n.endsWith(": skin e2e-skin/main missing") ? n : null;
      },
      120000,
      "the notice of the skin not installed",
    ).catch(() => null),
  ]);
  const shown = await until(
    async () => {
      const s = await shownViews(p);
      return s && s.skin !== null && s.skin !== "e2e-skin/main" ? s : null;
    },
    30000,
    "the phone on its default skin",
  ).catch(() => null);
  const s = await state(p);
  return { said, shown, options_skin: s.phone.skin, ok: said !== null && shown !== null && s.phone.photo === true };
}

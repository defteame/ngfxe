// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `rock` and `rock-phone` scenes: the navigation key rocked by one finger, or the mouse, without lifting.
//
// `rock`, on the demo core (its phone with a small stick, `nav=stick`; its photo phone's pad has no middle key), by the
// DevTools' touch in an iPhone's, an Android's and a tablet's window and by the mouse in a desktop's: each direction
// from the middle; a circle through all four; a finger that leaves the key and the phone; a tap and a hold of the
// middle; a rock from beside it; a touch the browser takes; a pinch; a phone larger than the stage, which must not
// scroll; the smallest phone; the choice switched off and on in Configuration. The keys are read as the page draws them
// and as the core counts them (each press and release one edge), so a press too many shows.
//
// `rock-phone`, on a die: the same key on a real phone, its photo and drawn, the machine stopped while the finger rocks
// (the slowest a machine can be), which then takes the presses one by one in their order; and `--walk yes`, what the
// phone itself does of a tap in the key's middle, a tap on each direction (down in a list, whose bar moves one line) and
// a held middle, the choice on and off alike. `--notice KEY`: the phone's camera opened by KEY from its idle screen; the
// page's word that this computer has none moves no key at any width, and leaves free every key but the power key, and the
// display's lowest line, where the soft keys are named. `--held NAME` with it: a key held as the notice comes stays down,
// and is up as the finger or the mouse's button lifts, from the notice's place too; the notice is seen after that.
//
// `--shots DIR`: each direction held, and the choice's row. A real phone's pictures show its screen: they stay outside
// the repository. The page, the die's import and the options are the harness's (e2e.mjs's `page`, `importDie`, `opt`).
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { askOver, CAMERA_MS, openCamera, SAID_MS, sayAgain, WINDOWS } from "./asks.mjs";
import {
  altShift,
  drawnDown,
  guestMs,
  guestWait,
  isDown,
  keyCentre,
  KEYS,
  makePhone,
  menuSection,
  middleShape,
  otherShape,
  powerOn,
  pressPhone,
  runFor,
  screen,
  settledCentre,
  sizeFit,
  sizeStep,
  state,
} from "./drive.mjs";
import { toGeneric } from "./fingers.mjs";
import { ANDROID, fingerAt, groundPoint, IPHONE, sheetAway } from "./haptics.mjs";

const DIRECTIONS = { up: [0, -1], right: [1, 0], down: [0, 1], left: [-1, 0] };

/** The windows (`--devices iphone,android,tablet,desktop`): a finger's, and the mouse's on the desktop. */
const DEVICES = [
  { id: "iphone", viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true }, preload: IPHONE },
  { id: "android", viewport: { width: 412, height: 915, deviceScaleFactor: 2.625, mobile: true }, preload: ANDROID },
  { id: "tablet", viewport: { width: 820, height: 1180, deviceScaleFactor: 2, mobile: true }, preload: IPHONE },
  { id: "desktop", viewport: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false }, preload: null },
];

/** The page keeps every change of the keys drawn down from now on (`seen`): the names at once, joined; "" for none. */
const WATCH = `(() => {
  window.__rock?.stop();
  const phone = document.querySelector("[data-phone-keys]");
  const now = () => [...new Set([...phone.querySelectorAll("[data-key][data-down]")].map((e) => e.dataset.key))].sort().join("+");
  const seen = [];
  let last = now();
  const watch = new MutationObserver(() => { const n = now(); if (n !== last) seen.push(n); last = n; });
  watch.observe(phone, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-down"] });
  window.__rock = { seen, stop: () => watch.disconnect() };
})()`;

/** What a pointer changed: the core's key edges, the keys the machine has down, the page's zoom, the stage's scroll, and
 *  what was felt (Android's vibrations, an iPhone's clicks on the switch). */
const facts = (p) =>
  p.eval(`(() => {
    const s = window.__ngfxe.state();
    const g = document.querySelector("[data-phone-scroll]");
    return {
      edges: s.core?.keyEdges ?? null,
      down: s.phone.keys_down.map((k) => s.phone.names[k]).join("+"),
      zoom: visualViewport?.scale ?? 1,
      scroll: g ? g.scrollLeft + g.scrollTop : 0,
      page: scrollX + scrollY,
      vibrate: window.__feel?.vibrate.length ?? 0,
      switches: window.__feel?.clicks.filter((c) => c.switch).length ?? 0,
    };
  })()`);

/** One finger, or the mouse, on the page: its down, its moves (a step each 12 ms, as a screen reports them) and its
 *  end. */
function pointer(p, mouse) {
  let at = null;
  const touch = (type, points) => p.send("Input.dispatchTouchEvent", { type, touchPoints: points });
  const click = (type, buttons) =>
    p.send("Input.dispatchMouseEvent", { type, x: at.x, y: at.y, button: "left", buttons, clickCount: 1 });
  return {
    async down(x, y) {
      at = { x, y };
      if (!mouse) return touch("touchStart", [fingerAt(x, y)]);
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
      return click("mousePressed", 1);
    },
    async to(x, y, steps = 5) {
      const from = at;
      for (let i = 1; i <= steps; i++) {
        at = { x: from.x + ((x - from.x) * i) / steps, y: from.y + ((y - from.y) * i) / steps };
        if (mouse) await click("mouseMoved", 1);
        else await touch("touchMove", [fingerAt(at.x, at.y)]);
        await sleep(12);
      }
    },
    async up() {
      if (mouse) await click("mouseReleased", 0);
      else await touch("touchEnd", []);
    },
    cancel: () => touch("touchCancel", []),
    where: () => at,
  };
}

/** The keys drawn down once they are `want` alone, else what they were after 3 s. */
async function drawnIs(p, want) {
  let last = null;
  const ok = await until(
    async () => {
      last = (await drawnDown(p)).replaceAll(" ", "+");
      return last === want ? true : null;
    },
    3000,
    `${want || "nothing"} drawn down`,
  ).catch(() => false);
  return ok ? null : last;
}

/** A picture of the window. */
async function shot(p, dir, name) {
  if (!dir) return;
  const { data } = await p.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(dir, `${name}.png`), Buffer.from(data, "base64"));
}

/** The navigation key's middle: between the outer edges of its directions. */
async function middleOf(p) {
  const k = {};
  for (const d of Object.keys(DIRECTIONS)) k[d] = await keyCentre(p, d);
  const x = (k.left.x - k.left.w / 2 + k.right.x + k.right.w / 2) / 2;
  const y = (k.up.y - k.up.h / 2 + k.down.y + k.down.h / 2) / 2;
  return {
    x,
    y,
    w: k.right.x + k.right.w / 2 - k.left.x + k.left.w / 2,
    h: k.down.y - k.up.y + (k.down.h + k.up.h) / 2,
  };
}

/** The middle once the phone stands still. */
async function stillMiddle(p) {
  let was = await middleOf(p);
  return until(
    async () => {
      await sleep(150);
      const c = await middleOf(p);
      const still = Math.hypot(c.x - was.x, c.y - was.y) < 0.5;
      was = c;
      return still ? c : null;
    },
    10000,
    "the phone standing still",
  );
}

/** Each direction in turn from the key's middle, 30 px out, and let go there: drawn down alone while it is held, two
 *  edges each, a picture of each. */
async function eachDirection(p, by, { shots, name }) {
  let c = null;
  const wrong = [];
  for (const [d, [dx, dy]] of Object.entries(DIRECTIONS)) {
    c = await stillMiddle(p);
    const before = await facts(p);
    await by.down(c.x, c.y);
    await by.to(c.x + dx * 30, c.y + dy * 30);
    const held = await drawnIs(p, d);
    // the key's own fade in, then the picture
    await sleep(200);
    await shot(p, shots, `${name}-${d}`);
    await by.up();
    const after = await drawnIs(p, "");
    await sleep(60);
    const z = await facts(p);
    if (held !== null || after !== null || (before.edges !== null && z.edges - before.edges !== 2))
      wrong.push({ d, held, after, edges: z.edges - before.edges });
  }
  return { wrong, size: [Math.round(c.w), Math.round(c.h)] };
}

/** The keys drawn down in turn while `path` runs, and what changed over it. */
async function watched(p, path) {
  await p.eval(WATCH);
  const before = await facts(p);
  await path();
  await sleep(250);
  const after = await facts(p);
  const seen = await p.eval("window.__rock.seen");
  return {
    seen: seen.join(" ").trim().split(/\s+/).join(" "),
    edges: after.edges - before.edges,
    vibrate: after.vibrate - before.vibrate,
    switches: after.switches - before.switches,
    down: after.down,
    zoom: after.zoom,
    scrolled: after.scroll - before.scroll,
    page: after.page - before.page,
  };
}

/** The choice in Configuration, brought into view: its box's centre. */
async function choice(p) {
  await menuSection(p, "config");
  await p.eval(`document.querySelector('[data-config-row="nav_slide"]')?.scrollIntoView({ block: "center" })`);
  return settledCentre(p, '[data-option="nav_slide"]');
}

export async function rockScene({ page, url, devices: ids, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const results = [];
  const all = [];
  for (const dev of DEVICES.filter((d) => ids.includes(d.id))) {
    const at = new URL(url);
    at.search = "?core=demo&nav=stick";
    const { b, p, errors } = await page({ viewport: dev.viewport, at: at.href, preload: dev.preload });
    const mouse = !dev.viewport.mobile;
    const by = pointer(p, mouse);
    const rows = [];
    const row = (name, ok, more = {}) => rows.push({ row: name, ok: !!ok, ...(ok ? {} : more) });
    try {
      const image = (await state(p)).firmwareImages.find((i) => i.product === "AB-12" && i.why === null);
      if (!image) throw new Error("the demo core has no plain phone");
      await makePhone(p, image);
      await powerOn(p);
      await sleep(500);
      const feel = (n) => (dev.id === "android" ? { vibrate: n, switches: 0 } : { vibrate: 0, switches: 0 });
      const is = (r, want) => Object.entries(want).every(([k, v]) => r[k] === v);
      const still = { down: "", zoom: 1, scrolled: 0, page: 0 };

      const four = await eachDirection(p, by, { shots, name: `rock-${dev.id}-${dev.viewport.width}` });
      row("each direction from the middle", four.wrong.length === 0, four);

      const c = await middleOf(p);
      // round once at 40 px, from the right through down, without lifting
      let r = await watched(p, async () => {
        await by.down(c.x, c.y);
        for (let a = 0; a <= 360; a += 10)
          await by.to(c.x + 40 * Math.cos((a * Math.PI) / 180), c.y + 40 * Math.sin((a * Math.PI) / 180), 1);
        await by.up();
      });
      row(
        "a circle: the four in turn, one at a time",
        is(r, { seen: "right down left up right", edges: 10, ...feel(5), ...still }),
        r,
      );

      // off the key and the phone to the window's corner, and back to the middle, where nothing is held
      r = await watched(p, async () => {
        await by.down(c.x, c.y);
        await by.to(c.x - 40, c.y);
        await by.to(6, c.y + 20, 12);
        await sleep(300);
        await by.to(c.x, c.y, 12);
        await sleep(600);
        await by.up();
      });
      row("off the phone and back: held on, then nothing", is(r, { seen: "left", edges: 2, ...feel(1), ...still }), r);

      // the middle: tapped, then held, then rocked out of a hold
      r = await watched(p, async () => {
        await by.down(c.x, c.y);
        await sleep(60);
        await by.up();
      });
      const tick = dev.id === "android" ? { vibrate: 1 } : mouse ? { vibrate: 0, switches: 0 } : { switches: 1 };
      row("a tap in the middle", is(r, { seen: "select", edges: 2, ...tick, ...still }), r);
      r = await watched(p, async () => {
        await by.down(c.x, c.y);
        await sleep(700);
        r = await facts(p);
        await by.to(c.x, c.y + 30);
        await sleep(100);
        await by.up();
      });
      row("a held middle, then a rock", is(r, { seen: "select down", edges: 4, ...still }), r);

      if (!mouse) {
        // the browser takes the touch
        r = await watched(p, async () => {
          await by.down(c.x, c.y);
          await by.to(c.x + 30, c.y);
          await by.cancel();
        });
        row("a touch taken by the browser lets go", is(r, { seen: "right", edges: 2, ...still }), r);
        // a second finger off the keys: a pinch, which lets go; the first finger's moves press nothing more
        const ground = await groundPoint(p);
        r = await watched(p, async () => {
          const touch = (type, points) => p.send("Input.dispatchTouchEvent", { type, touchPoints: points });
          const [one, two] = [fingerAt(c.x, c.y - 30, 0), fingerAt(ground.x, ground.y, 1)];
          await by.down(c.x, c.y);
          await by.to(c.x, c.y - 30);
          await touch("touchStart", [one, two]);
          await sleep(60);
          await touch("touchMove", [fingerAt(c.x + 4, c.y - 34, 0), two]);
          await touch("touchEnd", [two]);
          await touch("touchEnd", []);
        });
        row("a second finger off the keys lets go", is(r, { seen: "up", edges: 2, down: "" }), r);
      } else {
        // a direction to the opposite one, by the mouse, and the hint line's words with it
        const left = await settledCentre(p, '[data-phone-keys] [data-key="left"]');
        r = await watched(p, async () => {
          await by.down(left.x, left.y);
          await by.to(left.x + 80, left.y, 10);
          await sleep(100);
          await by.up();
        });
        row("left to right without letting the button go", is(r, { seen: "left right", edges: 4, ...still }), r);
      }

      // larger than the stage, which scrolls: a finger there rocks and scrolls nothing
      const fit = (await state(p)).phone.scale;
      const overflows = () =>
        p.eval(
          `(() => { const s = document.querySelector("[data-phone-scroll]"); return s.scrollHeight > s.clientHeight + 40 || s.scrollWidth > s.clientWidth + 40; })()`,
        );
      for (let i = 0; i < 6 && !(await overflows()); i++) {
        await sizeStep(p, "Larger");
        await sleep(400);
      }
      await p.eval(
        `document.querySelector('[data-phone-keys] [data-key="select"]').scrollIntoView({ block: "center", inline: "center" })`,
      );
      await sleep(300);
      const big = await middleOf(p);
      r = await watched(p, async () => {
        await by.down(big.x, big.y);
        await by.to(big.x, big.y - 90, 10);
        await by.to(big.x + 60, big.y, 10);
        await sleep(150);
        await by.up();
      });
      row(
        "larger than the stage: rocked, not scrolled",
        (await overflows()) && is(r, { seen: "up right", edges: 4, ...still }),
        r,
      );

      // as small as it gets
      while ((await state(p)).phone.scale > 1) {
        const was = (await state(p)).phone.scale;
        await sizeStep(p, "Smaller");
        await until(async () => ((await state(p)).phone.scale < was ? true : null), 5000, "a smaller phone");
        await sleep(300);
      }
      const tiny = await eachDirection(p, by, { shots, name: `rock-${dev.id}-smallest` });
      row("the smallest phone: each direction", tiny.wrong.length === 0, tiny);
      // at Fit again, which may be between two sizes: a step larger goes past it
      await sizeFit(p);
      await sleep(300);

      // the choice: on, off by a click, and the keys as they were before it
      const box = await choice(p);
      const words = await p.eval(`(() => {
        const e = document.querySelector('[data-config-row="nav_slide"]');
        const c = e.querySelector('[data-option="nav_slide"]');
        return { row: e.innerText.replace(/\\s+/g, " ").trim(), on: c.getAttribute("aria-checked") };
      })()`);
      await shot(p, shots, `rock-${dev.id}-choice`);
      await p.click(box.x, box.y);
      await sleep(200);
      const kept = await p.eval(`localStorage.getItem("ngfxe.nav.slide")`);
      if (!mouse || dev.viewport.width < 1000) await sheetAway(p);
      await sleep(400);
      const m = await middleOf(p);
      r = await watched(p, async () => {
        await by.down(m.x, m.y);
        await sleep(100);
        await by.to(m.x + 40, m.y);
        await sleep(200);
        await by.up();
      });
      row(
        "switched off: the middle held at once, nothing rocked",
        words.on === "true" && kept === "off" && is(r, { seen: "select", edges: 2, ...still }),
        { words, kept, ...r },
      );
      const again = await choice(p);
      await p.click(again.x, again.y);
      if (!mouse || dev.viewport.width < 1000) await sheetAway(p);
      results.push({ device: dev.id, fit, key: four.size, smallest: tiny.size, words: words.row, rows });
      all.push(...errors);
    } finally {
      await b.close();
    }

    // the demo's photo phone: its pad has no middle key
    const {
      b: b2,
      p: q,
      errors: more,
    } = await page({ viewport: dev.viewport, at: `${at.href.split("?")[0]}?core=demo`, preload: dev.preload });
    try {
      const image = (await state(q)).firmwareImages.find((i) => i.product === "CD-34" && i.why === null);
      await makePhone(q, image);
      await powerOn(q);
      await sleep(500);
      const by2 = pointer(q, mouse);
      const c = await middleOf(q);
      const r = await watched(q, async () => {
        await by2.down(c.x, c.y);
        await sleep(600);
        await by2.up();
        await by2.down(c.x, c.y);
        await by2.to(c.x, c.y + 25);
        await sleep(100);
        await by2.up();
      });
      rows.push({
        row: "a pad with no middle key: nothing in its middle, a rock from there",
        ok: r.seen === "down" && r.edges === 2,
        ...(r.seen === "down" ? {} : r),
      });
      all.push(...more);
    } finally {
      await b2.close();
    }
  }
  return {
    ok: all.length === 0 && results.length > 0 && results.every((d) => d.rows.every((r) => r.ok)),
    devices: results,
    errors: all,
  };
}

/** Up, right and down in one gesture of a quarter of a second while the machine stands still, which then runs 10 ms at
 *  a time: the keys it has down in turn, each alone, with its time down. */
async function stoppedMachine(p) {
  const by = pointer(p, false);
  const c = await middleOf(p);
  // the presses before it done in the machine too: a tap's least hold and the gap after it, late on a loaded host
  await guestWait(p, await guestMs(p), 300);
  await runFor(p, 0);
  await by.down(c.x, c.y);
  await by.to(c.x, c.y - 25, 4);
  await by.to(c.x + 25, c.y, 4);
  await by.to(c.x, c.y + 25, 4);
  await by.up();
  const seen = [];
  // each look shows the 10 ms before it
  let from = (await state(p)).phone.guest_ms;
  for (let i = 0; i < 60; i++) {
    const s = await runFor(p, 10);
    const down = Object.keys(DIRECTIONS)
      .concat("select")
      .filter((k) => isDown(s, k))
      .join("+");
    if (seen.at(-1)?.down !== down) seen.push({ down, from });
    from = s.phone.guest_ms;
    seen.at(-1).ms = from - seen.at(-1).from;
  }
  return seen.map(({ down, ms }) => ({ down, ms }));
}

/** A finger that came down on a direction beside a small stick's middle, as a fingertip does: a rock across the middle
 *  presses the direction it goes to alone, a tap the direction it is on. Null where no direction begins so near. */
async function besideMiddle(p) {
  const by = pointer(p, false);
  const m = await middleOf(p);
  const up = (await state(p)).phone.names.indexOf("up");
  let off = 0;
  for (let d = 8; d <= 15 && off === 0; d++) {
    if ((await p.eval(`window.__ngfxe.touch(${m.x}, ${m.y - d}, 9)`)) === up) off = d;
  }
  if (off === 0) return null;
  const rock = await watched(p, async () => {
    await by.down(m.x, m.y - off);
    await by.to(m.x, m.y - off + 28, 4);
    await sleep(100);
    await by.up();
  });
  const tap = await watched(p, async () => {
    await by.down(m.x, m.y - off);
    await sleep(50);
    await by.up();
  });
  return { ok: rock.seen === "down" && tap.seen === "up", off, rock: rock.seen, tap: tap.seen };
}

/** How long the operator's settings are waited for after the start, ms of the machine's time. */
const SETTINGS_MS = 60000;

/** Whether two pictures of the phone's screen are of other shapes. */
const other = (a, b) => otherShape(...[a, b].map((t) => pngPixels(Buffer.from(t, "base64"))));

/** The operator's settings, which a phone shows once, a while into its first rest at its idle screen, are up: left with
 *  the next red key, they interrupt nothing after it. */
async function settingsCome(p) {
  const settle = async (ms) => guestWait(p, await guestMs(p), ms);
  await settle(3000);
  const first = await screen(p);
  const end = (await guestMs(p)) + SETTINGS_MS;
  while ((await guestMs(p)) < end && !other(first, await screen(p))) await settle(500);
  await settle(3000);
}

/** How many lines the bar of a list moved down from one picture of the screen to the next: the rows whose middle colour
 *  changed are lighter where the bar was and darker where it is, a bar's height each. 0 where it did not move down, or
 *  where the pictures differ otherwise. */
function barDown(from, to) {
  const [a, b] = [from, to].map((t) => pngPixels(Buffer.from(t, "base64")));
  // a row's middle colour is its ground's, whatever is written on it; the scroll bar at the right left out
  const [x0, x1] = [Math.ceil(a.w * 0.05), Math.floor(a.w * 0.9)];
  const ground = ({ w, px }, y) => {
    const row = Float64Array.from({ length: x1 - x0 }, (_, i) => {
      const at = (y * w + x0 + i) * 4;
      return 0.299 * px[at] + 0.587 * px[at + 1] + 0.114 * px[at + 2];
    }).sort();
    return row[row.length >> 1];
  };
  // the runs of rows that went one way, a stroke of a letter as wide as half the row (a few rows) taken for none
  const least = Math.ceil(a.h * 0.03);
  const runs = [];
  for (let y = 0; y < a.h; y++) {
    const d = ground(b, y) - ground(a, y);
    const way = d > 20 ? 1 : d < -20 ? -1 : 0;
    const last = runs.at(-1);
    if (last?.way === way) last.to = y;
    else runs.push({ way, from: y, to: y });
  }
  const bars = [];
  for (const r of runs) {
    if (r.way === 0 || r.to - r.from + 1 < least) continue;
    const last = bars.at(-1);
    if (last?.way === r.way && r.from - last.to <= least) last.to = r.to;
    else bars.push(r);
  }
  const [gone, come] = bars;
  if (bars.length !== 2 || gone.way !== 1 || come.way !== -1) return 0;
  return Math.round((come.from - gone.from) / (gone.to - gone.from + 1));
}

/** What the phone itself does of a finger on its navigation key, from its idle screen, the choice on and then off: a tap
 *  on up, left and right; a tap on down in the list of Contacts (the right soft key's), which moves its bar one line;
 *  where the key has a middle key, a tap and a long hold of it, and a walk by both (the middle, down twice, the middle).
 *  The two screens 3 s after each must match, and each must have left the idle screen. A key with no middle key does
 *  nothing for a tap there with the choice on. */
async function walk(p, shots) {
  const by = pointer(p, false);
  const names = (await state(p)).phone.names;
  const five = names.includes("select") && (await keyCentre(p, "select")) !== null;
  const c = await middleOf(p);
  const settle = async (ms) => guestWait(p, await guestMs(p), ms);
  const press = async (at, ms = 80) => {
    await by.down(at.x, at.y);
    await sleep(ms);
    await by.up();
    await settle(700);
  };
  const at = {};
  for (const d of Object.keys(DIRECTIONS)) at[d] = await keyCentre(p, d);
  const middle = five ? await keyCentre(p, "select") : c;
  let list = null;
  const lines = [];
  const tries = {
    ...Object.fromEntries(["up", "right", "left"].map((d) => [d, () => press(at[d])])),
    "down in a list": async () => {
      await pressPhone(p, "rsk");
      await settle(1500);
      list = await screen(p);
      await press(at.down);
    },
    middle: () => press(middle),
    ...(five
      ? {
          "middle held": () => press(middle, 3000),
          "middle, down twice, middle": async () => {
            for (const k of [middle, at.down, at.down, middle]) await press(k);
          },
        }
      : {}),
  };
  const idle = async () => {
    await pressPhone(p, "end");
    await pressPhone(p, "end");
    await settle(1500);
  };
  await settingsCome(p);
  const pictures = {};
  const wrong = [];
  for (const on of [true, false]) {
    if (!on) {
      const box = await choice(p);
      await p.click(box.x, box.y);
      await sheetAway(p);
      await sleep(400);
      if ((await p.eval(`localStorage.getItem("ngfxe.nav.slide")`)) !== "off") throw new Error("the choice stayed on");
    }
    await idle();
    const rest = await screen(p);
    for (const [name, go] of Object.entries(tries)) {
      await go();
      await settle(2500);
      const png = await screen(p);
      (pictures[name] ??= []).push(png);
      const moved = other(rest, png);
      // the middle of a key with no middle key is the nearest direction's with the choice off
      if (moved === (name === "middle" && !five && on)) wrong.push({ name, on, moved });
      if (name === "down in a list") {
        lines.push(barDown(list, png));
        if (lines.at(-1) !== 1) wrong.push({ name, on, lines: lines.at(-1) });
        if (shots) writeFileSync(join(shots, `walk-list-${on ? "on" : "off"}.png`), Buffer.from(list, "base64"));
      }
      if (shots) {
        const file = `walk-${name.replaceAll(/[ ,]+/g, "-")}-${on ? "on" : "off"}.png`;
        writeFileSync(join(shots, file), Buffer.from(png, "base64"));
      }
      await idle();
    }
  }
  for (const [name, [a, z]] of Object.entries(pictures)) {
    if (name === "middle" && !five) continue;
    const [x, y] = [a, z].map((t) => pngPixels(Buffer.from(t, "base64")));
    if (!middleShape(x) || !middleShape(y) || otherShape(x, y)) wrong.push({ name, same: false });
  }
  return { ok: wrong.length === 0, five, tries: Object.keys(tries), lines, wrong };
}

/** What the page says as a phone opens its camera and the computer has none (`key`, pressed until it has: S60 asks for
 *  the time and the date before its first idle screen): in every window of `widths` it stands in the strip at the
 *  stage's foot, over no key and no display once the phone has made what room it has to, its words whole, 80 px high at
 *  most at 390 px; after eight seconds it has folded into the camera's sign in the bar, which stays, and the phone
 *  stands where it does without it. A computer with a camera asks for it instead: the same in other words. Then `held`
 *  as it comes, where named (`heldAsItComes`). */
async function noticeOver(p, key, widths, { shots, name, held }) {
  await openCamera(p, key);
  const said = await until(async () => (await askOver(p)).said, 10000, "what is said of the camera");
  const look = async () => {
    await stillMiddle(p);
    return askOver(p);
  };
  const folded = () =>
    until(async () => (await askOver(p)).card === null || null, SAID_MS + 4000, "what is said of the camera folded");
  const windows = [];
  const noticed = {};
  for (const w of widths) {
    await folded();
    await p.send("Emulation.setDeviceMetricsOverride", WINDOWS[w]);
    await sleep(600);
    const before = await look();
    await sayAgain(p, "camera");
    await sleep(1200);
    const a = await look();
    noticed[w] = a;
    await shot(p, shots, `${name}-notice-${w}`);
    await folded();
    await sleep(1200);
    const z = await look();
    const back = ["x", "y", "w", "h"].every((k) => Math.abs(before.phone[k] - z.phone[k]) <= 0.5);
    const gave = ["x", "y", "w", "h"].some((k) => Math.abs(before.phone[k] - a.phone[k]) > 0.5);
    const ok =
      a.stands.join(" ") === "camera" &&
      a.foot &&
      a.covered.length === 0 &&
      !a.shown &&
      a.whole &&
      a.cut.length === 0 &&
      z.signs.camera !== null &&
      back &&
      (w !== "390" || a.card.h <= 80);
    windows.push({
      width: Number(w),
      ok,
      gave,
      back,
      sign: z.signs.camera,
      covered: a.covered,
      shown: a.shown,
      whole: a.whole,
      foot: a.foot,
      cut: a.cut,
      wide: Math.round(a.card.w),
      high: Math.round(a.card.h),
    });
  }
  const kept = held === null ? null : await heldAsItComes(p, key, held, noticed[390], { shots, name });
  return { ok: windows.every((w) => w.ok) && kept?.ok !== false, said, windows, ...(kept ? { held: kept } : {}) };
}

/** How long after a lift the machine may still have the key down, ms of its own time: its least hold, and the page's next
 *  look at it. */
const LIFTED_MS = 600;

/** How long a key is held on once the notice has come, ms: longer than the page lets pass after a press before it moves
 *  the phone (`QUIET_MS`). */
const HELD_ON_MS = 1500;

/** A key (`held`) that is held as the notice comes, in a phone's window: Up or whichever key opens the camera (`opens`)
 *  tapped, then `held` pressed. The notice is not seen while the key is held, longer than the page waits after a press:
 *  the phone has made no room for it. The key stays down, and is up as the finger lifts from it, as it lifts from the
 *  notice's place it slid onto, and as the mouse's button does there. Then the notice is seen, in that place, over no key
 *  and no display. */
async function heldAsItComes(p, opens, held, notice, { shots, name: product }) {
  await p.send("Emulation.setDeviceMetricsOverride", WINDOWS[390]);
  await sleep(600);
  await stillMiddle(p);
  const at = await keyCentre(p, held);
  const { card } = notice;
  // on the notice's edge, where no button is
  const onIt = { x: card.x + 3, y: card.y + card.h / 2 };
  const shown = () => p.eval(`document.querySelector('[data-media-ask="camera"]') !== null`);
  const seen = () =>
    p.eval(`(() => {
      const e = document.querySelector('[data-media-ask="camera"]');
      return e !== null && getComputedStyle(e).visibility === "visible";
    })()`);
  const downNow = async () => [await drawnDown(p), (await facts(p)).down].join(" / ");
  const both = `${held} / ${held}`;
  // said as the phone leaves its camera, it is said again as it opens it the next time
  const leave = async () => {
    if ((await state(p)).live.in_use?.camera) await sayAgain(p, "camera").catch(() => undefined);
    await pressPhone(p, "end");
  };
  await leave();
  await settingsCome(p);
  const tries = [];
  for (const { by: name, mouse, to } of [
    { by: "a finger lifted from the key", mouse: false, to: null },
    { by: "a finger lifted from the notice's place", mouse: false, to: onIt },
    { by: "the mouse, let go on the notice's place", mouse: true, to: onIt },
  ]) {
    const from = await guestMs(p);
    do {
      if ((await guestMs(p)) - from > CAMERA_MS) throw new Error("the phone left its camera on");
      await leave();
      await guestWait(p, await guestMs(p), 2000);
    } while ((await state(p)).live.in_use?.camera || (await shown()));
    const open = await keyCentre(p, opens);
    const [tap, by] = [pointer(p, false), pointer(p, mouse)];
    await tap.down(open.x, open.y);
    await sleep(80);
    await tap.up();
    await by.down(at.x, at.y);
    const early = await shown();
    const pressed = await drawnIs(p, held);
    const came = await until(async () => ((await shown()) ? true : null), 60000, "the notice").catch(() => false);
    await sleep(HELD_ON_MS);
    await shot(p, shots, `${product}-held-${tries.length + 1}`);
    const over = (x, y) =>
      p.eval(`document.elementFromPoint(${x}, ${y})?.closest('[data-media-ask="camera"]') != null`);
    const unseen = [!(await seen()) && !(await over(at.x, at.y))];
    const kept = [await downNow()];
    if (to) {
      await by.to(to.x, to.y);
      await sleep(300);
      kept.push(await downNow());
      unseen.push(!(await seen()) && !(await over(to.x, to.y)));
    }
    const lifted = await guestMs(p);
    await by.up();
    let s = null;
    const up = await until(
      async () => {
        s = await state(p);
        return isDown(s, held) ? null : true;
      },
      10000,
      `${held} up in the machine`,
    ).catch(() => false);
    const ms = Math.round(s.phone.guest_ms - lifted);
    const drawn = await drawnIs(p, "");
    // let go, and seen where the pointer let go of the key
    const after = await until(async () => ((await seen()) ? true : null), 5000, "the notice seen").catch(() => false);
    await stillMiddle(p);
    const there = await over(onIt.x, onIt.y);
    const { covered, shown: display } = await askOver(p);
    const ok =
      came &&
      !early &&
      pressed === null &&
      unseen.every(Boolean) &&
      kept.every((k) => k === both) &&
      up &&
      ms <= LIFTED_MS &&
      drawn === null &&
      after &&
      there &&
      covered.length === 0 &&
      !display;
    const stood = { after, there, covered, display };
    tries.push({ by: name, ok, early, came, unseen, kept, up, ms, ...stood, ...(drawn === null ? {} : { drawn }) });
    // a key that hangs is let go for the next try: the window left lets go of every key
    if (!up) await p.eval(`window.dispatchEvent(new Event("blur"))`);
  }
  return { ok: tries.every((t) => t.ok), key: held, tries };
}

export async function rockPhone({ page, importDie, steps, opt }) {
  const shots = opt("--shots", null);
  if (shots) mkdirSync(shots, { recursive: true });
  const out = { ok: true, windows: [] };
  const errors = [];
  for (const w of opt("--widths", "390").split(",").filter(Boolean)) {
    // Up opens the camera of some, and the page says that there is none: the phone stands still under the finger
    const { b, p, errors: said } = await page({ viewport: WINDOWS[w], preload: IPHONE });
    try {
      await importDie(p);
      await powerOn(p, 1);
      const { phone, phones } = await state(p);
      const stick = phone.nav === "stick";
      const product = phones.find((x) => x.key === phone.key)?.product ?? "phone";
      for (const look of ["photo", "drawn"]) {
        if (look === "drawn" && !(await toGeneric(p))) continue;
        await sleep(600);
        const r = await eachDirection(p, pointer(p, false), { shots, name: `rock-${product}-${look}-${w}` });
        const beside = stick ? await besideMiddle(p) : null;
        const slow = w === "390" ? await stoppedMachine(p) : null;
        const order = slow
          ?.map((s) => s.down)
          .filter((d) => d !== "")
          .join(" ");
        const ok =
          r.wrong.length === 0 &&
          beside?.ok !== false &&
          (slow === null || (order === "up right down" && slow.every((s) => s.down === "" || s.ms >= 50)));
        if (!ok) out.ok = false;
        out.windows.push({
          width: Number(w),
          look,
          ok,
          ...r,
          ...(beside ? { beside } : {}),
          ...(slow ? { stopped: slow } : {}),
        });
        // the machine running again
        if (slow) await altShift(p, KEYS.p);
      }
      errors.push(...said);
    } finally {
      await b.close();
    }
  }
  if (opt("--walk", null) !== null) {
    const { b, p, errors: said } = await page({ viewport: WINDOWS[390], preload: IPHONE });
    try {
      await importDie(p);
      await powerOn(p, steps);
      out.walk = await walk(p, shots);
      if (!out.walk.ok) out.ok = false;
      errors.push(...said);
    } finally {
      await b.close();
    }
  }
  const opens = opt("--notice", null);
  if (opens !== null) {
    const { b, p, errors: said } = await page({ viewport: WINDOWS[390], preload: IPHONE });
    try {
      await importDie(p);
      await powerOn(p, 1);
      const { phone, phones } = await state(p);
      const product = phones.find((x) => x.key === phone.key)?.product ?? "phone";
      out.notice = await noticeOver(p, opens, Object.keys(WINDOWS), {
        shots,
        name: product,
        held: opt("--held", null),
      });
      if (!out.notice.ok) out.ok = false;
      errors.push(...said);
    } finally {
      await b.close();
    }
  }
  if (errors.length > 0) out.ok = false;
  return { ...out, errors };
}

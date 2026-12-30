// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `side-sheets` scene, on the demo core: App and View on a page on its side, in a phone's windows as its
// browsers and an installed app have them, with the camera at either end. There each is a panel at the device's foot,
// over the bar, as tall as the page. In every section of App, in View, and in what they open:
//
// - `place`: the panel is at the bar's side, as tall as the page, and leaves the phone at least 45 % of the width;
// - `ground`: its head, its tabs and its section run from edge to edge, the section to the foot;
// - `glass`: no control and no word is under the camera, over the home indicator or past the window;
// - `sizes`: a finger finds every control in 44 px, a field in 36, whose words under it may have a link of that size;
// - `scrolls`: one part of it scrolls, down alone.
//
// `turns`: open, it stays open as the page is held upright, a sheet at the foot, and on its side again. `closes`: by its
// cross, by a press beside it, by Escape and by a drag to the side it came from.
//
// `opened`: every row of a section that opens a dialog or a menu, the memory card's too, ⋯ and the way home.
//
// `--phones`, `--windows`, `--parts` (`looks`, `closes`, `opened`, `turns`): some of them, by commas; `--scheme light`;
// `--shots DIR`: a picture of each look.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { closeView, menuSection, openView, state } from "./drive.mjs";
import { fingerAt } from "./haptics.mjs";

const PHONES = {
  drawn: { skins: null, name: "Everyday phone" },
  wide: { skins: "wide", name: "Wide phone", lies: true },
  closed: { skins: "communicator", name: "Communicator" },
  open: { skins: "communicator", name: "Communicator", opens: true, lies: true },
};

const notch = { top: 0, right: 59, bottom: 21, left: 59 };
const none = { top: 0, right: 0, bottom: 0, left: 0 };
/** The windows: the camera at the left (90) or at the right (270). `clear`: the browser has the page beside the camera
 *  already, and says the room all the same. */
const WINDOWS = {
  "805x368": { angle: 90, safe: { ...none, left: 59, bottom: 20 }, clear: true },
  "932x366": { angle: 90, safe: notch },
  "932x366r": { angle: 270, safe: notch },
  "932x430": { angle: 90, safe: notch },
  "932x430r": { angle: 270, safe: notch },
  "800x360": { angle: 90, safe: { ...none, left: 32 } },
  "667x331": { angle: 90, safe: none },
};
const STANDS = { width: 430, height: 751, angle: 0, safe: none };
/** The whole screen of an app that has it, held upright: the page turns itself there with what is held on its side. */
const GLASS = { width: 430, height: 932, angle: 0, safe: { ...none, top: 59, bottom: 34 } };
const SECTIONS = ["actions", "files", "config", "snapshots", "status"];

/** What stands open: the box of each part, and of all in it a finger presses. */
const READ = `(() => {
  const all = [...document.querySelectorAll('[data-slot="drawer"], [data-slot="menu-sheet"], [role="dialog"], [role="alertdialog"]')];
  const top = all.filter((e) => e.getClientRects().length > 0).at(-1);
  if (top === undefined) return null;
  // on a page that lies turned in the window: its own directions
  const turned = document.documentElement.dataset.turned;
  const boxOf = (r) =>
    turned === "right"
      ? { x: r.top, y: innerWidth - r.right, w: r.height, h: r.width }
      : turned === "left"
        ? { x: innerHeight - r.bottom, y: r.left, w: r.height, h: r.width }
        : { x: r.left, y: r.top, w: r.width, h: r.height };
  const under = (x, y) =>
    turned === "right"
      ? document.elementFromPoint(innerWidth - y, x)
      : turned === "left"
        ? document.elementFromPoint(y, innerHeight - x)
        : document.elementFromPoint(x, y);
  const box = (e) => boxOf(e.getBoundingClientRect());
  const shown = (e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden";
  const scrollers = [top, ...top.querySelectorAll("*")].filter((e) => {
    const s = getComputedStyle(e);
    return /auto|scroll/.test(s.overflowY + s.overflowX) && (e.scrollHeight > e.clientHeight + 1 || e.scrollWidth > e.clientWidth + 1);
  });
  // what of a box in a part shows inside every box that clips it
  const inSight = (e, r = box(e)) => {
    let [l, t, right, b] = [r.x, r.y, r.x + r.w, r.y + r.h];
    for (let at = e.parentElement; at !== null && at !== document.body; at = at.parentElement) {
      if (getComputedStyle(at).overflow === "visible") continue;
      const o = box(at);
      [l, t, right, b] = [Math.max(l, o.x), Math.max(t, o.y), Math.min(right, o.x + o.w), Math.min(b, o.y + o.h)];
    }
    return { x: l, y: t, w: right - l, h: b - t };
  };
  const controls = [...top.querySelectorAll('button, a[href], input, select, textarea, [role="switch"], [role="tab"], [role="menuitem"], [role="radio"]')]
    .filter((e) => shown(e) && !e.disabled && e.closest("[inert]") === null);
  return {
    kind: top.dataset.menu ?? (top.dataset.viewSheet !== undefined ? "view" : (top.dataset.slot ?? top.getAttribute("role"))),
    title: top.getAttribute("aria-label") ?? document.getElementById(top.getAttribute("aria-labelledby") ?? "")?.textContent ?? "",
    turned: turned ?? null,
    box: box(top),
    parts: Object.fromEntries(
      Object.entries({ head: '[data-slot="panel-header"]', tabs: '[data-slot="tabs-list"]', body: "[data-section-body] > *" })
        .map(([id, s]) => [id, top.querySelector(s)])
        .filter(([, e]) => e !== null)
        .map(([id, e]) => [id, box(e)]),
    ),
    controls: controls.map((e) => {
      const r = box(e);
      const [x, y] = [r.x + r.w / 2, r.y + r.h / 2];
      const own = (at) => at !== null && (e.contains(at) || at.contains(e) && at.closest("label, button, a") !== null || e.closest("label")?.contains(at) === true);
      // how far up and down from its middle a press is still its own
      let [up, down] = [0, 0];
      while (up < 30 && own(under(x, y - up - 1))) up++;
      while (down < 30 && own(under(x, y + down + 1))) down++;
      // a finger's room round it is whole
      const room = inSight(e, { x, y: y - 22, w: 1, h: 44 }).h > 43.5;
      return { field: e.matches("input, textarea"), name: (e.getAttribute("aria-label") ?? e.innerText ?? "").replace(/\\s+/g, " ").trim().slice(0, 30) || e.tagName, ...inSight(e), whole: r.h, finds: room ? up + down + 1 : null };
    }),
    scrollers: scrollers.map((e) => ({ what: e.dataset.menuScroll !== undefined ? "section" : (e.className.toString().slice(0, 40) || e.tagName), across: e.scrollWidth > e.clientWidth + 1, down: e.scrollHeight > e.clientHeight + 1 })),
    rail: (() => { const e = document.querySelector("[data-rail]"); return e === null ? null : { at: e.dataset.rail, ...box(e) }; })(),
  };
})()`;

/** What is wrong with a panel, in a window of this size. */
function wrong(at, held) {
  const bad = [];
  const { box, parts, turned } = at;
  const { angle, clear } = held;
  const side = turned === "left" || (turned === null && angle === 270) ? "left" : "right";
  const [width, height] = turned === null ? [held.width, held.height] : [held.height, held.width];
  const { top, right, bottom, left } = held.safe;
  const safe =
    turned === "right"
      ? { right: bottom, bottom: left, left: top }
      : turned === "left"
        ? { right: top, bottom: right, left: bottom }
        : { right, bottom, left };
  const panel = at.kind === "sheet" || at.kind === "view";
  const near = (a, b) => Math.abs(a - b) <= 1.01;
  if (panel) {
    if (!near(box.y, 0) || !near(box.h, height)) bad.push({ place: "not as tall as the page", box });
    if (!near(side === "right" ? box.x + box.w : box.x, side === "right" ? width : 0)) bad.push({ place: side, box });
    if (box.w > width * 0.551 || box.w < 320) bad.push({ place: "width", w: box.w });
    for (const [id, p] of Object.entries(parts)) if (p.w < box.w - 2.1) bad.push({ ground: id, w: p.w, of: box.w });
    if (parts.body !== undefined && !near(parts.body.y + parts.body.h, height))
      bad.push({ ground: "body ends above the foot" });
  }
  // the camera is at the end across from the device's foot; at the foot is the home indicator, on a page that turned itself
  const [camera, foot] = side === "right" ? [safe.left, safe.right] : [safe.right, safe.left];
  const ends = [clear ? 0 : camera, turned === null ? 0 : foot];
  const [from, to] = side === "right" ? [ends[0], width - ends[1]] : [ends[1], width - ends[0]];
  for (const c of at.controls) {
    if (c.w <= 1 || c.h <= 1) continue;
    if (c.x < from - 0.5 || c.x + c.w > to + 0.5) bad.push({ glass: c.name, x: c.x, w: c.w });
    if (c.y + c.h > height - safe.bottom + 0.5 && c.y < height) bad.push({ glass: c.name, foot: height - c.y - c.h });
    // one cut by the scroller's edge is whole after a scroll
    if (c.h >= c.whole - 0.5 && c.finds !== null && c.finds < (c.field ? 36 : 43))
      bad.push({ sizes: c.name, finds: c.finds });
  }
  if (at.scrollers.filter((s) => s.down).length > 1 || at.scrollers.some((s) => s.across))
    bad.push({ scrolls: at.scrollers });
  return bad;
}

export async function sideSheets({ page, url, opt }) {
  const some = (name, all) => opt(name, null)?.split(",") ?? all;
  const parts = some("--parts", ["looks", "closes", "opened", "turns"]);
  const shots = opt("--shots", null);
  const scheme = opt("--scheme", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const bad = [];
  let looks = 0;
  for (const id of some("--phones", Object.keys(PHONES))) {
    const phone = PHONES[id];
    const at = new URL(url);
    at.search = `?core=demo&still=1&card=songs${phone.skins === null ? "" : `&skins=${phone.skins}`}`;
    const viewport = { width: STANDS.width, height: STANDS.height, deviceScaleFactor: 3, mobile: true };
    const { b, p, errors } = await page({ at: at.href, viewport });
    if (scheme !== null) {
      await p.eval(`localStorage.setItem("ngfxe.theme", ${JSON.stringify(scheme)})`);
      await p.send("Page.reload");
      await sleep(500);
    }
    const hold = async ({ width, height, angle, safe }) => {
      await p.send("Emulation.setSafeAreaInsetsOverride", { insets: safe });
      await p.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: 3,
        mobile: true,
        screenOrientation: { type: angle === 0 ? "portraitPrimary" : "landscapePrimary", angle },
      });
      await sleep(700);
    };
    const shot = async (label) => {
      if (shots === null) return;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `side-${label.replaceAll(/[^a-z0-9]+/gi, "-")}.png`), Buffer.from(data, "base64"));
    };
    /** What is open once it stands still. */
    const settled = async (what) => {
      let was = "";
      return until(
        async () => {
          await sleep(90);
          const now = await p.eval(READ);
          const same = JSON.stringify(now) === was;
          was = JSON.stringify(now);
          return same && now !== null ? now : null;
        },
        8000,
        what,
      );
    };
    const look = async (label, held) => {
      const now = await settled(label);
      looks++;
      await shot(label);
      for (const w of wrong(now, held)) bad.push({ at: label, ...w });
      return now;
    };
    await hold(STANDS);
    await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
    await p.eval(`document.querySelector(${JSON.stringify(`button[aria-label="Start ${phone.name}"]`)}).click()`);
    const runs = async () => {
      const s = await state(p);
      return (s.phone?.open && s.phone.state === "running") || null;
    };
    await until(runs, 20000, "the phone running");
    if (phone.opens) {
      await p.eval(`document.querySelector('[data-pose-switch="open"]')?.click()`);
      await until(async () => (await state(p)).phone.pose === "open" || null, 5000, "the phone open");
    }
    const gone = () => until(async () => (await p.eval(READ)) === null || null, 5000, "nothing open");
    const escape = async () => {
      const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
      await p.key(esc, true);
      await p.key(esc, false);
    };
    /** All of App's sections and View. */
    const both = async (name, held) => {
      for (const s of SECTIONS) {
        await menuSection(p, s);
        await look(name(s), held);
      }
      await escape();
      await gone();
      await openView(p);
      await look(name("view"), held);
      await closeView(p);
      await gone();
    };
    /** All that a section's rows open: each once, looked at and closed. */
    const opened = async (name, held) => {
      const doors = (s) =>
        p.eval(`[...document.querySelectorAll('[data-section-body="${s}"] button:not(:disabled)')]
          .filter((e) => /…$/.test(e.innerText.trim()) || e.getAttribute("aria-haspopup") !== null)
          .map((e) => (e.getAttribute("aria-label") ?? e.innerText).trim())`);
      const press = (s, i) =>
        p.eval(`(() => {
          const e = [...document.querySelectorAll('[data-section-body="${s}"] button:not(:disabled)')]
            .filter((e) => /…$/.test(e.innerText.trim()) || e.getAttribute("aria-haspopup") !== null)[${String(i)}];
          e?.scrollIntoView({ block: "center" });
          e?.click();
        })()`);
      const shut = async () => {
        for (let i = 0; i < 6 && (await p.eval(READ)) !== null; i++) {
          await escape();
          await sleep(350);
        }
        await gone();
      };
      for (const s of SECTIONS) {
        await menuSection(p, s);
        const names = await doors(s);
        for (const [i, door] of names.entries()) {
          await menuSection(p, s);
          await settled(s);
          await press(s, i);
          await sleep(450);
          await look(name(`${s} ${door}`), held);
          await shut();
        }
        await shut();
      }
      await menuSection(p, "actions");
      await p.eval(`document.querySelector("[data-sheet-more]").click()`);
      await sleep(450);
      await look(name("more"), held);
      await shut();
      await menuSection(p, "actions");
      await p.eval(`document.querySelector('[data-menu="sheet"] [data-way-home]').click()`);
      await sleep(450);
      await look(name("stop"), held);
      await shut();
    };
    const say = (win) => (what) => `${id} ${win} ${what}${scheme === null ? "" : ` ${scheme}`}`;
    /** The device held on that side, as its sensor says it, until the page lies so. */
    const tilt = async (side) => {
      const gamma = side === "right" ? -88 : side === "left" ? 88 : 0;
      const beta = side === null ? 80 : 0;
      // the sensor's readings follow on each other, as a device's do
      await p.eval(`(() => {
        clearInterval(window.tilted);
        const angles = { alpha: 0, beta: ${String(beta)}, gamma: ${String(gamma)} };
        window.tilted = setInterval(() => window.dispatchEvent(new DeviceOrientationEvent("deviceorientation", angles)), 50);
      })()`);
      const lies = async () => (await p.eval(`document.documentElement.dataset.turned ?? ""`)) === (side ?? "") || null;
      await until(lies, 8000, `the page turned ${String(side)}`);
      await sleep(500);
    };
    /** One finger along the glass, from one place to another. */
    const drag = async ([x, y], [tx, ty]) => {
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(x, y)] });
      for (let i = 1; i <= 8; i++) {
        const at = fingerAt(x + ((tx - x) * i) / 8, y + ((ty - y) * i) / 8);
        await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [at] });
        await sleep(16);
      }
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    };
    for (const win of some("--windows", Object.keys(WINDOWS))) {
      const [width, height] = win.split("x").map((n) => parseInt(n, 10));
      const held = { width, height, ...WINDOWS[win] };
      await hold(held);
      const name = say(win);
      if (parts.includes("looks")) await both(name, held);
      if (parts.includes("closes")) {
        const side = held.angle === 270 ? -1 : 1;
        const how = {
          cross: () => p.eval(`document.querySelector("[data-sheet-close]").click()`),
          escape,
          beside: () => {
            const x = side === 1 ? width * 0.2 : width * 0.8;
            return drag([x, height / 2], [x, height / 2]);
          },
          "drag of its head": ({ x, w }) => drag([x + w * 0.45, 20], [x + w * 0.45 + side * 190, 24]),
          "drag of its rows": ({ x, w }) =>
            drag([x + w * 0.45, height * 0.7], [x + w * 0.45 + side * 190, height * 0.72]),
        };
        for (const [what, close] of Object.entries(how)) {
          await menuSection(p, "status");
          const { box } = await settled(what);
          await close(box);
          await gone().catch(() => bad.push({ at: name(what), closes: false }));
        }
        // a short one the wrong way, and one down its rows, leave it
        await menuSection(p, "status");
        const { box } = await settled("open");
        const x = box.x + box.w / 2;
        await drag([x, height * 0.7], [x - side * 90, height * 0.7]);
        await drag([x, height * 0.8], [x + side * 8, height * 0.4]);
        const after = await settled("still open").catch(() => null);
        if (JSON.stringify(after?.box) !== JSON.stringify(box))
          bad.push({ at: name("a drag down its rows"), box: after?.box });
        await escape();
        await gone();
      }
      if (parts.includes("opened")) await opened(name, held);
    }
    if (parts.includes("turns")) {
      await hold(STANDS);
      await menuSection(p, "config");
      const upright = await settled("upright");
      if (upright.box.w !== STANDS.width) bad.push({ at: `${id} upright`, box: upright.box });
      for (const win of ["932x366", "932x366r"]) {
        const held = { width: 932, height: 366, ...WINDOWS[win] };
        await hold(held);
        const now = await look(say(win)("turned open"), held);
        if (now.kind !== "sheet") bad.push({ at: say(win)("turned open"), kind: now.kind });
        await hold(STANDS);
        const back = await settled("upright again");
        await shot(say(win)("turned back"));
        // at the foot, as far up as it opens
        const { x, y, w, h } = back.box;
        if (back.kind !== "sheet" || x !== 0 || w !== STANDS.width || y < 100 || y + h < STANDS.height - 1)
          bad.push({ at: say(win)("turned back"), kind: back.kind, box: back.box });
      }
      await escape();
      await gone();
      if (phone.lies === true) {
        await hold(GLASS);
        for (const side of ["right", "left"]) {
          await tilt(side);
          await both(say(`page turned ${side}`), GLASS);
          // its head dragged to where it came from, which is the glass's foot
          await menuSection(p, "status");
          await settled("open");
          const x = side === "right" ? GLASS.width - 22 : 22;
          await drag([x, GLASS.height - 200], [x, GLASS.height - 40]);
          await gone().catch(() => bad.push({ at: say(`page turned ${side}`)("drag of its head"), closes: false }));
          // open as the device is held upright again
          await menuSection(p, "status");
          await settled("open");
          await tilt(null);
          const back = await settled("upright again");
          if (back.kind !== "sheet" || back.box.w !== GLASS.width)
            bad.push({ at: say(`page turned ${side}`)("held upright"), kind: back.kind, box: back.box });
          await escape();
          await gone();
        }
      }
    }
    if (errors.length > 0) bad.push({ at: id, errors });
    await b.close();
  }
  return { ok: bad.length === 0, looks, bad };
}

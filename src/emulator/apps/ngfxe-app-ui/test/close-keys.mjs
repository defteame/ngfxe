// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `close-keys` scene, on the demo core's two phones that are held on their side, the communicator open: the
// keys the page draws beside their display (*Screen and keys*, *Upright*), read from the page as it stands, in a phone's
// window held upright, to either side, as a browser has it that keeps the page beside the notch, and in a low one; with
// the bar and without, with the letters, the programs and neither. In each:
//
// - `gaps`: one gap between any two keys, across and down, and no hole among them;
// - `lines`: two edges of keys are in line, within half a pixel, or clearly apart;
// - `sizes`: a key is at least 44 px either way, a letter's at least 29, a five-way key's middle 44 long and 34 wide; in
//   the column at the right of a display with keys at both its sides, 41 px wide and 44 with what is free beside it;
// - `glass`: no key and no part of the display is under the camera, no key over the home indicator or past the window;
// - `still`: the letters leave the display where it is on a page that stands, and so do the programs on every page (on a
//   low one the letters have a part of the display's height), and the bar on a page that stands; no touch moves a key, nor
//   does the bar that goes by itself in full screen.
//
// The communicator's own words: `named`, its command keys have names of their own, the same while a program fills the
// display and shows no word; `beside`, there the four places at the display's right edge press them all the same, on a
// page on its side; `silent`, on the whole phone and on an upright page, which have the keys, these places press nothing;
// `copied`, with *Words on command keys* they have the display's, and nothing moves. And
// `own`: the keys that change the keys have the keyboard's sign and no other key has it, every key has a ground, and the
// one at the lower left is under the same finger with the letters and without.
//
// Over them, `larger`: the display is on no side smaller than upright, but for what a five-way key beside it needs
// (`BESIDE_PAD`). And by one finger that stays down, `rocked`: the five-way key from its middle to each arm and back
// presses each alone, in turn, and leaves none down; on the display that takes touch, `pen`: a tap near each of its
// corners is at its own pixel. And in the windows of a phone on its side (`TAPPED`), `tapped`: a finger in the middle of
// each of the five-way key's places and 3 px beside each line between two presses the one it is on, alone; just past the
// key at either side it is the arm's.
//
// `--phones`: some of them, by commas; `--shots DIR`: a picture of each look.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { barsCorner, closeView, drawnDown, openView, QUARTERS, state } from "./drive.mjs";
import { fingerAt } from "./haptics.mjs";

const PHONES = {
  wide: { name: "Wide phone", pen: true, parts: ["up", "right", "down", "left", "select"] },
  communicator: {
    name: "Communicator",
    opens: true,
    parts: ["kb-stick-up", "kb-stick-right", "kb-stick-down", "kb-stick-left", "kb-stick"],
  },
};

/** A phone's window: upright, to either side, to the left in a browser that keeps the page beside the notch and still
 *  says how much the notch takes, and on a small glass without one. */
const HELD = {
  upright: { width: 430, height: 751, angle: 0, safe: { top: 0, right: 0, bottom: 0, left: 0 } },
  left: { width: 932, height: 366, angle: 90, safe: { top: 0, right: 59, bottom: 21, left: 59 } },
  right: { width: 932, height: 366, angle: 270, safe: { top: 0, right: 59, bottom: 21, left: 59 } },
  beside: { width: 806, height: 369, angle: 90, safe: { top: 0, right: 0, bottom: 21, left: 59 } },
  small: { width: 667, height: 331, angle: 90, safe: { top: 0, right: 0, bottom: 0, left: 0 } },
};

/** The windows whose five-way key is tapped at every place, by `HELD`'s names or as those. */
const TAPPED = {
  small: HELD.small,
  beside: HELD.beside,
  left: HELD.left,
  high: { width: 932, height: 430, angle: 90, safe: { top: 0, right: 59, bottom: 21, left: 59 } },
};

/** How much of the upright page's width a display beside a five-way key has at least: that key's column needs 80 px for
 *  a finger on each of its places. */
const BESIDE_PAD = 0.97;

/** The one gap, CSS pixels. */
const GAP = 4;
/** The one between the display and the keys at both its sides, of a phone that has them there or under it (closeUp.ts:
 *  BESIDE), and the least width of a key in the column at its right: a finger has 44 with what is free beside it. */
const BESIDE = { gap: 2, right: 41 };
/** Half a pixel, and what a sum of them leaves. */
const HALF = 0.51;
/** The display's own pixels a tap is from its corner, and the next round's from the last. */
const [CORNER, ROUND] = [14, 28];

/** The drawn keys and the display, in the pixels of the phone's own box, however the page lies; and on the glass. */
const READ = `(() => {
  const board = document.querySelector("[data-close-up] [data-phone-keys]");
  if (board === null) return null;
  const quarters = ${QUARTERS};
  const own = board.getBoundingClientRect();
  const boxOf = (e) => {
    const r = e.getBoundingClientRect();
    if (quarters === 1) return { x: r.top - own.top, y: own.right - r.right, w: r.height, h: r.width };
    if (quarters === -1) return { x: own.bottom - r.bottom, y: r.left - own.left, w: r.height, h: r.width };
    return { x: r.left - own.left, y: r.top - own.top, w: r.width, h: r.height };
  };
  const glassOf = (e) => {
    const r = e.getBoundingClientRect();
    return { left: r.left, top: r.top, right: innerWidth - r.right, foot: innerHeight - r.bottom };
  };
  const stage = document.querySelector("[data-close-up]");
  const keys = [...stage.querySelectorAll('[data-phone-keys] > [data-key]:is([data-look="cap"], [data-look="copy"]), [data-own], [data-pad]')];
  const lcd = board.querySelector("[data-lcd]").parentElement;
  return {
    way: stage.dataset.closeUp,
    quarters,
    across: quarters === 0 ? own.width : own.height,
    display: { ...boxOf(lcd), glass: glassOf(lcd) },
    keys: keys.map((e) => ({
      name: e.dataset.key ?? e.dataset.swap ?? (e.dataset.keysAt === undefined ? "pad" : "place"),
      own: e.dataset.own !== undefined,
      sign: e.querySelector("[data-own-sign] svg") !== null,
      bare: e.dataset.pad === undefined && getComputedStyle(e).backgroundColor === "rgba(0, 0, 0, 0)",
      ...boxOf(e),
      glass: glassOf(e),
    })),
    // the five-way key's middle is the one of its parts that lies about its centre
    middles: keys.filter((e) => e.dataset.pad !== undefined).map((e) => {
      const about = ({ x, y, w, h }) => [x + w / 2, y + h / 2];
      const [x, y] = about(boxOf(e));
      const own = [...e.parentElement.querySelectorAll("[data-key]")].map(boxOf);
      return own.find((b) => Math.hypot(about(b)[0] - x, about(b)[1] - y) < 1) ?? { w: 0, h: 0 };
    }),
    pads: keys.filter((e) => e.dataset.pad !== undefined).map((e) => {
      const r = e.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height };
    }),
  };
})()`;

/** How far two boxes are apart across and down; less than 0 where they share some of it. */
const apart = (a, b) => [
  Math.max(a.x, b.x) - Math.min(a.x + a.w, b.x + b.w),
  Math.max(a.y, b.y) - Math.min(a.y + a.h, b.y + b.h),
];

/** The keys that lie together, by a gap or less. */
const blocksOf = (keys) =>
  keys.reduce((blocks, k) => {
    const near = (g) => g.some((o) => Math.max(...apart(o, k)) < GAP + HALF);
    return [...blocks.filter((g) => !near(g)), [k, ...blocks.filter(near).flat()]];
  }, []);

/** Whether all the keys are at the display's sides. */
const atSides = ({ keys, display }) => keys.every((k) => k.x + k.w <= display.x || k.x >= display.x + display.w);
/** The key that puts the keys at the display's sides or under it: only a phone with that choice has it. */
const places = (k) => k.name === "place";

/** How wide the place is that a finger has for a key: with all that is free between it and the display or the stage's
 *  end, and half of what is free between it and another key. */
function forFinger(k, { keys, display, across }) {
  let [left, right] = [k.x, across - k.x - k.w];
  for (const [o, part] of [[display, 1], ...keys.filter((o) => o !== k).map((o) => [o, 0.5])]) {
    if (o.y >= k.y + k.h || o.y + o.h <= k.y) continue;
    if (o.x < k.x) left = Math.min(left, part * (k.x - o.x - o.w));
    else right = Math.min(right, part * (o.x - k.x - k.w));
  }
  return k.w + left + right;
}

/** What is wrong with the gaps and the lines of the keys, and of their distance from the display. */
function gapsWrong({ way, keys, display }) {
  const wrong = [];
  const beside = atSides({ keys, display });
  const free = beside && keys.some(places) ? BESIDE.gap : GAP;
  const blocks = blocksOf(keys);
  if (blocks.length !== (beside ? 2 : 1)) wrong.push(`${String(blocks.length)} blocks of keys`);
  for (const block of blocks) {
    for (const [i, a] of block.entries())
      for (const b of block.slice(i + 1)) {
        const by = Math.max(...apart(a, b));
        if (by < GAP - HALF) wrong.push(`${a.name} and ${b.name} are ${by.toFixed(1)} apart`);
      }
    const [x, y] = [Math.min(...block.map((k) => k.x)), Math.min(...block.map((k) => k.y))];
    const w = Math.max(...block.map((k) => k.x + k.w)) - x;
    const h = Math.max(...block.map((k) => k.y + k.h)) - y;
    // with half of the gap round each they fill their block: a wider gap or a hole leaves some of it
    const full = block.reduce((sum, k) => sum + (k.w + GAP) * (k.h + GAP), 0) / ((w + GAP) * (h + GAP));
    if (Math.abs(full - 1) > 0.006) wrong.push(`the keys fill ${(100 * full).toFixed(1)} % of their block`);
    const to = beside ? (x < display.x ? display.x - x - w : x - display.x - display.w) : y - display.y - display.h;
    // on a page that stands the display is in the middle of what the keys leave
    if (way === "upright" ? to < GAP - HALF : Math.abs(to - free) > HALF)
      wrong.push(`the keys are ${to.toFixed(1)} from the display`);
  }
  const lines = (edges, least, name) => {
    const sorted = [...edges].sort((a, b) => a - b);
    for (const [i, e] of sorted.entries()) {
      const by = i === 0 ? 0 : e - sorted[i - 1];
      if (by > HALF && by < least) wrong.push(`${name} ${by.toFixed(1)} out of line`);
    }
  };
  for (const block of blocks) {
    lines(
      block.map((k) => k.x),
      6,
      "a left edge",
    );
    lines(
      block.map((k) => k.x + k.w),
      6,
      "a right edge",
    );
  }
  lines(
    keys.map((k) => k.y),
    20,
    "a top edge",
  );
  lines(
    keys.map((k) => k.y + k.h),
    20,
    "a lower edge",
  );
  return wrong;
}

/** The keys of the page's own that do not look so, and the phone's that do. */
const looksWrong = ({ keys }) =>
  keys.flatMap((k) => [
    ...(k.bare ? [`${k.name} has no ground`] : []),
    ...(k.own === ["letters", "arrows", "programs", "numbers", "place"].includes(k.name)
      ? []
      : [`${k.name} is not the page's`]),
    ...(k.sign === k.own ? [] : [`${k.name} has ${k.sign ? "the" : "no"} keyboard's sign`]),
  ]);

/** What is wrong with the keys' sizes and where they and the display lie on the glass. */
function placesWrong(now, held, letters) {
  const { way, keys, middles, display } = now;
  const { angle, safe } = HELD[held];
  const chosen = atSides(now) && keys.some(places);
  /** The keys that may be narrower than 44: those of the column at the display's right, and in a window that stands, with
   *  the phone on its side in it, the one key at the end of the row under the display that puts the keys at its sides:
   *  it is as wide there as in that column. */
  const narrow = (k) => (chosen ? k.x >= display.x + display.w : held === "upright" && way !== "upright" && places(k));
  const wrong = [];
  // the camera is at the phone's top, on the left where it is held to the left
  const camera = angle === 90 ? { left: safe.left } : angle === 270 ? { right: safe.right } : {};
  for (const [side, least] of Object.entries(camera))
    for (const k of [...keys, { ...display, name: "the display" }])
      if (k.glass[side] < least - HALF) wrong.push(`${k.name} is ${k.glass[side].toFixed(1)} from the camera's edge`);
  for (const k of keys) {
    if (k.glass.foot < safe.bottom - HALF) wrong.push(`${k.name} is over the home indicator`);
    if (Math.min(...Object.values(k.glass)) < 0) wrong.push(`${k.name} is past the window`);
    const least = letters ? 29 : 44;
    if (k.w < (narrow(k) ? BESIDE.right : least) - HALF || k.h < least - HALF)
      wrong.push(`${k.name} is ${k.w.toFixed(1)} by ${k.h.toFixed(1)}`);
    if (narrow(k) && forFinger(k, now) < 44 - HALF)
      wrong.push(`${k.name} has ${forFinger(k, now).toFixed(1)} across for a finger`);
  }
  for (const m of letters ? [] : middles)
    if (Math.min(m.w, m.h) < 34 - HALF || Math.max(m.w, m.h) < 44 - HALF)
      wrong.push(`the five-way key's middle is ${m.w.toFixed(1)} by ${m.h.toFixed(1)}`);
  if (Math.min(...Object.values(display.glass)) < 0) wrong.push("the display is past the window");
  return wrong;
}

export async function closeKeys({ page, url, opt }) {
  const only = opt("--phones", null)?.split(",") ?? Object.keys(PHONES);
  const shots = opt("--shots", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const bad = [];
  const looks = {};
  for (const id of only) {
    const phone = PHONES[id];
    const at = new URL(url);
    at.search = `?core=demo&still=1&skins=${id}`;
    const { b, p, errors } = await page({ at: at.href });
    const touch = (type, ...points) => p.send("Input.dispatchTouchEvent", { type, touchPoints: points });
    const tap = async (x, y) => {
      await touch("touchStart", fingerAt(x, y));
      await sleep(40);
      await touch("touchEnd");
      await sleep(80);
    };
    const hold = async (held) => {
      const { width, height, angle, safe } = typeof held === "string" ? HELD[held] : held;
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
    const start = async () => {
      await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
      await p.eval(`document.querySelector(${JSON.stringify(`button[aria-label="Start ${phone.name}"]`)}).click()`);
      const runs = async () => {
        const s = await state(p);
        return (s.phone?.open && s.phone.state === "running") || null;
      };
      await until(runs, 20000, "the phone running");
      if (!phone.opens) return;
      await p.eval(`document.querySelector('[data-pose-switch="open"]')?.click()`);
      await until(async () => (await state(p)).phone.pose === "open" || null, 5000, "the phone open");
    };
    /** The page as it is once it stands still, and has said how the phone is held: it takes a line of the phone's room. */
    const settled = async () => {
      let was = "";
      return until(
        async () => {
          await sleep(120);
          const now = await p.eval(READ);
          const same = JSON.stringify(now) === was;
          was = JSON.stringify(now);
          const says = await p.eval(`document.querySelector('[data-hint="turn"]') !== null`);
          return same && now !== null && !says ? now : null;
        },
        16000,
        "the keys still",
      );
    };
    /** Each way of View's that draws the keys, by its row's id. */
    const ways = async () => {
      const sheet = await openView(p);
      const has = await p.eval(
        `["as-large", "as-upright"].filter((w) => document.querySelector(${JSON.stringify(sheet)} + ' [data-item="' + w + '"]') !== null)`,
      );
      await closeView(p);
      return has;
    };
    const choose = async (way) => {
      const sheet = await openView(p);
      await p.eval(`document.querySelector(${JSON.stringify(`${sheet} [data-item="${way}"]`)}).click()`);
      await sleep(300);
      await closeView(p);
      await sleep(400);
    };
    /** The bar sent away or brought back, by the control in its corner. */
    const bar = async () => {
      const corner = await barsCorner(p);
      await tap(corner.x, corner.y);
      await sleep(900);
    };
    const own = async (swap) => {
      const e = `document.querySelector('[data-close-up] [data-swap="${swap}"]')`;
      if (!(await p.eval(`${e} !== null`))) return false;
      await p.eval(`${e}.click()`);
      await sleep(250);
      return true;
    };
    const shot = async (label) => {
      if (shots === null) return;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `close-keys-${label.replaceAll(/[^a-z]+/g, "-")}.png`), Buffer.from(data, "base64"));
    };
    /** One finger on the five-way key, from the middle to each arm and back without lifting: each part alone, in turn. */
    const rock = async (label, pads) => {
      const [up, right, down, left, middle] = phone.parts;
      for (const pad of pads) {
        const names = async (want) => {
          let last = null;
          const is = async () => {
            last = await drawnDown(p);
            const s = await state(p);
            const core = s.phone.keys_down.map((k) => s.phone.names[k]).join(" ");
            return (last === want && core === want) || null;
          };
          await until(is, 3000, want).catch(() => bad.push({ at: label, rocked: want || "let go", down: last }));
        };
        const quarters = await p.eval(QUARTERS);
        // the phone's right on the glass
        const [rx, ry] = quarters === 1 ? [0, 1] : quarters === -1 ? [0, -1] : [1, 0];
        let [x, y] = [pad.x, pad.y];
        const to = async (tx, ty) => {
          const [fx, fy] = [x, y];
          for (let i = 1; i <= 6; i++) {
            [x, y] = [fx + ((tx - fx) * i) / 6, fy + ((ty - fy) * i) / 6];
            await touch("touchMove", fingerAt(x, y));
            await sleep(16);
          }
        };
        await touch("touchStart", fingerAt(x, y));
        for (const [name, u, v] of [
          [up, 0, -1],
          [right, 1, 0],
          [down, 0, 1],
          [left, -1, 0],
        ]) {
          const [dx, dy] = [u * rx - v * ry, u * ry + v * rx];
          await to(pad.x + dx * pad.w * 0.36, pad.y + dy * pad.h * 0.36);
          await names(name);
          if (name === up) await shot(`${label} rocked`);
          await to(pad.x, pad.y);
        }
        await touch("touchEnd");
        await names("");
        // the middle by itself
        await touch("touchStart", fingerAt(pad.x, pad.y));
        await names(middle);
        await touch("touchEnd");
        await names("");
      }
    };
    /** A finger on every place of the five-way key and beside every line between two: the key it presses, alone. */
    const tapped = async (label, { pads, middles }) => {
      const [up, right, down, left, middle] = phone.parts;
      for (const [i, pad] of pads.entries()) {
        const { x, y, w, h } = pad;
        const [mw, mh] = [middles[i].w, middles[i].h];
        const spots = [[middle, x, y]];
        for (const [name, u, v] of [
          [up, 0, -1],
          [right, 1, 0],
          [down, 0, 1],
          [left, -1, 0],
        ]) {
          const [line, edge] = [u === 0 ? mh / 2 : mw / 2, u === 0 ? h / 2 : w / 2];
          for (const [on, by] of [
            [name, (line + edge) / 2],
            [middle, line - 3],
            [name, line + 3],
            [name, edge - 3],
          ])
            spots.push([on, x + u * by, y + v * by]);
        }
        // past the key; two pixels on, the page's bar may begin
        spots.push([left, x - w / 2 - 0.5, y], [right, x + w / 2 + 0.5, y]);
        // the diagonals, half way from the middle to the key's corner
        const s = (Math.min(mw / w, mh / h) + 1) / 2;
        const long = Math.hypot(w, h);
        for (const [u, v] of [
          [-1, -1],
          [1, -1],
          [1, 1],
          [-1, 1],
        ])
          for (const [on, by] of [
            [u < 0 ? left : right, 3],
            [v < 0 ? up : down, -3],
          ])
            spots.push([on, x + (u * s * w) / 2 + (by * u * h) / long, y + (v * s * h) / 2 - (by * v * w) / long]);
        for (const [want, px, py] of spots) {
          await touch("touchStart", fingerAt(px, py));
          const got = async () => {
            const { phone: now } = await state(p);
            return now.keys_down.map((k) => now.names[k]).join(" ") || null;
          };
          const key = await until(got, 1500, "a key").catch(() => null);
          await touch("touchEnd");
          await until(async () => ((await got()) === null ? true : null), 2000, "let go").catch(() => undefined);
          if (key !== want)
            bad.push({ at: label, tapped: [px - x, py - y].map((n) => n.toFixed(1)), key, want, w, h, mw, mh });
        }
        taps += spots.length;
      }
    };
    /** The command keys that are drawn, with what is on them. */
    const commands = () =>
      p.eval(`[...document.querySelectorAll('[data-phone-keys] [data-key^="cba"]')].map((e) => {
        const r = e.getBoundingClientRect();
        const c = e.querySelector("canvas");
        const px = c === null ? [] : [...c.getContext("2d").getImageData(0, 0, c.width, c.height).data];
        return { name: e.dataset.key, look: e.dataset.look, words: e.textContent, copied: px.some((v) => v !== 0),
          x: r.left + r.width / 2, y: r.top + r.height / 2, box: [r.left, r.top, r.width, r.height].join(" ") };
      })`);
    /** The display as a program that fills it leaves it: one ground, no word at its right. */
    const filled = () =>
      p.eval(`(() => {
        const c = document.querySelector("[data-phone-keys] [data-lcd] canvas");
        const g = c.getContext("2d");
        g.fillStyle = "#335577";
        g.fillRect(0, 0, c.width, c.height);
      })()`);
    /** Presses of the four places at the display's right edge where its words stand, by a finger or the mouse: no key. */
    const silent = async (label, press = tap) => {
      const quarters = await p.eval(QUARTERS);
      const at = await p.eval(`(() => {
        const r = document.querySelector("[data-phone-keys] [data-lcd]").getBoundingClientRect();
        return { x: r.left, y: r.top, w: r.width, h: r.height };
      })()`);
      const edges = (await state(p)).core?.keyEdges;
      for (const v of [0.125, 0.375, 0.625, 0.875]) {
        const u = 0.93;
        await press(
          ...(quarters === 1
            ? [at.x + (1 - v) * at.w, at.y + u * at.h]
            : quarters === -1
              ? [at.x + v * at.w, at.y + (1 - u) * at.h]
              : [at.x + u * at.w, at.y + v * at.h]),
        );
      }
      await sleep(200);
      if ((await state(p)).core?.keyEdges !== edges) bad.push({ at: label, why: "a word on the display is a key" });
      const there = await p.eval(`document.querySelectorAll('[data-phone-keys] [data-look="word"]').length`);
      if (there > 0) bad.push({ at: label, why: `${String(there)} places on the display` });
    };
    /** The command keys while a program fills the display. */
    const command = async (label, way) => {
      const names = ["cba1", "cba2", "cba3", "cba4"];
      const wrong = (why, found) => bad.push({ at: label, why, found });
      const before = await commands();
      if (before.map((k) => k.name).join(" ") !== names.join(" ")) return wrong("not four command keys", before);
      await filled();
      await sleep(400);
      if (JSON.stringify(await commands()) !== JSON.stringify(before)) wrong("a program changed the command keys");
      for (const k of before) {
        await filled();
        await touch("touchStart", fingerAt(k.x, k.y));
        await until(async () => (await drawnDown(p)) === k.name || null, 2000, k.name).catch(() =>
          wrong(`${k.name} not pressed`),
        );
        // a word on the display is lit at once, and pressed once the finger rests on it
        const pressed = async () => {
          const { phone: now } = await state(p);
          return now.keys_down.map((n) => now.names[n]).join(" ") === k.name || null;
        };
        await until(pressed, 2000, k.name).catch(() => wrong(`the phone has no ${k.name}`));
        await touch("touchEnd");
        await until(async () => (await drawnDown(p)) === "" || null, 2000, "let go").catch(() => wrong("still down"));
      }
      if (way !== "upright") {
        if (before.some((k) => k.look !== "word")) wrong("keys beside the display's words", before);
        return undefined;
      }
      await silent(label);
      if (before.some((k, i) => k.words !== `Command ${String(i + 1)}` || k.look !== "cap")) wrong("not named", before);
      const row = async () => {
        const sheet = await openView(p);
        await p.eval(
          `document.querySelector(${JSON.stringify(`${sheet} [data-sheet-row="command-words"] [role="switch"]`)}).click()`,
        );
        await closeView(p);
        await sleep(600);
        return commands();
      };
      const copied = await row();
      if (copied.some((k) => k.look !== "copy" || k.words !== "")) wrong("no words of the display's", copied);
      await p.eval(`(() => {
        const c = document.querySelector("[data-phone-keys] [data-lcd] canvas");
        const g = c.getContext("2d");
        g.fillStyle = "#ffffff";
        g.fillRect(c.width * 0.9, c.height * 0.1, c.width * 0.06, c.height * 0.04);
      })()`);
      const shows = async () => ((await commands())[0]?.copied ? true : null);
      await until(shows, 3000, "a word on the first key").catch(() => wrong("the display's word is on no key"));
      const after = await row();
      const boxes = (all) => all.map((k) => k.box).join();
      if (boxes(copied) !== boxes(before) || boxes(after) !== boxes(before)) wrong("moved by the switch");
      if (after.some((k, i) => k.words !== `Command ${String(i + 1)}`)) wrong("not named again", after);
      return undefined;
    };
    let rounds = 0;
    /** A tap near each corner of the display: a dot there at its own pixel, and no key. */
    const pen = async (label) => {
      const off = CORNER + ROUND * (rounds % 8);
      const down = CORNER + ROUND * Math.floor(rounds++ / 8);
      const quarters = await p.eval(QUARTERS);
      const at = await p.eval(`(() => {
        const c = document.querySelector("[data-phone-keys] [data-lcd] canvas");
        const r = c.getBoundingClientRect();
        return { x: r.left, y: r.top, w: r.width, h: r.height, W: c.width, H: c.height };
      })()`);
      /** The display round a place of it, kept, then the middle and the number of the pixels that changed since. */
      const round = (x, y) => `(() => {
        const g = document.querySelector("[data-phone-keys] [data-lcd] canvas").getContext("2d");
        const [x0, y0] = [Math.max(0, ${String(x)} - 12), Math.max(0, ${String(y)} - 12)];
        const { data } = g.getImageData(x0, y0, 25, 25);
        const was = window.__round ?? data;
        window.__round = data;
        const at = [];
        for (let i = 0; i < 625; i++)
          if ([0, 1, 2].some((c) => data[4 * i + c] !== was[4 * i + c])) at.push([x0 + (i % 25), y0 + Math.floor(i / 25)]);
        const mid = (v) => (Math.min(...v) + Math.max(...v)) / 2;
        return at.length === 0 ? null : [mid(at.map((a) => a[0])), mid(at.map((a) => a[1])), at.length];
      })()`;
      const edges = (await state(p)).core?.keyEdges;
      for (const [x, y] of [
        [off, down],
        [at.W - 1 - off, down],
        [off, at.H - 1 - down],
        [at.W - 1 - off, at.H - 1 - down],
      ]) {
        const [u, v] = [(x + 0.5) / at.W, (y + 0.5) / at.H];
        await p.eval(`window.__round = undefined; ${round(x, y)}`);
        await tap(
          ...(quarters === 1
            ? [at.x + (1 - v) * at.w, at.y + u * at.h]
            : quarters === -1
              ? [at.x + v * at.w, at.y + (1 - u) * at.h]
              : [at.x + u * at.w, at.y + v * at.h]),
        );
        const dot = await p.eval(round(x, y));
        const right = dot !== null && dot[2] <= 25 && Math.abs(dot[0] - x) <= 1 && Math.abs(dot[1] - y) <= 1;
        if (!right) bad.push({ at: label, pen: [x, y], dot });
      }
      if ((await state(p)).core?.keyEdges !== edges) bad.push({ at: label, pen: "a key went down" });
    };
    /** The widest display by how the window is held. */
    const widest = {};
    let taps = 0;
    let [label, taken] = [id, 0];
    try {
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await hold("upright");
      await start();
      for (const held of Object.keys(HELD)) {
        label = `${id} ${held}`;
        await hold(held);
        // on its side both are the same
        for (const way of (await ways()).slice(0, held === "upright" ? 2 : 1)) {
          await choose(way);
          let first = null;
          for (const turn of ["first", "bar turned"]) {
            if (turn !== "first") await bar();
            let [still, changes] = [null, null];
            for (const [open, letters] of [
              ["keys", false],
              ["letters", true],
              ["programs", true],
            ]) {
              label = `${id} ${held} ${way} ${turn} ${open}`;
              if (open !== "keys" && !(await own(open))) continue;
              const now = await settled();
              taken++;
              for (const why of [...gapsWrong(now), ...placesWrong(now, held, letters), ...looksWrong(now)])
                bad.push({ at: label, why });
              const change = now.keys.find((k) => k.name === (letters ? "arrows" : "letters"));
              changes ??= change;
              if (change !== undefined) {
                const by = apart(change, { x: changes.x + changes.w / 2, y: changes.y + changes.h / 2, w: 0, h: 0 });
                if (Math.max(...by) > 0) bad.push({ at: label, why: "the key that changes the keys went elsewhere" });
              }
              await shot(label);
              const box = ["x", "y", "w", "h"].map((k) => now.display[k]);
              const moved = (from) => from.some((v, i) => Math.abs(v - box[i]) > HALF);
              if (open === "letters" && held !== "upright") still = null;
              still ??= box;
              if (moved(still))
                bad.push({ at: label, why: `the display went from ${String(still)} to ${String(box)}` });
              // on a page that stands, wherever the bar is
              const glass = [now.display.glass.left, now.display.glass.top];
              first ??= glass;
              if (now.way === "upright" && glass.some((v, i) => Math.abs(v - first[i]) > HALF))
                bad.push({ at: label, why: `with the bar the display went from ${String(first)} to ${String(glass)}` });
              widest[held] = Math.max(widest[held] ?? 0, now.display.w);
              if (open === "keys") {
                if (turn === "first") await rock(label, now.pads);
                if (phone.pen) await pen(label);
                else if (turn === "first") await command(label, now.way);
                // nothing moves by a touch, nor as full screen's bar goes a while after it
                if (turn === "first" && held !== "upright") await sleep(4300);
                const { keys, display } = await settled();
                const went = keys.filter((k, i) =>
                  ["x", "y", "w", "h"].some((s) => Math.abs(k[s] - now.keys[i]?.[s]) > HALF),
                );
                if (went.length > 0 || Math.abs(display.w - now.display.w) > HALF)
                  bad.push({
                    at: label,
                    why: `moved by a touch: ${went.map((k) => k.name).join(", ") || "the display"}`,
                  });
              }
            }
            if (await own("numbers")) await sleep(100);
            await own("arrows");
          }
          await bar();
        }
      }
      for (const [held, as] of Object.entries(TAPPED)) {
        label = `${id} ${held} tapped`;
        await hold(as);
        await choose((await ways())[0]);
        await tapped(label, await settled());
        await shot(label);
      }
      // the whole phone's picture has the command keys: its display presses none, by a finger or by the mouse
      if (!phone.pen)
        for (const held of ["left", "upright"]) {
          label = `${id} ${held} whole`;
          await hold(held);
          await choose("as-whole");
          await sleep(700);
          await silent(label);
          await silent(`${label} mouse`, async (x, y) => {
            for (const type of ["mouseMoved", "mousePressed", "mouseReleased"])
              await p.send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: 1, clickCount: 1 });
            await sleep(80);
          });
        }
      for (const held of ["left", "right"])
        if (widest[held] < (phone.pen ? BESIDE_PAD : 1) * widest.upright - HALF)
          bad.push({ at: id, why: "smaller on its side", widest });
      if (errors.length > 0) bad.push({ at: id, errors });
    } catch (e) {
      bad.push({ at: label, why: String(e.message ?? e) });
      await shot(`${label} failed`);
    } finally {
      await b.close();
    }
    looks[id] = { taken, widest, taps };
  }
  return { ok: bad.length === 0, looks, bad };
}

// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `turns` scene, on the demo core: a phone's window turned from upright to each side, in the browsers' own
// sizes with their safe areas, in every way each phone is shown. A phone held on its side has as large a display on a
// page that lies as on one that stands, to 3 in 100 (`KEPT`), in the same browser and shown the same way, whether the
// system turned the page or the page itself did by the device's sensor (a whole phone that lies along the upright page:
// as the other page's height makes it); it is the whole of a phone's screen there by itself, and the bar is one press
// away and makes no display larger. No key lies in the home indicator's room or past the page, and of the large
// display's own keys none is under a finger's breadth, whether they are beside it or below it (the page's own key for
// that, where it has one). A phone held upright has its bar as before. Turned back, everything is as it was.
//
// Then the turn in the middle of something (`changes`): a key or the pen held, the menu open, the lid just pressed, turned
// again within half a second, the browser's own bar coming and going, another app over the browser meanwhile. The page ends as
// a plain turn leaves it, no key stays down, and nothing scrolls. And frame by frame (`frames`), with nothing chosen and
// the page in motion: a turn lays the phone out once, though the browser gives it in steps and says how the device is held
// last; the way that the phone is shown changes with the window and never back, and from its new layout on the phone only
// comes nearer to its place. The bar shown and hidden there moves the display straight from one place to the other, and so
// does the key that puts a phone's keys below its display, whose keys are at their new places at once.
//
// That key pressed twice at one place (`twice`), wherever on it, by a finger and by a mouse, in the windows of phones, tablets
// and computers (`PAGES`): the second press is its own too and brings the keys back, and none is the phone's.
//
// `--parts`: some of `looks`, `changes`, `frames`, `twice`; `--pages`: some of `twice`'s, as `805x368`;
// `--phones`, `--windows`: some of them, by commas; `--shots DIR`: a picture of each look and `turns.json` with every
// figure, the display's share of the glass among them; `--dies DIR,…`: real phones in place of the demo core's, as in
// `./one-page.mjs`.
import { mkdirSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

import { sleep } from "../../../../../tools/browser/cdp.mjs";
import { closeView, openView } from "./drive.mjs";
import { choose, start, toPose } from "./one-page.mjs";

/** The demo core's phones: `lies`, held on its side in the pose it is looked at in; `opens`: it is looked at closed too. */
const PHONES = {
  drawn: { name: "Everyday phone" },
  wide: { skins: "wide", name: "Wide phone", lies: true },
  communicator: { skins: "communicator", name: "Communicator", lies: true, opens: true },
};

/** How much of its length on an upright page a display keeps at least on one on its side. */
const KEPT = 0.97;

/** By how much of its length a drawn phone may be smaller in one window than in another with no more room: its parts are
 *  laid on whole pixels, so it grows by steps. A phone's photo has none. */
const STEP = 0.003;

/** A glass, its page upright and on its side, CSS pixels, and the safe areas as its browser gives them: at the page's
 *  foot, and at both sides of a page the system turned (`ends`: the notch's and the other). The iPhones' of 430 px are
 *  read on one, the others are their makers' figures. `beside`: the least that a display with its keys at both sides keeps
 *  there in place of `KEPT`, in the two windows whose width those keys use up; every other one keeps `KEPT`. `steps`:
 *  what the browser gives on the way to each side and back, the page's size and its safe areas (top, right, foot, left). */
const WINDOWS = {
  "safari-430": { glass: [430, 932], up: [430, 752, 0], side: [932, 366, 21], ends: [59, 59] },
  // the browser keeps 59 px of the glass free by itself. It gives them as a safe area as well, which the page's frame
  // takes off (`clearOf`); this window can't be wider than its page, so it begins with what is left
  "chrome-430": {
    glass: [430, 932],
    up: [430, 751, 0],
    side: [805, 368, 20],
    ends: [0, 0],
    // 673 of 703: of its 805 px the keys take 80 and 44, a finger's width each, and the gaps 8
    beside: 0.957,
    steps: {
      side: [
        [805, 260, [53, 0, 0, 0]],
        [805, 282, [40, 0, 0, 0]],
        [805, 321, [18, 0, 0, 0]],
        [805, 346, [4, 0, 7, 0]],
        [805, 353, [0, 0, 11, 0]],
        [805, 361, [0, 0, 16, 0]],
        [805, 366, [0, 0, 19, 0]],
        [805, 368, [0, 0, 20, 0]],
      ],
      up: [
        [430, 368, [0, 0, 28, 0]],
        [430, 756, [0, 0, 3, 0]],
        [430, 753, [0, 0, 0, 0]],
        [430, 752, [0, 0, 0, 0]],
      ],
    },
  },
  "home-430": {
    glass: [430, 932],
    up: [430, 932, 34, 59],
    side: [932, 430, 21],
    ends: [59, 59],
    // 729 of 756: 861 px are left between the notch and the 12 kept at the other side, of which the keys take 80 and 44,
    // a finger's width each, and the gaps 8
    beside: 0.964,
  },
  "safari-393": { glass: [393, 852], up: [393, 672, 0], side: [852, 329, 21], ends: [59, 59] },
  "safari-375": { glass: [375, 667], up: [375, 553, 0], side: [667, 331, 0], ends: [0, 0] },
  "android-412": { glass: [412, 915], up: [412, 785, 0], side: [863, 360, 0], ends: [0, 0] },
};

/** Pages for the key pressed twice: their size, the safe areas (top, right, foot, left), how the device is turned; null: a
 *  computer's window. */
const PAGES = [
  [805, 368, [0, 0, 21, 0], 90],
  [806, 369, [0, 0, 21, 59], 90],
  [844, 390, [0, 47, 21, 47], 90],
  [852, 393, [0, 59, 21, 59], 90],
  [734, 331, [0, 0, 21, 0], 90],
  [805, 368, [0, 0, 21, 0], 270],
  [932, 366, [0, 59, 21, 59], 90],
  [932, 366, [0, 59, 21, 59], 270],
  [932, 430, [0, 59, 21, 59], 90],
  [863, 360, [0, 0, 0, 0], 90],
  [740, 320, [0, 0, 0, 0], 90],
  [667, 375, [0, 0, 0, 0], 90],
  [667, 331, [0, 0, 0, 0], 90],
  [640, 300, [0, 0, 0, 0], 90],
  [568, 320, [0, 0, 0, 0], 90],
  [568, 276, [0, 0, 0, 0], 90],
  [430, 739, [0, 0, 0, 0], 0],
  [430, 932, [59, 0, 34, 0], 0],
  [412, 785, [0, 0, 0, 0], 0],
  [390, 664, [0, 0, 0, 0], 0],
  [375, 667, [20, 0, 0, 0], 0],
  [375, 553, [0, 0, 0, 0], 0],
  [360, 640, [0, 0, 0, 0], 0],
  [320, 568, [0, 0, 0, 0], 0],
  [1180, 820, [0, 0, 0, 0], 90],
  [820, 1180, [0, 0, 0, 0], 0],
  [1366, 1024, [0, 0, 0, 0], 90],
  [700, 420, [0, 0, 0, 0], null],
  [1000, 700, [0, 0, 0, 0], null],
  [1280, 800, [0, 0, 0, 0], null],
  [1920, 1080, [0, 0, 0, 0], null],
  [2560, 1440, [0, 0, 0, 0], null],
];

/** How the device is held: the system's turn, or, its rotation locked, the sensor's word alone. */
const HOLDS = {
  left: { angle: 90 },
  right: { angle: 270 },
  "locked left": { angle: 0, gamma: -90 },
  "locked right": { angle: 0, gamma: 89 },
};

/** The page as it is seen: the phone's display and keys, what is kept free, the bar. */
const READ = `(() => {
  const shown = (e) => e.getClientRects().length > 0 && e.closest("[inert]") === null;
  const box = (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; };
  const phone = document.querySelector("[data-phone-keys]");
  const display = [...phone.querySelectorAll("[data-lcd], [data-sub-display]")].filter(shown).map(box)
    .sort((a, b) => b.w * b.h - a.w * a.h)[0];
  const root = document.documentElement;
  const turned = root.dataset.turned ?? null;
  const at = (e) => { const { x, y, w, h } = box(e); return document.elementFromPoint(x + w / 2, y + h / 2); };
  return {
    page: [innerWidth, innerHeight],
    display,
    // it is held on its side: what is laid on the page is turned
    wide: phone.closest('[data-laid]') !== null || phone.querySelector("[data-laid]") !== null,
    turned,
    full: document.querySelector('[data-immersive="on"]') !== null,
    large: document.querySelector("[data-close-up]") !== null,
    bar: [...document.querySelectorAll("[data-bar-toggle]")].filter((e) => shown(e) && e.contains(at(e))).length,
    keys: [...phone.querySelectorAll("[data-key]")].filter(shown).map((e) => ({ id: e.dataset.key, cap: e.dataset.look === "cap", ...box(e) })),
    pads: [...phone.querySelectorAll("[data-pad]")].filter(shown).map((e) => ({ id: "a pad", ...box(e) })),
    signs: [...document.querySelectorAll("[data-pill], [data-lid-handle]")].filter(shown).map((e) => ({ id: "the sign of " + (e.dataset.pill ?? "the lid"), ...box(e) })),
    // the arrow's own place while the bar is away and its sign, which may be past that, else the bar
    over: [...document.querySelectorAll("[data-bar-corner][data-away], [data-bar-corner][data-away] [data-bar-sign], footer[data-status-line]")].filter(shown).map(box),
    scroll: [scrollX, scrollY, root.scrollWidth - innerWidth, root.scrollHeight - innerHeight],
  };
})()`;

export async function turns({ page, url, opt }) {
  const only = opt("--phones", null)?.split(",");
  const windows = opt("--windows", null)?.split(",") ?? Object.keys(WINDOWS);
  const shots = opt("--shots", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const phones = opt("--dies", null)
    ?.split(",")
    .map((die) => [basename(dirname(die)), { die }]);
  const table = [];
  const bad = [];
  const all = opt("--parts", null)?.split(",") ?? ["looks", "changes", "frames", "twice"];
  // the pictures and the places are read on a page that stands still, the frames on one in motion
  const runs = [all.filter((x) => x !== "frames"), all.filter((x) => x === "frames")].filter((x) => x.length > 0);
  const seen = {};
  const looked = phones ?? Object.entries(PHONES).filter(([i]) => only === undefined || only.includes(i));
  for (const [[id, phone], parts] of looked.flatMap((x) => runs.map((parts) => [x, parts]))) {
    const at = new URL(url);
    if (phone.die === undefined) {
      at.search = "";
      at.searchParams.set("core", "demo");
      if (!parts.includes("frames")) at.searchParams.set("still", "1");
      if (phone.skins) at.searchParams.set("skins", phone.skins);
    } else at.searchParams.set("flag.models.next", "on");
    const { b, p, errors } = await page({ at: at.href });
    let held = [null, 0];
    let alpha = 0;
    /** One reading of the sensor, upright without `gamma`, and `ms` after it. */
    const speak = async (gamma, ms) => {
      alpha = 1 - alpha;
      const reading = { alpha, beta: gamma === undefined ? 80 : 0, gamma: gamma ?? 0 };
      await p.send("DeviceOrientation.setDeviceOrientationOverride", reading);
      await sleep(ms);
    };
    /** The window held so, `wait` ms given to it; `more`: how much higher the page is, the browser's own bar away. */
    const hold = async (w, how, wait = null, more = 0) => {
      const { glass, up, side, ends, steps } = WINDOWS[w];
      const { angle, gamma } = HOLDS[how] ?? { angle: 0 };
      const lies = angle !== 0;
      const [width, height, foot, head = 0] = lies ? side : up;
      const [notch, far] = ends;
      const sides = angle === 90 ? { left: notch, right: far } : { left: far, right: notch };
      const give = async ([wide, high, insets], at) => {
        // both at once, as a browser gives them
        const areas = p.send("Emulation.setSafeAreaInsetsOverride", { insets });
        const size = p.send("Emulation.setDeviceMetricsOverride", {
          width: wide,
          height: high,
          screenWidth: glass[wide > high ? 1 : 0],
          screenHeight: glass[wide > high ? 0 : 1],
          deviceScaleFactor: 3,
          mobile: true,
          screenOrientation: { type: at !== 0 ? "landscapePrimary" : "portraitPrimary", angle: at },
        });
        await Promise.all([areas, size]);
      };
      // on the way the angle is still the last one
      if (steps !== undefined && more === 0 && lies !== (held[1] !== 0)) {
        for (const [wide, high, [top, right, bottom, left]] of lies ? steps.side : steps.up) {
          await give([wide, high, { top, right, bottom, left }], held[1]);
        }
      }
      held = [w, angle];
      await give([width, height + more, { top: head, left: 0, right: 0, bottom: foot, ...(lies ? sides : {}) }], angle);
      // the sensor speaks all the time, and is believed after a while: longer on a busy computer, where a gap between two
      // readings starts the count again
      const lying = gamma === undefined ? "" : gamma < 0 ? "right" : "left";
      const believed = () => p.eval(`(document.documentElement.dataset.turned ?? "") === "${lying}"`);
      if (wait === null) {
        for (const end = Date.now() + 5000; Date.now() < end && !(await believed());) await speak(gamma, 60);
      }
      const until = Date.now() + (wait ?? 900);
      for (;;) {
        const left = until - Date.now();
        await speak(gamma, Math.min(Math.max(left, 0), 60));
        if (left <= 0) break;
      }
    };
    /** The page as it is seen once the phone stands still, however busy the computer is; how long it takes is `frames`'. */
    const still = async () => {
      let was = "";
      for (const end = Date.now() + 4000; Date.now() < end; await sleep(150)) {
        const { display } = await p.eval(READ);
        const box = JSON.stringify(display);
        if (box === was) break;
        was = box;
      }
      return p.eval(READ);
    };
    const look = async (w, how, way, name) => {
      const now = await still();
      const { glass } = WINDOWS[w];
      const long = Math.max(now.display.w, now.display.h);
      const short = Math.min(now.display.w, now.display.h);
      // of the drawn keys, a five-way key as one; else of the phone's own
      const caps = now.large ? [...now.keys.filter((k) => k.cap), ...now.pads] : now.keys;
      // a finger has a key as wide as it is with what is free at its side, up to the display and to the stage's end
      const breadth = (k, at, long, all) => {
        const { display } = now;
        const past = Math.max(k[at] - display[at] - display[long], display[at] - k[at] - k[long]);
        const end = Math.max(0, Math.min(k[at], all - k[at] - k[long]));
        return k[long] + (now.large && past >= 0 ? Math.min(past, 2) + Math.min(end, 2) : 0);
      };
      const least = Math.min(
        ...caps.map((k) => Math.min(breadth(k, "x", "w", now.page[0]), breadth(k, "y", "h", now.page[1]))),
      );
      const row = {
        phone: name,
        window: w,
        way,
        how,
        display: [long, short].map((v) => Math.round(v * 10) / 10),
        share: Math.round((1000 * long * short) / (glass[0] * glass[1])) / 10,
        least: Math.round(least * 10) / 10,
        full: now.full,
        turned: now.turned,
      };
      table.push(row);
      if (shots !== null) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        const file = [name, w, way, how].join("_").replaceAll(" ", "-");
        writeFileSync(join(shots, `${file}.png`), Buffer.from(data, "base64"));
      }
      const wrong = [];
      const [width, height] = now.page;
      const past = (r) => r.x < -0.5 || r.y < -0.5 || r.x + r.w > width + 0.5 || r.y + r.h > height + 0.5;
      if (past(now.display)) wrong.push("the display past the page");
      // a key on the case's own edge, which goes on past the page or under the bar, has its sign on the case
      const signed = (k) => now.signs.some((x) => !past(x) && x.id.split(" ").includes(k.id));
      const cut = now.keys.filter((k) => past(k) && !signed(k)).map((k) => k.id);
      if (cut.length > 0) wrong.push(`past the page: ${cut.join(" ")}`);
      // the home indicator's room is at the glass's own foot, which the page's sides follow where it turned itself
      const foot = (HOLDS[how.split(",")[0]]?.angle ?? 0) !== 0 ? WINDOWS[w].side[2] : WINDOWS[w].up[2];
      const under = now.keys.filter((k) => height - (k.y + k.h) < foot - 0.5 && !signed(k)).map((k) => k.id);
      if (under.length > 0) wrong.push(`in the home indicator's room: ${under.join(" ")}`);
      const covered = [...now.keys, ...now.signs, { id: "the display", ...now.display }]
        .filter((r) =>
          now.over.some(
            (o) => r.x < o.x + o.w - 0.5 && r.x + r.w > o.x + 0.5 && r.y < o.y + o.h - 0.5 && r.y + r.h > o.y + 0.5,
          ),
        )
        .filter((k) => !signed(k))
        .map((k) => k.id);
      if (covered.length > 0) wrong.push(`under the bar: ${covered.join(" ")}`);
      if (now.bar !== 1) wrong.push(`${String(now.bar)} controls for the bar`);
      if (now.scroll.some((v) => v > 0.5)) wrong.push(`the page scrolls: ${now.scroll.join(" ")}`);
      return { now, row, wrong, long };
    };
    try {
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await hold(windows[0], "upright");
      await start(p, phone);
      const poses = (await p.eval(`document.querySelector("[data-pose-switch]") !== null`))
        ? ["open", "closed"]
        : [null];
      for (const pose of poses) {
        await hold(windows[0], "upright");
        if (pose !== null) await toPose(p, pose);
        const name = pose === null ? id : `${id} ${pose}`;
        let lying = false;
        const other = windows.find((w) => WINDOWS[w].ends[0] > 0) ?? windows[0];
        if (parts.includes("changes"))
          for (const x of await changes(p, hold, other, name, pose)) bad.push({ at: `${name}, ${other}`, wrong: [x] });
        if (parts.includes("twice") && pose !== "closed") {
          const now = await twice(p, opt("--pages", null)?.split(","));
          if (now.pages > 0) seen[`${name}, twice`] = { ...now.places, late: now.late };
          for (const x of now.wrong) bad.push({ at: `${name}, twice`, wrong: [x] });
          await hold(windows[0], "upright");
        }
        if (parts.includes("frames")) {
          for (const w of windows) {
            const now = await frames(p, hold, w);
            seen[`${name}, ${w}`] = now;
            if (now.wrong.length > 0) bad.push({ at: `${name}, ${w}, frames`, wrong: now.wrong });
          }
        }
        for (const w of parts.includes("looks") ? windows : []) {
          await hold(w, "upright");
          const ways = await waysOf(p);
          for (const way of ways) {
            await hold(w, "upright");
            if (way !== "whole" || ways.length > 1) await choose(p, `as-${way}`);
            await sleep(500);
            const up = await look(w, "upright", way, name);
            // a phone held on its side lies so on the page that stands, but where it is kept upright
            if (way !== "upright") lying = up.now.display.h > up.now.display.w && pose !== "closed" && up.now.wide;
            const say = (how, wrong) => {
              if (wrong.length > 0) bad.push({ at: `${name}, ${w}, ${way}, ${how}`, wrong });
            };
            say("upright", up.wrong);
            // a page on its side has a choice of its own; the bar that it was made in is away again at the next turn
            if (way !== "upright" && ways.length > 1) {
              await hold(w, "left");
              await choose(p, `as-${way}`);
              await hold(w, "upright");
            }
            for (const how of Object.keys(HOLDS)) {
              await hold(w, how);
              // with the keys where they are, and where the page's own key puts them, which brings them back at last
              const other = await p.eval(`document.querySelector("[data-keys-at]")?.dataset.keysAt ?? null`);
              const longs = [];
              for (const set of other === null ? [how] : [how, `${how}, its keys ${other}`]) {
                if (set !== how) await placed(p);
                const now = await look(w, set, way, name);
                const { wrong } = now;
                longs.push(now.long);
                if (lying && way !== "upright") {
                  if (!now.now.full) wrong.push("not in full screen");
                  if (way === "large" && now.row.least < 43.5) wrong.push(`a key of ${String(now.row.least)} px`);
                } else if (!lying && now.now.full) wrong.push("in full screen by itself");
                say(set, wrong);
                if (!now.now.full) continue;
                // the bar back beside the phone, in its own row, and away again
                const arrow = `document.querySelector("[data-bar-toggle]").click()`;
                await p.eval(arrow);
                await sleep(500);
                const barred = await look(w, `${set}, its bar shown`, way, name);
                if (barred.now.full) barred.wrong.push("the bar stays away");
                const step = phone.die === undefined ? STEP * barred.long : 0;
                if (barred.long - step > now.long + 0.5)
                  barred.wrong.push(`larger than with its bar hidden: ${String(barred.long)}, ${String(now.long)}`);
                if (other !== null && barred.row.least < 43.5)
                  barred.wrong.push(`a key of ${String(barred.row.least)} px`);
                say(`${set}, its bar shown`, barred.wrong);
                await p.eval(arrow);
                await sleep(500);
                const again = await look(w, set, way, name);
                table.pop();
                if (Math.abs(again.long - now.long) > 0.5 || !again.now.full)
                  say(`${set}, its bar away again`, ["not as before"]);
              }
              if (other !== null) await placed(p);
              if (!lying || way === "upright") continue;
              // a whole phone that lies along the upright page is as large across it as on its side the page is high,
              // which the browser's own bars may have made less
              const [wide] = WINDOWS[w].up;
              const { side, beside = KEPT } = WINDOWS[w];
              const less = way === "large" && other !== null ? beside : KEPT;
              const [, high, foot] = side;
              const along = way !== "large" && up.now.display.h > up.now.display.w;
              const least = up.long * (along ? 0.98 * Math.min(1, (high - foot) / wide) : less) - 0.5;
              if (Math.max(...longs) < least)
                say(how, [
                  `the display ${String(Math.round(Math.max(...longs)))} long, ${String(Math.round(up.long))} upright`,
                ]);
            }
            await hold(w, "upright");
            const back = await look(w, "upright", way, name);
            table.pop();
            if (Math.abs(back.long - up.long) > 0.5 || back.now.full !== up.now.full)
              back.wrong.push(
                `turned back it is ${String(Math.round(back.long))} long, ${String(Math.round(up.long))} before`,
              );
            say("back", back.wrong);
          }
        }
      }
      if (errors.length > 0) bad.push({ at: id, wrong: errors });
    } catch (e) {
      bad.push({ at: id, wrong: [String(e.stack ?? e)] });
    } finally {
      await b.close();
    }
  }
  if (shots !== null) writeFileSync(join(shots, "turns.json"), `${JSON.stringify(table, null, 1)}\n`);
  return { ok: bad.length === 0, looks: table.length, frames: seen, bad };
}

/** The page's own key pressed that puts the keys beside the display or below it. */
async function placed(p) {
  await p.eval(`document.querySelector("[data-keys-at]").click()`);
  await sleep(500);
}

/** The page's own key for the keys' place: its box, and where a press of it leads. */
const OWN_KEY = `(() => {
  const e = document.querySelector("[data-close-up] [data-keys-at]");
  if (e === null) return null;
  const { left, top, width, height } = e.getBoundingClientRect();
  return { to: e.dataset.keysAt, x: left, y: top, w: width, h: height };
})()`;

/** Where the arrow of the hidden bar is, how far beside the middle of that key, and whether a finger has its whole breadth
 *  there; null: the bar shows, or the arrow is at the page's foot. */
const ARROW = `(() => {
  const own = document.querySelector("[data-close-up] [data-keys-at]").getBoundingClientRect();
  const corner = document.querySelector('[data-bar-corner][data-away]:not([data-at="foot"])');
  if (corner === null) return null;
  const sign = corner.querySelector("[data-bar-sign]").getBoundingClientRect();
  const x = sign.left + sign.width / 2;
  return { x, off: x - own.left - own.width / 2, wide: corner.dataset.wide !== undefined };
})()`;

/** How long the place that was pressed stays that key's once a finger has left it, ms (`usePressedPlace`). */
const STILL_OWN = 500;

/** That key pressed twice at one place in each of `PAGES`, with the keys beside the display and below it, by a finger and by
 *  a mouse: soon after the first press anywhere on it, and a while later where a mouse still is, or in its middle. A
 *  second tap that a busy machine brought to the page too late for the place says nothing, and is made again. */
async function twice(p, only) {
  const out = { pages: 0, places: {}, late: 0, wrong: [] };
  await p.eval(`(() => {
    window.__pressed = [];
    window.__events = [];
    const on = (e) => {
      if (e.target.closest?.("[data-still-own]") != null) return "own, kept";
      if (e.target.closest?.("[data-keys-at]") != null) return "own";
      return e.target.closest?.("[data-key]")?.dataset.key ?? "the phone's glass";
    };
    for (const type of ["pointerdown", "pointerup", "pointercancel", "click", "pointerout"])
      addEventListener(type, (e) => {
        window.__events.push({ type, on: on(e), at: Math.round(performance.now()) });
        if (type === "pointerdown") window.__pressed.push(on(e).split(",")[0]);
      }, true);
    // whatever the press was on, the phone takes a finger for one of its keys or its pen by this
    addEventListener("gotpointercapture", (e) => {
      if (e.target.closest?.("[data-keys-at]") == null) window.__pressed.push("taken by the phone");
    }, true);
  })()`);
  const press = async (how, x, y) => {
    if (how === "touch") {
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, radiusX: 9, radiusY: 9 }] });
      await sleep(30);
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    } else
      for (const type of ["mouseMoved", "mousePressed", "mouseReleased"])
        await p.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
  };
  for (const [width, height, [top, right, bottom, left], angle] of PAGES) {
    if (only !== undefined && !only.includes(`${String(width)}x${String(height)}`)) continue;
    const mobile = angle !== null;
    await p.send("Emulation.setSafeAreaInsetsOverride", { insets: { top, right, bottom, left } });
    await p.send("Emulation.setTouchEmulationEnabled", { enabled: mobile, maxTouchPoints: 5 });
    await p.send("Emulation.setDeviceMetricsOverride", {
      width,
      height,
      deviceScaleFactor: mobile ? 3 : 1,
      mobile,
      ...(mobile ? { screenOrientation: { type: angle === 0 ? "portraitPrimary" : "landscapePrimary", angle } } : {}),
    });
    await sleep(1000);
    if (!(await p.eval(`document.querySelector("[data-close-up]") !== null`))) await choose(p, "as-large");
    await sleep(300);
    const at = `${String(width)}x${String(height)}${angle === 270 ? " the other way" : ""}`;
    if ((await p.eval(OWN_KEY)) === null) {
      out.places[at] = null;
      continue;
    }
    out.pages += 1;
    const places = [];
    const arrows = [];
    for (let i = 0; i < 2; i++) {
      const own = await p.eval(OWN_KEY);
      const keys = own.to === "below" ? "beside" : "below";
      const arrow = await p.eval(ARROW);
      const off = arrow === null ? [] : [`the arrow ${arrow.off.toFixed(1)} off${arrow.wide ? "" : ", at the edge"}`];
      places.push([keys, ...[own.x, own.y, own.w, own.h].map(Math.round), ...off].join(" "));
      // on the side of that key the arrow is in line with the column of keys, wherever the page's edge is, and stays there
      // when these go below the display, where that leaves it the room
      if (angle === 90 && arrow !== null) {
        if (keys === "beside" && Math.abs(arrow.off) > 1) out.wrong.push(`${at}, the keys beside: ${off[0]}`);
        if (keys === "beside" || arrow.wide) arrows.push(arrow.x);
      }
      const corners = [0.06, 0.94].flatMap((v) => [0.06, 0.94].map((u) => [u, v, 150]));
      for (const how of ["touch", "mouse"]) {
        // the mouse comes to the key from elsewhere: to the page the finger that left it was the last thing on it
        if (how === "mouse") await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 1, y: 1 });
        const later = how === "mouse" ? corners[0].slice(0, 2) : [0.5, 0.5];
        for (const [u, v, wait] of [[0.5, 0.5, 150], ...corners, [...later, 1100]]) {
          const [x, y] = [own.x + u * own.w, own.y + v * own.h];
          const where = `${at}, the keys ${keys}, ${how} at ${String(u)} ${String(v)}, ${String(wait)} ms`;
          for (let left = 5; ; left--) {
            await p.eval("void (window.__pressed.length = window.__events.length = 0)");
            await press(how, x, y);
            await sleep(wait);
            const first = await p.eval(OWN_KEY);
            await press(how, x, y);
            await sleep(150);
            const [now, pressed, events] = await p.eval(`[${OWN_KEY}, window.__pressed, window.__events]`);
            const back = now?.to === own.to;
            if (!back) await p.eval(`document.querySelector("[data-keys-at]").click()`);
            // a finger that went away long enough leaves the place to the phone
            await sleep(550);
            const between =
              events.findLast((e) => e.type === "pointerdown")?.at - events.find((e) => e.type === "click")?.at;
            if (how === "touch" && wait < STILL_OWN && between >= STILL_OWN && left > 0) {
              out.late += 1;
              continue;
            }
            const wrong = [
              ...(first?.to === own.to ? ["the first press does nothing"] : []),
              ...(pressed.join() === "own,own" ? [] : [`pressed ${pressed.join(", ")}`]),
              ...(back ? [] : ["the keys aren't back"]),
            ];
            if (wrong.length > 0) {
              const told = events.map((e) => `${e.type} ${String(e.at - events[0].at)} ${e.on}`);
              out.wrong.push(`${where}: ${wrong.join("; ")} (${told.join("; ")})`);
            }
            break;
          }
        }
      }
      await placed(p);
      await sleep(550);
    }
    if (arrows.length === 2 && Math.abs(arrows[0] - arrows[1]) > 1)
      out.wrong.push(`${at}: the arrow is at ${arrows.map((x) => x.toFixed(1)).join(" and at ")}`);
    out.places[at] = places;
  }
  await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  return out;
}

/** What a turn must leave as it is, whatever it came in the middle of. */
const STANDS = `(() => {
  const s = window.__ngfxe.state();
  const phone = document.querySelector("[data-phone-keys]");
  const lcd = [...phone.querySelectorAll("[data-lcd], [data-sub-display]")].filter((e) => e.getClientRects().length > 0);
  const r = lcd.map((e) => e.getBoundingClientRect()).sort((a, b) => b.width * b.height - a.width * a.height)[0];
  const root = document.documentElement;
  return {
    at: r === undefined ? null : [r.left, r.top, r.width, r.height].map((v) => Math.round(v)).join(" "),
    down: s.phone.keys_down.length,
    full: document.querySelector('[data-immersive="on"]') !== null,
    scroll: [scrollX, scrollY, root.scrollWidth - innerWidth, root.scrollHeight - innerHeight].some((v) => v > 0.5),
  };
})()`;

/** The turn in the middle of something, in one window; what is wrong after it. */
async function changes(p, hold, w, name, pose) {
  const wrong = [];
  const touch = (type, at) =>
    p.send("Input.dispatchTouchEvent", { type, touchPoints: at === null ? [] : [{ x: at[0], y: at[1], id: 0 }] });
  const middle = (selector) =>
    p.eval(`(() => {
      const r = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.getClientRects().length > 0)?.getBoundingClientRect();
      return r === undefined ? null : [r.left + r.width / 2, r.top + r.height / 2];
    })()`);
  await hold(w, "upright");
  const upright = await p.eval(STANDS);
  await hold(w, "left");
  const plain = await p.eval(STANDS);
  const same = (what, now, want) => {
    if (now.at !== want.at)
      wrong.push(`${what}: the display at ${String(now.at)}, by a plain turn at ${String(want.at)}`);
    if (now.down !== 0) wrong.push(`${what}: ${String(now.down)} keys left down`);
    if (now.full !== want.full) wrong.push(`${what}: ${now.full ? "in" : "not in"} full screen`);
    if (now.scroll) wrong.push(`${what}: the page scrolls`);
  };
  /** `before` in the upright window, the turn, `after`; back again. */
  const middleOf = async (what, before, after = () => undefined) => {
    await hold(w, "upright");
    await before();
    await hold(w, "left");
    await after();
    await sleep(500);
    same(what, await p.eval(STANDS), plain);
    await hold(w, "upright");
    await sleep(300);
    same(`${what}, and back`, await p.eval(STANDS), upright);
  };
  for (const [what, selector] of [
    ["a key held", "[data-phone-keys] [data-key]"],
    ["the pen or a finger on the display", "[data-phone-keys] :is([data-lcd], [data-sub-display])"],
  ]) {
    await middleOf(
      what,
      async () => touch("touchStart", await middle(selector)),
      () => touch("touchEnd", null),
    );
  }
  await middleOf(
    "the menu open",
    async () => {
      await p.eval(`document.querySelector("[data-menu-toggle]").click()`);
      await sleep(500);
    },
    async () => {
      const out = await p.eval(`(() => {
        const r = document.querySelector('[role="dialog"]')?.getBoundingClientRect();
        return r === undefined ? "gone" : r.left < -0.5 || r.top < -0.5 || r.right > innerWidth + 0.5 || r.bottom > innerHeight + 0.5 ? "past the page" : null;
      })()`);
      if (out !== null) wrong.push(`the menu open: the menu ${out}`);
      const key = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
      await p.key(key, true);
      await p.key(key, false);
    },
  );
  await middleOf("turned back and over within half a second", async () => {
    await hold(w, "left", 60);
    await hold(w, "right", 60);
    await hold(w, "upright", 60);
  });
  await middleOf(
    "the browser's bar gone and back",
    () => undefined,
    async () => {
      await hold(w, "left", 200, 50);
      await hold(w, "left", 200);
    },
  );
  const seen = (state) =>
    p.eval(`(() => {
      Object.defineProperty(document, "visibilityState", { value: ${JSON.stringify(state)}, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    })()`);
  await middleOf(
    "another app over the browser and away",
    () => seen("hidden"),
    () => seen("visible"),
  );
  if (pose !== null) {
    // the lid pressed on the way: the page ends as the other position's does, and once more brings this one back
    const lid = `document.querySelector("[data-pose-switch]").click()`;
    await hold(w, "upright");
    await p.eval(lid);
    await hold(w, "left", 60);
    await sleep(1500);
    await p.eval(lid);
    await sleep(1500);
    same("the lid pressed on the way", await p.eval(STANDS), plain);
    await hold(w, "upright");
  }
  return wrong.map((x) => `${name}: ${x}`);
}

/** Each turn frame by frame, the page in motion: the ways and the layouts of the phone that are drawn from the window's
 *  own first frame on, how long they take to settle, and whether the phone leaves its way to its new place. */
async function frames(p, hold, w) {
  const out = { wrong: [] };
  for (const [from, to] of [
    ["upright", "left"],
    ["left", "upright"],
    ["upright", "right"],
    ["right", "upright"],
    ["upright", "left"],
    ["left", "right"],
  ]) {
    await hold(w, from);
    await p.eval(`(() => {
      const log = (window.__turn = []);
      const t0 = performance.now();
      const root = document.documentElement;
      // read once the frame is laid out and drawn: before that the page has yet to hear of its stage's new size, and in
      // a window that came between two frames nothing was drawn yet
      const size = () => [root.clientWidth, root.clientHeight].join(" ");
      const drawn = new MessageChannel();
      const step = () => drawn.port2.postMessage(size());
      drawn.port1.onmessage = ({ data }) => {
        if (data !== size()) return void requestAnimationFrame(step);
        const e = [...document.querySelectorAll("[data-phone-keys] :is([data-lcd], [data-sub-display])")].find((x) => x.getClientRects().length > 0);
        const r = e?.getBoundingClientRect();
        log.push({
          t: Math.round(performance.now() - t0),
          window: size(),
          way: document.querySelector("[data-close-up]")?.dataset.closeUp ?? "whole",
          // as laid out, whatever moves it
          laid: e === undefined ? "none" : [e.offsetWidth, e.offsetHeight].join(" "),
          at: r === undefined ? null : [r.left, r.top, r.right, r.bottom].map((v) => Math.round(v)),
          away: document.querySelector('[data-immersive="on"]') !== null,
        });
        if (performance.now() - t0 < 2600) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    })()`);
    await hold(w, to, 1200);
    await sleep(1600);
    const log = await p.eval("window.__turn");
    const last = log.at(-1);
    const lies = (f) => {
      const [wide, high] = f.window.split(" ").map(Number);
      return wide > high;
    };
    // from the first frame of a window that lies as the last one does
    const own = log.slice(log.findIndex((f) => f.window !== log[0].window && lies(f) === lies(last)));
    const settled = own.findIndex((f, i) => own.slice(i).every((x) => x.laid === last.laid && x.way === last.way));
    const off = (f) => Math.max(...f.at.map((v, i) => Math.abs(v - last.at[i])));
    const move = own.slice(settled).map(off);
    const label = `${from} to ${to}`;
    const row = {
      ways: [...new Set(own.map((f) => f.way))],
      laid: [...new Set(own.map((f) => f.laid))],
      layouts: own
        .filter((f, i) => i === 0 || f.laid !== own[i - 1].laid)
        .map((f) => `${f.laid} at ${String(f.t - own[0].t)}`),
      frames: own.length,
      // every window it was drawn in, and when
      windows: own
        .filter((f, i) => i === 0 || f.window !== own[i - 1].window)
        .map((f) => `${f.window} at ${String(f.t - own[0].t)}`),
      // from the first frame of the turn to the last layout, and to the phone in its place
      settled: own[settled].t - own[0].t,
      ended: (own.slice(settled).find((f) => off(f) <= 1) ?? last).t - own[0].t,
      furthest: move[0],
    };
    out[label] = row;
    if (lies(log[0]) !== lies(last) && row.ways.length > 1)
      out.wrong.push(`${label}: shown as ${row.ways.join(", then ")} in the new window`);
    // the side the device's foot is at, said last, moves the arrow and by a hair the phone beside it
    const sizes = row.laid.map((x) => Number(x.split(" ")[0]));
    if (sizes.filter((v, i) => i === 0 || Math.abs(v / sizes[i - 1] - 1) > 0.02).length > 2)
      out.wrong.push(`${label}: ${String(row.laid.length)} layouts of the display: ${row.laid.join(", ")}`);
    const back = move.findIndex((v, i) => i > 0 && v > move[i - 1] + 2);
    if (back >= 0)
      out.wrong.push(`${label}: the phone goes back by ${String(move[back] - move[back - 1])} px on its way`);
    if (row.settled > 700) out.wrong.push(`${label}: laid out for ${String(row.settled)} ms`);
  }
  await folds(p, hold, w, out);
  return out;
}

/** The bar of a page on its side shown and hidden, and the keys put below the display and back where the page has a key
 *  for that, frame by frame: the display goes from its old box straight into its new one, never past either, and where it
 *  has far to go it does not jump. The keys that change their places are there at once: none is seen on its way. */
async function folds(p, hold, w, out) {
  await hold(w, "left");
  const own = await p.eval(`document.querySelector("[data-keys-at]") !== null`);
  for (const [label, press] of [
    ["bar shown", "[data-bar-toggle]"],
    ["bar hidden", "[data-bar-toggle]"],
    ...(own ? ["keys moved", "keys back"].map((x) => [x, "[data-keys-at]"]) : []),
  ]) {
    const found = await p.eval(`(async () => {
      const box = () => {
        const e = [...document.querySelectorAll("[data-phone-keys] :is([data-lcd], [data-sub-display])")].find((x) => x.getClientRects().length > 0);
        const r = e.getBoundingClientRect();
        return [r.left, r.top, r.width, r.height].map((v) => Math.round(v * 10) / 10);
      };
      const places = () => [...document.querySelectorAll("[data-phone-keys] :is([data-key], [data-pad])")]
        .map((e) => { const r = e.getBoundingClientRect(); return [r.left, r.top].map(Math.round).join(" "); }).sort().join();
      const out = [box()];
      const keys = new Set();
      document.querySelector("${press}").click();
      for (const t0 = performance.now(); performance.now() - t0 < 900; ) {
        await new Promise((ok) => requestAnimationFrame(ok));
        const now = box();
        if (String(now) !== String(out.at(-1))) out.push(now);
        keys.add(places());
      }
      return { boxes: out, keys: keys.size };
    })()`);
    const log = found.boxes;
    const [first, last] = [log[0], log.at(-1)];
    const past = log.map((b) =>
      Math.max(...b.map((v, i) => Math.max(Math.min(first[i], last[i]) - v, v - Math.max(first[i], last[i])))),
    );
    const far = Math.max(...first.map((v, i) => Math.abs(v - last[i])));
    out[label] = { from: first, to: last, boxes: log.length, past: Math.round(Math.max(...past) * 10) / 10 };
    if (Math.max(...past) > 1.5)
      out.wrong.push(`${label}: the display goes ${String(out[label].past)} px past its way`);
    if (far > 12 && log.length < 4) out.wrong.push(`${label}: the display jumps by ${String(Math.round(far))} px`);
    if (label.startsWith("keys") && found.keys > 1)
      out.wrong.push(`${label}: the keys are at ${String(found.keys)} places on their way`);
  }
}

/** The ways the phone on the page is shown, as View lists them. */
async function waysOf(p) {
  const at = await openView(p);
  const ways = await p.eval(
    `[...document.querySelectorAll('${at} [data-item^="as-"]')].filter((e) => !e.disabled).map((e) => e.dataset.item.slice(3))`,
  );
  await closeView(p);
  return ways.length === 0 ? ["whole"] : ways;
}

// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `display-zoom` scene, on the demo core's two phones that are held on their side, the communicator open, in
// *Screen and keys* and *Upright*: the display alone made larger and smaller by two fingers, by Ctrl with the wheel and
// by the View sheet, on windows as an iPhone's, an Android phone's, a tablet's and a computer's. At Fit, at twice that, at
// the largest and at the least size:
// - every key and every control of the page stands where it did, as large as it was, and the display is cut off in its
//   frame, clear of all of them;
// - a display larger or smaller than Fit is drawn at whole device pixels, and its canvas holds the display's own pixels;
// - on a display that takes touch a tap is the pen at the pixel under it, up to the edges it is cut off at (the demo
//   phone draws where it is touched); on one that does not, each of its words that is a key is pressed where it is seen.
// Two fingers are no pen: they draw nothing and press no word, also where a stroke was begun. What was between them is
// there as they lift, larger or only moved, and nothing is left on what moved. A finger on a key holds it on. The size is
// kept as the window turns and comes back, the other way about it has its own; and as the page's bar goes and comes.
// `--phones`, `--windows`: some of them, by commas; `--mode light`: the page light; `--shots DIR`: a picture of each look.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { barsCorner, closeView, keyCentre, openView, QUARTERS, sizeFit, state, stateWhen } from "./drive.mjs";
import { fingerAt } from "./haptics.mjs";

const PHONES = {
  wide: { name: "Wide phone", pen: true, key: "home" },
  communicator: { name: "Communicator", opens: true, key: "kb-stick-left" },
};

const none = { top: 0, right: 0, bottom: 0, left: 0 };
const phone = (width, height, dpr = 3, safe = none) => ({ width, height, dpr, finger: true, safe });
const sides = { top: 0, right: 59, bottom: 21, left: 59 };
const WINDOWS = {
  "430x739": phone(430, 739),
  "932x366": phone(932, 366, 3, sides),
  "805x368": phone(805, 368, 3, { ...none, bottom: 21, left: 59 }),
  "412x760": phone(412, 760, 2.625),
  "800x360": phone(800, 360, 2.625),
  "820x1180": phone(820, 1180, 2),
  "1440x900": { width: 1440, height: 900, dpr: 1, finger: false, safe: none },
};

/** A phone's display, its own pixels: as wide for both. */
const WIDE = 640;
/** What a sum of rounded halves of a pixel leaves. */
const HALF = 0.51;

/** What stands on the stage, in the page's pixels, and what the store says of the size. */
const READ = `(() => {
  const stage = document.querySelector("[data-close-up]");
  if (stage === null) return null;
  const boxOf = (e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; };
  const frame = stage.querySelector("[data-phone-scroll]");
  const holder = stage.querySelector("[data-scene-host]");
  const canvas = frame.querySelector("canvas");
  const keys = [...stage.querySelectorAll('[data-look]:not([data-look="word"]), [data-pad], [data-own]')];
  // where the size stands in the bar, its words make room for themselves there
  const bars = document.querySelector("[data-size-control]") ? [] : [...document.querySelectorAll("[data-bars] :is(button, a)")];
  const { phone, core } = window.__ngfxe.state();
  return {
    quarters: ${QUARTERS},
    way: stage.dataset.closeUp,
    frame: boxOf(frame),
    view: { ...boxOf(frame), ...(${QUARTERS} === 0 ? { w: frame.clientWidth, h: frame.clientHeight } : {}) },
    display: boxOf(canvas),
    canvas: [canvas.width, canvas.height],
    keys: keys.map((e) => ({ name: e.dataset.key ?? e.dataset.swap ?? "pad", ...boxOf(e) })),
    bars: bars.map(boxOf),
    words: [...frame.querySelectorAll('[data-look="word"]')].map((e) => ({ name: e.dataset.key, ...boxOf(e) })),
    left: holder.getAttribute("style").match(/scale|translate|transition|origin|will-change/g),
    layers: [frame, ...frame.querySelectorAll("*")].filter((e) => {
      const s = getComputedStyle(e);
      return s.willChange !== "auto" || s.filter !== "none" || (e !== canvas && s.transform !== "none");
    }).length,
    size: phone.size,
    scale: phone.scale,
    measure: phone.measure,
    edges: core?.keyEdges ?? null,
    scrolled: [frame.scrollLeft, frame.scrollTop],
    page: [scrollX, scrollY, visualViewport?.scale],
  };
})()`;

const shared = (a, b) => {
  const x = Math.max(a.x, b.x);
  const y = Math.max(a.y, b.y);
  const w = Math.min(a.x + a.w, b.x + b.w) - x;
  const h = Math.min(a.y + a.h, b.y + b.h) - y;
  return w > 0 && h > 0 ? { x, y, w, h } : null;
};
const same = (a, b, by = 0.1) => ["x", "y", "w", "h"].every((k) => Math.abs(a[k] - b[k]) < by);
const middle = ({ x, y, w, h }) => ({ x: x + w / 2, y: y + h / 2 });

export async function displayZoom({ page, url, opt }) {
  const some = (name, all) => opt(name, null)?.split(",") ?? Object.keys(all);
  const shots = opt("--shots", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const bad = [];
  const looks = [];
  for (const id of some("--phones", PHONES))
    for (const w of some("--windows", WINDOWS)) {
      const { name, pen = false, opens = false, key: held } = PHONES[id];
      const { width, height, dpr, finger, safe } = WINDOWS[w];
      const at = new URL(url);
      at.search = `?core=demo&still=1&skins=${id}`;
      const viewport = { width, height, deviceScaleFactor: dpr, mobile: finger };
      const mode = JSON.stringify(opt("--mode", "dark"));
      const preload = `try { localStorage.setItem("ngfxe.mode", ${mode}); } catch {}`;
      const { b, p, errors } = await page({ viewport, at: at.href, preload });
      let label = `${id} ${w}`;
      const wrong = (...why) => bad.push(...why.map((one) => ({ at: label, why: one })));
      const touch = (type, ...points) =>
        p.send("Input.dispatchTouchEvent", { type, touchPoints: points.map((q, i) => fingerAt(q.x, q.y, i)) });
      const mouse = (type, q, buttons, more = {}) =>
        p.send("Input.dispatchMouseEvent", { type, x: q.x, y: q.y, button: "left", buttons, clickCount: 1, ...more });
      const tap = async (q) => {
        if (finger) await touch("touchStart", q);
        else await mouse("mousePressed", q, 1);
        await sleep(40);
        if (finger) await touch("touchEnd");
        else await mouse("mouseReleased", q, 0);
        await sleep(80);
      };
      const read = () => p.eval(READ);
      /** The page once it stands still. */
      const settled = async () => {
        let was = "";
        return until(
          async () => {
            await sleep(120);
            const now = await read();
            const still = JSON.stringify(now) === was;
            was = JSON.stringify(now);
            return still && now !== null ? now : null;
          },
          8000,
          "the display still",
        );
      };
      const shot = async (look) => {
        if (shots === null) return;
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(
          join(shots, `zoom-${label} ${look}`.replaceAll(/[^a-z0-9.]+/g, "-") + ".png"),
          Buffer.from(data, "base64"),
        );
      };
      const choose = async (item) => {
        const sheet = await openView(p);
        const sel = JSON.stringify(`${sheet} [data-item="${item}"]`);
        const has = await p.eval(
          `document.querySelector(${sel})?.matches(':not(:disabled, [aria-disabled="true"], [data-disabled])') === true`,
        );
        if (has) await p.eval(`document.querySelector(${sel}).click()`);
        await sleep(200);
        await closeView(p);
        await sleep(300);
        return has;
      };
      /** A step of the size by Ctrl and the wheel over the display. */
      const wheel = async (dir) => {
        const q = middle((await read()).frame);
        await p.send("Input.dispatchMouseEvent", {
          type: "mouseWheel",
          ...q,
          deltaX: 0,
          deltaY: -120 * dir,
          modifiers: 2,
        });
        await sleep(60);
      };
      const turn = async (to) => {
        const [a, z] = to === "back" ? [width, height] : [height, width];
        await p.send("Emulation.setDeviceMetricsOverride", {
          width: a,
          height: z,
          deviceScaleFactor: dpr,
          mobile: finger,
        });
        await sleep(700);
      };
      /** The pixel of the display at a place on the page, in shares of its sides. */
      const shareAt = (s, q) => {
        const [a, z] = [(q.x - s.display.x) / s.display.w, (q.y - s.display.y) / s.display.h];
        return s.quarters === 1 ? [z, 1 - a] : s.quarters === -1 ? [1 - z, a] : [a, z];
      };
      const lines = pen ? 320 : 200;
      /** The place on the page of a pixel of the display. */
      const placeOf = (s, x, y) => {
        const [u, v] = [(x + 0.5) / WIDE, (y + 0.5) / lines];
        const [a, z] = s.quarters === 1 ? [1 - v, u] : s.quarters === -1 ? [v, 1 - u] : [u, v];
        return { x: s.display.x + a * s.display.w, y: s.display.y + z * s.display.h };
      };
      /** How many ways it was shown before this one, and in how many looks the pen was tried: no two taps are at one of
       *  the display's pixels. */
      let views = 0;
      let tried = 0;
      /** Which of the display's pixels round one of them are black. */
      const black = (x, y, round = 9) =>
        p.eval(`(() => {
          const c = document.querySelector("[data-close-up] [data-lcd] canvas");
          const k = c.width / ${WIDE};
          const at = [];
          for (let y = Math.max(0, ${y - round}); y <= Math.min(${lines - 1}, ${y + round}); y++)
            for (let x = Math.max(0, ${x - round}); x <= Math.min(${WIDE - 1}, ${x + round}); x++) {
              const [r, g, b] = c.getContext("2d").getImageData(Math.floor((x + 0.5) * k), Math.floor((y + 0.5) * k), 1, 1).data;
              if (r + g + b < 200) at.push(x + "," + y);
            }
          return at;
        })()`);
      /** The middle of what was drawn there since `was`; null: nothing. */
      const drawnSince = async (was, x, y, round) => {
        const now = (await black(x, y, round)).filter((q) => !was.includes(q)).map((q) => q.split(",").map(Number));
        if (now.length === 0) return null;
        const mid = (k) => (Math.min(...now.map((q) => q[k])) + Math.max(...now.map((q) => q[k]))) / 2;
        return [mid(0), mid(1)];
      };
      const penTaps = async (s) => {
        const seen = shared(s.display, s.view);
        const away = 2 + 3 * views;
        const [l, t, r, f] = [seen.x + away, seen.y + away, seen.x + seen.w - away, seen.y + seen.h - away];
        const far = [];
        const [mu, mv] = shareAt(s, middle(seen));
        tried++;
        // under the word in the middle, which is as black as a mark
        const mid = placeOf(s, Math.floor((mu * WIDE) / 64) * 64 + 5 * tried, Math.floor(mv * lines) + 40);
        for (const q of [mid, { x: l, y: t }, { x: r, y: t }, { x: r, y: f }, { x: l, y: f }]) {
          const [u, v] = shareAt(s, q);
          const want = [Math.floor(u * WIDE), Math.floor(v * lines)];
          const was = await black(...want);
          const on = await p.eval(
            `document.elementFromPoint(${q.x}, ${q.y})?.closest("[data-key], button, [data-lcd], [data-phone-scroll]")?.outerHTML.slice(0, 90) ?? null`,
          );
          await tap(q);
          const dot = await until(() => drawnSince(was, ...want), 1500, "a mark").catch(() => null);
          const off = dot === null ? null : Math.max(Math.abs(dot[0] - want[0]), Math.abs(dot[1] - want[1]));
          // a pointer's place is a CSS pixel's part, a dot three pixels wide
          if (off === null || off > 1.5)
            wrong(
              `the pen at ${want.join(", ")} (${Math.round(q.x)}, ${Math.round(q.y)}): ${dot?.join(", ") ?? "no mark"}; there was ${on}`,
            );
          else far.push(off);
        }
        // a tap beside the bar is the pen's alone
        if (await p.eval(`document.querySelector("[role=dialog], [role=menu]") !== null`)) {
          wrong("a tap of the pen opened something");
          await closeView(p);
        }
        return Math.max(0, ...far);
      };
      const wordTaps = async (s) => {
        let pressed = 0;
        for (const word of s.words) {
          const seen = shared(word, s.view);
          if (seen === null || seen.w < 6 || seen.h < 6) continue;
          const was = (await read()).edges;
          await tap(middle(seen));
          const { now } = await stateWhen(p, (o) => o.phone.keys_down.length === 0, 5000, "the word let go").then(
            async () => ({ now: (await read()).edges }),
          );
          if (was !== null && now !== was + 2) wrong(`${word.name} at ${JSON.stringify(seen)}: ${now - was} edges`);
          pressed++;
        }
        return pressed;
      };

      /** What is wrong with a look, `first` the same view at Fit. */
      const judged = async (look, first) => {
        const s = await settled();
        for (const [i, k] of s.keys.entries()) {
          if (first.keys[i] === undefined || !same(k, first.keys[i])) wrong(`${look}: ${k.name} moved`);
          const seen = shared(s.frame, s.display);
          if (seen !== null && shared(seen, k) !== null && Math.min(shared(seen, k).w, shared(seen, k).h) > HALF)
            wrong(`${look}: the display is over ${k.name}`);
        }
        if (s.keys.length !== first.keys.length) wrong(`${look}: ${s.keys.length} keys, not ${first.keys.length}`);
        if (JSON.stringify(s.bars) !== JSON.stringify(first.bars)) wrong(`${look}: the bar moved`);
        if (!same(s.frame, first.frame)) wrong(`${look}: another frame`);
        if (s.left !== null) wrong(`${look}: left on what moved: ${s.left.join(" ")}`);
        if (s.layers !== first.layers)
          wrong(`${look}: ${s.layers} parts with a layer of their own, not ${first.layers}`);
        if (s.page.join() !== first.page.join()) wrong(`${look}: the page is ${s.page.join()}`);
        const px = (Math.max(s.display.w, s.display.h) * dpr) / WIDE;
        if (s.size !== "fit") {
          if (Math.abs(px - s.scale) > 0.01) wrong(`${look}: ${px.toFixed(3)} pixels for each, not ${s.scale}`);
          if (s.canvas[0] !== WIDE) wrong(`${look}: a canvas ${s.canvas.join(" x ")}`);
          // but for what a browser's layout rounds, a 64th of a pixel at each box; and as it lies before it is scrolled:
          // a real screen's browser scrolls by whole device pixels, one told of another density here by whole CSS pixels
          const part = (n) => Math.abs(n * dpr - Math.round(n * dpr));
          const [l, t] = s.scrolled;
          const [x, y] = s.quarters === 1 ? [-t, l] : s.quarters === -1 ? [t, -l] : [l, t];
          if (Math.max(part(s.display.x + x), part(s.display.y + y)) > 0.16)
            wrong(`${look}: between the glass's pixels: ${JSON.stringify(s.display)}`);
        }
        const times = px / ((Math.max(first.display.w, first.display.h) * dpr) / WIDE);
        const reach = pen ? await penTaps(s) : await wordTaps(s);
        looks.push({ at: label, look, times: Math.round(times * 100) / 100, px: Math.round(px * 100) / 100, reach });
        await shot(look);
        return { ...s, times };
      };

      try {
        await p.send("Emulation.setSafeAreaInsetsOverride", { insets: safe });
        await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
        await p.eval(`document.querySelector(${JSON.stringify(`button[aria-label="Start ${name}"]`)}).click()`);
        await stateWhen(p, (s) => s.phone?.open && s.phone.state === "running", 20000, "the phone running");
        if (opens) {
          await p.eval(`document.querySelector('[data-pose-switch="open"]')?.click()`);
          await stateWhen(p, (s) => s.phone.pose === "open", 5000, "the phone open");
        }
        for (const view of ["as-large", "as-upright"]) {
          label = `${id} ${w} ${view}`;
          if (!(await choose(view))) continue;
          await sleep(600);
          views++;
          const fit = await settled();
          if (fit.size !== "fit") wrong(`it begins at ${JSON.stringify(fit.size)}`);
          await judged("fit", fit);
          const { least, most } = fit.measure;
          /** Steps by the wheel until the size is `n` pixels for each of the display's. A turn of the wheel is a step or a
           *  part of one, by the screen's density. */
          const to = async (n) => {
            for (let i = 0; i < 40; i++) {
              const { scale, size } = await read();
              if (scale === n && size !== "fit") return;
              await wheel(scale < n || (scale === n && size === "fit" && n > fit.measure.fit) ? 1 : -1);
            }
          };
          const fitPx = (Math.max(fit.display.w, fit.display.h) * dpr) / WIDE;
          await to(Math.min(most, Math.round(2 * fitPx)));
          await judged("twice", fit);
          await to(most);
          const largest = await judged("largest", fit);
          if (largest.scale !== most) wrong(`the largest is ${largest.scale}, not ${most}`);
          if (!finger) {
            // the wheel alone goes over it, and presses none of the phone's keys
            const was = await read();
            await p.send("Input.dispatchMouseEvent", {
              type: "mouseWheel",
              ...middle(was.frame),
              deltaX: 40,
              deltaY: 60,
            });
            await sleep(400);
            const now = await read();
            const by = [was.display.x - now.display.x, was.display.y - now.display.y].map(Math.round);
            if (by.join() !== "40,60") wrong(`the wheel scrolled ${by.join()}`);
            if (now.edges !== was.edges) wrong("the wheel pressed a key");
          }
          await to(least);
          const smallest = await judged("least", fit);
          if (smallest.times < 0.35 || smallest.times > 0.77) wrong(`the least is ${smallest.times.toFixed(2)} of Fit`);
          const middles = [smallest, fit].map((s) => middle(s.display));
          if (Math.hypot(middles[0].x - middles[1].x, middles[0].y - middles[1].y) > 1)
            wrong("the least is not about its middle");
          await sizeFit(p);
          const again = await settled();
          // at Fit it is moved to the glass's pixels by itself, less than one of them
          if (again.size !== "fit" || !same(again.display, fit.display, 1 / dpr))
            wrong(`Fit is another: ${JSON.stringify([fit.display, again.display, fit.size, again.size])}`);

          if (finger) {
            /** Two fingers at `a` and `z`, `after` ms one after the other, on to `a1` and `z1`, and up. */
            const two = async (a, z, a1, z1, after = 0) => {
              await touch("touchStart", a);
              if (after > 0) await sleep(after);
              await touch("touchStart", a, z);
              const on = (p0, p1, k) => ({ x: p0.x + (p1.x - p0.x) * k, y: p0.y + (p1.y - p0.y) * k });
              for (let i = 1; i <= 10; i++) {
                await touch("touchMove", on(a, a1, i / 10), on(z, z1, i / 10));
                await sleep(16);
              }
              const during = await read();
              await touch("touchEnd");
              await sleep(400);
              return during;
            };
            const c = middle(shared(fit.display, fit.frame));
            const side = (q, by) => (fit.quarters === 0 ? { x: q.x + by, y: q.y } : { x: q.x, y: q.y + by });
            // spread from a fifth to the left of the middle: what was between them stays there
            const mid = side(c, -30);
            const holds = shareAt(fit, mid);
            const before = await read();
            const during = await two(side(mid, -30), side(mid, 30), side(mid, -79), side(mid, 79));
            if (during.left === null) wrong("two fingers: nothing goes with them");
            if (JSON.stringify(during.canvas) !== JSON.stringify(before.canvas))
              wrong("two fingers: drawn anew on the way");
            const spread = await judged("spread", fit);
            if (spread.times < 1.7) wrong(`spread to ${spread.times.toFixed(2)} of Fit`);
            const [u, v] = shareAt(spread, mid);
            const share = (d, s) =>
              Math.abs(d) *
              (s === "x" ? Math.max(spread.display.w, spread.display.h) : Math.min(spread.display.w, spread.display.h));
            const cut = shared(spread.display, spread.frame);
            const long = fit.quarters === 0 ? cut.w < spread.display.w - 1 : cut.h < spread.display.h - 1;
            if (long && share(u - holds[0], "x") > 2)
              wrong(`spread: the place between them is ${share(u - holds[0], "x").toFixed(1)} off`);
            const high = fit.quarters === 0 ? cut.h < spread.display.h - 1 : cut.w < spread.display.w - 1;
            if (high && share(v - holds[1], "y") > Math.max(spread.frame.h, spread.frame.w))
              wrong("spread: far off up and down");
            // moved alone, a stroke or a word begun 200 ms before
            const from = await read();
            const [pu, pv] = shareAt(from, side(mid, 60));
            const place = [Math.floor(pu * WIDE), Math.floor(pv * lines)];
            const blank = pen ? await black(...place) : [];
            await two(side(mid, -30), side(mid, 30), side(mid, 10), side(mid, 70), pen ? 200 : 0);
            const moved = await settled();
            const by = fit.quarters === 0 ? moved.display.x - from.display.x : moved.display.y - from.display.y;
            if (Math.abs(by - 40) > 1.5) wrong(`two fingers moved it ${by.toFixed(1)}, not 40`);
            if (moved.scale !== from.scale) wrong("moved: another size");
            // the pen's own way ended where the second finger came
            if (pen) {
              if ((await drawnSince(blank, ...place)) !== null) wrong("two fingers drew");
            }
            if (!pen && moved.words.length > 0) {
              // both on a word: no press
              const word = moved.words
                .map((x) => shared(x, moved.frame))
                .find((x) => x !== null && Math.min(x.w, x.h) > 12);
              if (word !== undefined) {
                const q = middle(word);
                const was = (await read()).edges;
                await two(q, side(q, -80), side(q, 4), side(q, -100), 30);
                if ((await read()).edges !== was) wrong("two fingers pressed a word");
                await two(side(mid, -60), side(mid, 60), side(mid, -60), side(mid, 60));
              }
            }
            // one finger on a key, another on the display: the key is held, the size as it was
            const was = await settled();
            const on = await keyCentre(p, held);
            await touch("touchStart", on);
            await stateWhen(p, (s) => s.phone.keys_down.length === 1, 5000, "the key held");
            await touch("touchStart", on, c);
            for (let i = 1; i <= 6; i++) await touch("touchMove", on, side(c, -10 * i));
            const kept = (await state(p)).phone.keys_down.length;
            await touch("touchEnd");
            await stateWhen(p, (s) => s.phone.keys_down.length === 0, 5000, "the key let go");
            if (kept !== 1) wrong("a finger on a key was one of two");
            const now = await settled();
            if (now.scale !== was.scale) wrong("a finger on a key changed the size");

            // the window turned and back, then the bar away and back
            await turn("over");
            await sleep(400);
            await turn("back");
            const returned = await settled();
            if (returned.way !== was.way || returned.scale !== was.scale || returned.size === "fit")
              wrong(`turned and back: ${returned.way} at ${returned.scale}, not ${was.way} at ${was.scale}`);
            await shot("turned-back");
            // only a phone's window has a bar that goes
            if (Math.min(width, height) >= 500) continue;
            const corner = await barsCorner(p);
            await tap(corner);
            await sleep(900);
            const alone = await settled();
            if (alone.scale !== was.scale || alone.size === "fit") wrong(`without the bar at ${alone.scale}`);
            await judged("bar away", alone);
            await tap(await barsCorner(p));
            await sleep(900);
            const back = await settled();
            if (back.scale !== was.scale || !same(back.display, returned.display))
              wrong(`the bar back: ${JSON.stringify([returned.display, back.display])}`);
          }
        }
        if (views === 0) wrong("no view to choose");
        if (errors.length > 0) wrong(...errors);
      } catch (e) {
        wrong(e instanceof Error ? e.message : String(e));
        await shot("failed").catch(() => undefined);
      } finally {
        await b.close();
      }
    }
  return { ok: bad.length === 0, looks: looks.length, bad, sizes: looks };
}

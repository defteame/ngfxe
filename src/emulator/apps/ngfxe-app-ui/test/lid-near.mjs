// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `lid-near` scene (`--die`: a 9500's modem image, its DiskOnChip beside it as `final.nand`): a finger that
// misses a key opens no lid. The closed phone runs in a phone's window of three widths, in one held sideways and in a
// desktop's. In each, no point of a grid round every key takes the lid within `KEEP` of the key's outline, also of the
// open phone's; taps beside each key, on all its sides, leave the phone closed; the lid's sign opens it, and the bar's
// button closes it. The sign's words, there until the lid was used once, take it to their end. Then the browser holds
// the sound back until a tap: one on the case's edge, which would open the phone, gives the sound alone, one on the sign
// opens the phone too, and with the sound there the edge does again.
//
// `shots`: a folder for a picture of each window.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { barBack, powerOn, state } from "./drive.mjs";

/** Widths and heights; the last one has a mouse. */
const WINDOWS = [
  [320, 568],
  [360, 740],
  [393, 852],
  [852, 393],
  [1440, 900],
];
/** How far from a key the lid stays, less what a rounded outline may be off, CSS pixels. */
const KEEP = 20 - 0.5;
/** How far beside a key's outline it is tapped, CSS pixels. */
const MISSES = [7, 16];
/** How long the page takes no press after the lid moved, and the lid's edge none after a tap gave the sound, ms. */
const CALM_MS = 900;

/** Whether the lid is taken at a point. */
const TAKES = `(x, y) => document.elementFromPoint(x, y)?.closest("[data-lid-edge] button") != null`;

/** The last point of the words beside the sign, and whether it takes the lid; null where the sign stands alone. */
const WORDS_END = `(() => {
  const words = document.querySelector("[data-lid-told]")?.getBoundingClientRect();
  if (words === undefined) return null;
  const [x, y] = [words.right - 1, (words.top + words.bottom) / 2];
  return { x, y, takes: (${TAKES})(x, y) };
})()`;

/** A key's outline as it is now. */
const BOX_OF = `(name) => {
  const e = [...document.querySelectorAll("[data-phone-keys] [data-key]")].find(
    (e) => e.dataset.key === name && !e.closest("[inert]") && e.getBoundingClientRect().width > 0,
  );
  const r = e.getBoundingClientRect();
  return [r.left, r.top, r.right, r.bottom];
}`;

/** What the page has: each key's outlines, the points within `KEEP` of one that take the lid, how many were tried, the
 *  middle of the sign, and points on the case's edge that take the lid well away from the sign. */
const SEEN = `(() => {
  const box = (e) => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; };
  const takes = ${TAKES};
  const keys = [...document.querySelectorAll("[data-phone-keys] [data-key]")]
    .filter((e) => !e.closest("[inert]"))
    .map((e) => ({ name: e.dataset.key, box: box(e) }))
    .filter(({ box: [l, t, r, b] }) => r > l && b > t);
  let tried = 0;
  const wrong = [];
  for (const { name, box: [l, t, r, b] } of keys)
    for (let y = t - ${String(KEEP)}; y <= b + ${String(KEEP)}; y += 1.5)
      for (let x = l - ${String(KEEP)}; x <= r + ${String(KEEP)}; x += 1.5) {
        if (Math.hypot(Math.max(l - x, 0, x - r), Math.max(t - y, 0, y - b)) >= ${String(KEEP)}) continue;
        tried++;
        if (takes(x, y)) wrong.push([name, Math.round(x), Math.round(y)]);
      }
  const handle = document.querySelector("[data-lid-handle]");
  if (handle === null) return null;
  const [l, t, r, b] = box(handle);
  const sign = { x: (l + r) / 2, y: (t + b) / 2 };
  const [el, et, er, eb] = box(document.querySelector("[data-lid-edge] button"));
  const edge = [];
  for (let y = et; y < eb; y += 4)
    for (let x = el; x < Math.min(er, innerWidth); x += 2)
      if (takes(x, y) && Math.hypot(x - sign.x, y - sign.y) > 70) edge.push({ x, y });
  return { keys, tried, wrong, sign, takesSign: takes(sign.x, sign.y), edge };
})()`;

export async function lidNearScene({ page, importDie, tap, at, preload, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const { b, p, errors } = await page({ dsp: null, at, preload });
  const steps = [];
  const pose = async () => (await state(p))?.phone.pose;
  const posed = (id, what) => until(async () => ((await pose()) === id ? true : null), 8000, what);
  const held = async () => (await state(p)).sound.held;
  try {
    await importDie(p);
    await powerOn(p);
    const window = async (width, height) => {
      const finger = width < 1000;
      await p.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: finger });
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: finger, maxTouchPoints: finger ? 5 : 1 });
      return finger;
    };
    // the sign's words, until the lid was used once: their far end takes it as the sign does
    for (const [width, height] of WINDOWS) {
      await window(width, height);
      await sleep(CALM_MS);
      const end = await p.eval(WORDS_END);
      if (end !== null) steps.push({ width, name: "the sign's words take the lid to their end", ok: end.takes, end });
    }
    steps.push({ name: "the sign has its words somewhere", ok: steps.length > 0 });
    for (const [width, height] of WINDOWS) {
      const finger = await window(width, height);
      const press = (c) => (finger ? tap(p, c) : p.click(c.x, c.y));
      const step = (name, ok, more = {}) => {
        steps.push({ width, name, ok, ...more });
      };
      /** The phone as it stands once it has stopped growing or shrinking. */
      const stands = async () => {
        let last = "";
        return until(
          async () => {
            const now = await p.eval(SEEN);
            const said = JSON.stringify(now?.keys);
            if (now !== null && said === last) return now;
            last = said;
            await sleep(300);
            return null;
          },
          15_000,
          `the closed phone at ${String(width)}`,
        );
      };
      const close = async () => {
        await sleep(CALM_MS);
        // open, it has the whole screen of a phone held sideways: the bar is away until its arrow brings it
        await barBack(p);
        await press(
          await p.eval(`(() => {
          const r = document.querySelector("[data-pose-switch]").getBoundingClientRect();
          return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
        })()`),
        );
        await posed("closed", "the phone closed");
        await sleep(CALM_MS);
      };
      const now = await stands();
      if (shots) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `lid-near-${String(width)}.png`), Buffer.from(data, "base64"));
      }
      step("no point near a key takes the lid", now.keys.length > 10 && now.wrong.length === 0, {
        keys: now.keys.length,
        tried: now.tried,
        wrong: now.wrong.slice(0, 8),
      });
      const opened = [];
      const boxOf = (name) => p.eval(`(${BOX_OF})(${JSON.stringify(name)})`);
      for (const { name } of now.keys) {
        // the phone moves by itself where a word on it comes or goes at the stage's foot, as the start's "The telephone
        // is off" does: each key is tapped beside where it is now, and again where the phone moved meanwhile
        for (let tries = 1; ; tries++) {
          const box = await boxOf(name);
          const [l, t, r, u] = box;
          const [mx, my] = [(l + r) / 2, (t + u) / 2];
          for (const d of MISSES)
            for (const [x, y] of [
              [r + d, my],
              [l - d, my],
              [mx, t - d],
              [mx, u + d],
            ])
              if (x > 0 && y > 0 && x < width && y < height) await press({ x, y });
          const opens = (await pose()) !== "closed";
          if (opens) await close();
          const moved = String(await boxOf(name)) !== String(box);
          if (moved && tries < 4) {
            await stands();
            continue;
          }
          if (opens || moved) opened.push(moved ? `${name}: the phone keeps moving` : name);
          break;
        }
      }
      const then = await stands();
      step("taps beside each key leave it closed", opened.length === 0 && then.wrong.length === 0, {
        opened,
        wrong: then.wrong.slice(0, 8),
        moved: String(then.keys[0].box) !== String(now.keys[0].box),
      });
      await press(then.sign);
      step("the sign opens it", then.takesSign && (await posed("open", "the phone open").catch(() => false)));
      // the open phone has its lid's edge beside other keys, where the page shows it whole
      await sleep(CALM_MS);
      const open = await p.eval(SEEN);
      if (open !== null)
        step("no point near a key of the open phone takes the lid", open.keys.length > 10 && open.wrong.length === 0, {
          keys: open.keys.length,
          tried: open.tried,
          wrong: open.wrong.slice(0, 8),
        });
      await close();

      // the browser holds the sound back, as it does on a page no one has touched
      const hold = async () => {
        await p.eval("Promise.all(window.__soundTap.contexts.map((c) => c.suspend())).then(() => undefined)");
        await until(async () => ((await held()) ? true : null), 8000, "the sound held back");
      };
      const { edge: all } = await stands();
      const edge = all[Math.floor(all.length / 2)];
      await hold();
      const alone = await stands();
      await press(edge);
      const gives = await until(async () => ((await held()) ? null : true), 8000, "the sound there").catch(() => false);
      await sleep(CALM_MS);
      const shut = (await pose()) === "closed";
      step("a tap for the sound opens nothing", gives && alone.edge.length === 0 && shut, { gives, shut, edge });
      if (!shut) await close();
      const again = () => p.eval(`(${TAKES})(${String(edge.x)}, ${String(edge.y)})`);
      await until(again, 8000, "the edge there again");
      await press(edge);
      step("the edge opens it", await posed("open", "the phone open").catch(() => false));
      await close();
      await hold();
      await press((await stands()).sign);
      step("the sign opens it, the sound held", await posed("open", "the phone open").catch(() => false));
      await close();
    }
    return { ok: steps.every((s) => s.ok) && errors.length === 0, steps, errors };
  } finally {
    await b.close();
  }
}

// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `size-memory` scene: what a page holds of a phone with a wide display (--die: the 7710's, or another such)
// while its photo is made larger and smaller on a phone's window, twenty steps between Fit and the largest size there.
// A phone's browser ends a page for its memory (Safari's reload), and a photo of 40 million device pixels, its display
// drawn whole in the core and its shadow filtered at that size, took over 4 GB. The phone stands still, so that nothing
// but its size changes. At each size, counted from the page as laid out (four octets a device pixel), so the same in
// every browser and on every machine:
// - **photo**: the picture's box; **filtered**: each element of the phone drawn through a filter (its shadow, and the glow
//   of typing, seen or not) at the size it is drawn at; **canvas**: each canvas's backing (the display's own pixels,
//   which the browser enlarges).
// Held:
// - the largest size is the one the display last stands whole on the glass at, or the photo last keeps to its pixels at
//   (`src/model/skin/scene.ts`'s `mostScale`);
// - photo, filtered and canvas together at most `CAPS.fit` and `CAPS.large` MB;
// - back at Fit, the same as before the first step to the octet, and the core's own memory (which never shrinks) grown by
//   at most `CAPS.core` MB over all steps: it draws no frame larger than the display.
//
// In WebKit on Linux (`--browser webkit`), beside it, the memory of the page's process, against a minute untouched
// before the first step: over all steps at most `CAPS.webkit` MB more, and a minute after the last, back at Fit, at most
// `CAPS.kept` MB more (measured: 521 to 537, and 132 to 153). The steps took 1,357 and 1,501 MB while the photo went to
// eight times its size and the core drew the display as large. Judged where the C library gives large blocks back at
// once (`MALLOC_MMAP_THRESHOLD_` and `MALLOC_TRIM_THRESHOLD_`, 262144 each).
import { readdirSync, readFileSync } from "node:fs";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { closeView, openView, powerOn, runFor, state } from "./drive.mjs";

/** An iPhone 14 Pro Max's window, touch. */
const IPHONE = { width: 430, height: 932, deviceScaleFactor: 3, mobile: true };

/** The steps taken, there and back. */
const STEPS = 20;

const MB = 1024 * 1024;

/** The ceilings, MB (module head). */
export const CAPS = { fit: 52, large: 105, core: 2, webkit: 700, kept: 200 };

/** A step of the size: Ctrl and the wheel over the stage. */
const WHEEL = (dir) =>
  `(document.querySelector("[data-phone-scroll]").dispatchEvent(new WheelEvent("wheel", { deltaY: ${String(-120 * dir)}, ctrlKey: true, bubbles: true, cancelable: true })), true)`;

/** What the page holds of the phone, octets (module head), and the picture's size, device pixels. */
const HELD = `(() => {
  const px = 4 * devicePixelRatio ** 2;
  const box = (e) => Math.round(e.offsetWidth * e.offsetHeight * px);
  const all = [...document.querySelectorAll("[data-phone-scroll] *")].filter((e) => e instanceof HTMLElement);
  const sum = (list) => list.reduce((a, b) => a + b, 0);
  const pictures = all.filter((e) => e instanceof HTMLImageElement);
  const filtered = all.filter((e) => { const cs = getComputedStyle(e); return cs.filter !== "none" && cs.display !== "none"; });
  const canvases = [...document.querySelectorAll("canvas")];
  return {
    photo: sum(pictures.map(box)),
    filtered: sum(filtered.map(box)),
    canvas: sum(canvases.map((c) => 4 * c.width * c.height)),
    picture: pictures.map((e) => [Math.round(e.offsetWidth * devicePixelRatio), Math.round(e.offsetHeight * devicePixelRatio)]),
    display: [...document.querySelectorAll("[data-phone-scroll] [data-lcd] canvas")].map((c) => { const r = c.getBoundingClientRect(); return [Math.round(r.width * devicePixelRatio), Math.round(r.height * devicePixelRatio)]; }),
  };
})()`;

/** The scene, over the harness's helpers (`page`, `importDie`, `steps`, `browser`). */
export async function sizeMemory({ page, importDie, steps, browser }) {
  const { b, p, errors } = await page({ viewport: IPHONE, dsp: null });
  try {
    await importDie(p);
    await powerOn(p, steps);
    // on a phone's window such a phone starts at its screen and keys: its photo chosen
    if (await p.eval(`document.querySelector("[data-close-up]") !== null`)) await choose(p, "as-whole");
    await until(
      () => p.eval(`document.querySelector("[data-phone-scroll] img")?.complete === true`),
      60000,
      "the photo",
    );
    await runFor(p, 0);
    await sleep(3000);
    const read = async (settled = false) => {
      if (settled) {
        // the page's process gives back what it no longer needs for most of a minute, a collection at a time
        for (let again = browser === "webkit" ? 2 : 0; ; again--) {
          await p.send("HeapProfiler.collectGarbage");
          await sleep(4000);
          if (again === 0) break;
          await sleep(22000);
        }
      }
      const s = await state(p);
      const held = await p.eval(HELD);
      const core = Math.round((s.core?.stats?.wasm_bytes ?? 0) / MB);
      const mb = Math.round(((held.photo + held.filtered + held.canvas) / MB) * 10) / 10;
      return { scale: s.phone.scale, fit: s.phone.fit, mb, core, process: ofPage(browser), ...held };
    };
    // (a build that names no largest size offers all eight)
    const most = (await state(p)).phone.measure.most ?? 8;
    const before = await read(true);
    const sizes = [before];
    let peak = before.process;
    let dir = 1;
    for (let taken = 0; taken < STEPS; taken++) {
      const was = (await state(p)).phone;
      if (was.scale >= most) dir = -1;
      if (was.scale <= before.scale) dir = 1;
      await p.eval(WHEEL(dir));
      const at = Date.now();
      await until(
        async () => {
          peak = Math.max(peak ?? 0, ofPage(browser) ?? 0) || null;
          const now = (await state(p)).phone;
          return now.scale !== was.scale || now.size !== was.size ? now : null;
        },
        10000,
        `a step from ${String(was.scale)}`,
      );
      while (Date.now() - at < 1000) {
        peak = Math.max(peak ?? 0, ofPage(browser) ?? 0) || null;
        await sleep(15);
      }
      sizes.push(await read());
    }
    await choose(p, "fit");
    await sleep(2000);
    const after = await read(true);
    const large = sizes.reduce((a, s) => (s.scale > a.scale ? s : a));
    const [w, h] = large.display[0] ?? [0, 0];
    const [long, short] = [IPHONE.height, IPHONE.width].map((v) => v * IPHONE.deviceScaleFactor);
    const same = ["photo", "filtered", "canvas"].every((k) => after[k] === before[k]);
    const judged = before.process !== null && process.env.MALLOC_TRIM_THRESHOLD_ !== undefined;
    const lines = {
      sizes: sizes.length === STEPS + 1 && large.scale === most && large.scale > before.scale,
      display: Math.max(w, h) <= long && Math.min(w, h) <= short,
      fit: before.mb <= CAPS.fit,
      large: large.mb <= CAPS.large,
      back: after.fit && same,
      core: after.core - before.core <= CAPS.core,
      process: !judged || peak - before.process <= CAPS.webkit,
      kept: !judged || after.process - before.process <= CAPS.kept,
      errors: errors.length === 0,
    };
    return {
      ok: Object.values(lines).every(Boolean),
      lines,
      caps: CAPS,
      most,
      before,
      large,
      after,
      peak,
      sizes: sizes.map((s) => [s.scale, s.mb, s.core, s.process]),
      errors,
    };
  } finally {
    await b.close();
  }
}

/** An item of the View sheet chosen. */
async function choose(p, item) {
  const sheet = await openView(p);
  await p.eval(`document.querySelector(${JSON.stringify(`${sheet} [data-item="${item}"]`)}).click()`);
  await closeView(p);
}

/** The memory of the page's process, MB: WebKit's on Linux, the largest under this one, without the program's files;
 *  null anywhere else. */
function ofPage(browser) {
  if (browser !== "webkit" || process.platform !== "linux") return null;
  const read = (f) => {
    try {
      return readFileSync(f, "utf8");
    } catch {
      return "";
    }
  };
  const all = readdirSync("/proc").filter((d) => /^\d+$/.test(d));
  const parent = new Map(all.map((d) => [d, /^PPid:\s+(\d+)/m.exec(read(`/proc/${d}/status`))?.[1]]));
  const under = (d) => {
    for (let at = d, n = 0; at !== undefined && n < 32; at = parent.get(at), n++)
      if (at === String(process.pid)) return true;
    return false;
  };
  const kb = (d) => {
    const s = read(`/proc/${d}/status`);
    return ["RssAnon", "RssShmem"].reduce(
      (a, k) => a + Number(new RegExp(`^${k}:\\s+(\\d+)`, "m").exec(s)?.[1] ?? 0),
      0,
    );
  };
  const most = Math.max(0, ...all.filter((d) => /WebProcess/.test(read(`/proc/${d}/cmdline`)) && under(d)).map(kb));
  return most > 0 ? Math.round(most / 1024) : null;
}

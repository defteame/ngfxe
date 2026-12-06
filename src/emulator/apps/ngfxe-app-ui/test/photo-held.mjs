// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `photo-held` scene: a photo whose picture comes late is drawn once it comes. On an iPhone's window (430 x
// 932 at 3 dppx, touch), each photo of the die's phone (`NGFXE_PHOTO_HELD_SKINS`, comma-separated; the 6220's by
// default) is started from the address twice: once as it comes, then with its picture's bytes held back (the DevTools'
// Fetch, past the cache and the page's worker) until the phone runs with its screen lit, a moment more, then let
// through. While held, the screen is in the page and nothing of the photo is (no picture, silhouette or light), so
// nothing is painted that the picture must later be painted into: with them painted first, iPhone WebKit showed the
// face near black until a pinch. Chrome paints the face either way, so the scene checks what is in the page while held.
// Each time, once the picture has loaded and the page settled, the composited face (a screenshot of the picture's box,
// the screens left out) must keep at least `KEPT` of its lightness as it came.
//
// The page, the die's import and the machine's steps are the harness's (`h`: e2e.mjs's `page`, `importDie`, `steps`);
// the driving is drive.mjs's.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { powerOn, state } from "./drive.mjs";

/** An iPhone 14 Pro Max's window, touch. */
const IPHONE = { width: 430, height: 932, deviceScaleFactor: 3, mobile: true };

/** The photos: the 6220's grey and pink looks (front and back); a run may name others. */
const SKINS = (process.env.NGFXE_PHOTO_HELD_SKINS ?? "rh-20/grey,rh-20/pink").split(",");

/** The DSP the page asks for (`?dsp=`): HLE, on which the 6220 lights its screen; a run may name `lle` (on HLE the 3220
 *  and the 5140 never lit their screens in 3 min). */
const DSP = process.env.NGFXE_PHOTO_HELD_DSP ?? "hle";

/** How long the picture is held once the phone runs with its screen lit, ms. */
const HOLD_MS = 1500;

/** How long the page is left once the picture has loaded, ms. */
const SETTLE_MS = 1500;

/** The share of the face's lightness as it came that the held face keeps at least. */
export const KEPT = 0.85;

/** The picture's box as laid out (its part in the window) and the screens over it, client pixels; whether its picture
 *  has loaded. */
const FACE = `(() => {
  const img = document.querySelector("[data-phone-keys] img");
  if (!img) return null;
  const box = img.parentElement;
  const b = box.getBoundingClientRect();
  const x0 = Math.max(b.left, 0), y0 = Math.max(b.top, 0);
  const x1 = Math.min(b.right, innerWidth), y1 = Math.min(b.bottom, innerHeight);
  const screens = [...box.querySelectorAll("[data-lcd], canvas:not([data-light])")].map((e) => {
    const r = e.getBoundingClientRect();
    return [r.left - x0, r.top - y0, r.right - x0, r.bottom - y0];
  });
  return {
    clip: { x: x0, y: y0, width: x1 - x0, height: y1 - y0 },
    screens,
    loaded: img.complete && img.naturalWidth > 0,
    src: img.getAttribute("src"),
  };
})()`;

/** What of the photo is in the page: its screens and what is painted of it (pictures, silhouettes' shadow and glow,
 *  lights' blooms and glows, the keypad's). */
const PAINTED = `(() => {
  const keys = document.querySelector("[data-phone-keys]");
  const stage = keys?.querySelector('[class*="photoStage"]');
  if (!stage) return null;
  return {
    screens: stage.querySelectorAll("[data-lcd]").length,
    pictures: stage.querySelectorAll("img").length,
    silhouettes: stage.querySelectorAll('[class*="photoShadow"], [class*="photoGlow"]').length,
    lights: stage.querySelectorAll("[data-light]").length,
  };
})()`;

/** The scenes, over the harness's `h`. */
export function photoHeldScenes(h) {
  return { test_photo_held: () => photoHeld(h) };
}

/** The face's mean lightness 0–1 (Rec. 709 luma), the screens left out, of a screenshot of `face`'s clip at device
 *  pixels (`dpr` per CSS pixel). */
function lightness(png, face, dpr) {
  const { w, h, px } = pngPixels(png);
  const out = face.screens.map(([l, t, r, b]) => [l * dpr, t * dpr, r * dpr, b * dpr]);
  let sum = 0;
  let n = 0;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (out.some(([l, t, r, b]) => x >= l && x < r && y >= t && y < b)) continue;
      const i = 4 * (y * w + x);
      sum += (0.2126 * px[i] + 0.7152 * px[i + 1] + 0.0722 * px[i + 2]) / 255;
      n++;
    }
  }
  return n > 0 ? sum / n : 0;
}

async function photoHeld({ page, importDie, steps, opt }) {
  const shots = opt("--shots") ?? null;
  if (shots) mkdirSync(shots, { recursive: true });
  const rows = [];
  const errors = [];
  const { b, p, errors: own } = await page({ viewport: IPHONE, dsp: DSP });
  try {
    await importDie(p);
    await powerOn(p, steps);
    const key = (await state(p)).phone.key;
    // every request through the network (no cache, no worker); a skin's pictures held while `holding`, the rest let
    // through
    let holding = false;
    const held = [];
    await p.send("Network.enable", {});
    await p.send("Network.setCacheDisabled", { cacheDisabled: true });
    await p.send("Network.setBypassServiceWorker", { bypass: true });
    await p.send("Fetch.enable", { patterns: [{ urlPattern: "*/skins/*", requestStage: "Request" }] });
    const off = b.cdp.on((m) => {
      if (m.method !== "Fetch.requestPaused" || m.sessionId !== p.sessionId) return;
      const { requestId, request } = m.params;
      if (holding && /\.(webp|png|jpg)(\?|$)/.test(request.url)) held.push({ requestId, url: request.url });
      else p.send("Fetch.continueRequest", { requestId }).catch(() => {});
    });
    const release = async () => {
      holding = false;
      for (const r of held.splice(0)) await p.send("Fetch.continueRequest", { requestId: r.requestId }).catch(() => {});
    };
    /** The phone started from the address in `skin`, its picture held until its screen is lit if `hold`; returns the
     *  face once loaded and settled. */
    const load = async (skin, hold) => {
      holding = hold;
      const at = new URL(await p.eval("location.href"));
      at.searchParams.set("power", key);
      at.searchParams.set("skin", skin);
      at.searchParams.set("scale", "0");
      const t0 = Date.now();
      await p.send("Page.navigate", { url: at.href });
      await until(
        async () => {
          const s = await state(p).catch(() => null);
          return s?.phone?.powered && s.phone.display_light > 0 ? s : null;
        },
        180000,
        "the phone on, its screen lit",
      );
      const lit = Date.now() - t0;
      let heldUrls = [];
      let whileHeld = null;
      if (hold) {
        await sleep(HOLD_MS);
        whileHeld = await p.eval(PAINTED);
        heldUrls = held.map((r) => r.url.replace(/^.*\/skins\//, "skins/"));
        await release();
      }
      const face = await until(
        async () => {
          const f = await p.eval(FACE);
          return f?.loaded ? f : null;
        },
        30000,
        "the photo's picture loaded",
      );
      await sleep(SETTLE_MS);
      const now = await p.eval(FACE);
      const s = await state(p);
      const { data } = await p.send("Page.captureScreenshot", { format: "png", clip: { ...now.clip, scale: 1 } });
      const png = Buffer.from(data, "base64");
      if (shots) writeFileSync(join(shots, `${skin.replace("/", "-")}-${hold ? "held" : "as-it-came"}.png`), png);
      return {
        lit_ms: lit,
        held: heldUrls,
        while_held: whileHeld,
        painted: await p.eval(PAINTED),
        src: face.src.replace(/^.*\/skins\//, "skins/"),
        keypad_light: s.phone.keypad_light,
        display_light: s.phone.display_light,
        lightness: Math.round(lightness(png, now, IPHONE.deviceScaleFactor) * 1000) / 1000,
      };
    };
    try {
      for (const skin of SKINS) {
        const came = await load(skin, false);
        const late = await load(skin, true);
        const kept = came.lightness > 0 ? late.lightness / came.lightness : 0;
        const w = late.while_held;
        const none = w !== null && w.screens > 0 && w.pictures + w.silhouettes + w.lights === 0;
        rows.push({
          skin,
          ok: late.held.length > 0 && none && kept >= KEPT,
          nothing_while_held: none,
          kept: Math.round(kept * 100) / 100,
          came,
          late,
        });
      }
    } finally {
      off();
      await release();
    }
  } finally {
    errors.push(...own);
    await b.close();
  }
  return {
    ok: rows.length === SKINS.length && rows.every((r) => r.ok) && errors.length === 0,
    kept: KEPT,
    rows,
    errors,
  };
}

// SPDX-License-Identifier: MPL-2.0
// The phone's asks over the stage (`../src/features/phone/panels/MediaAskBar.tsx`): what stands there and over what
// (`askOver`), a phone brought to open its camera (`openCamera`), for `rock.mjs`'s `--notice` and `drawn-keys.mjs`'s
// `--camera`; and e2e.mjs's `asks` scene.
//
// `asks`, on the demo core with the camera and the microphone in use from its start and its compass calibrating: the
// browser finds no camera and keeps its question about the microphone open. One ask stands at a time, in an old small
// phone's window, a newer one's and a desktop's: the microphone's while the browser asks about it; the camera's once
// that is refused; the microphone's as that is closed; the compass's as that is closed. None covers a key but the power
// key, none moves the phone.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { guestMs, guestWait, makePhone, powerOn, pressPhone, state } from "./drive.mjs";

/** The windows the asks are looked at in, and a real phone (`--widths 390,820,1440`). */
export const WINDOWS = {
  320: { width: 320, height: 568, deviceScaleFactor: 2, mobile: true },
  390: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
  820: { width: 820, height: 1180, deviceScaleFactor: 2, mobile: true },
  1440: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: true },
};

/** How long a phone is given to open its camera, ms of the machine's time: S60's first start, with the questions some of
 *  its flash images ask. */
export const CAMERA_MS = 240000;

/** The phone's camera opened by `key`, pressed until it is: the first idle screen takes a while, and some flash images
 *  of S60 ask for the time and the date before it. */
export async function openCamera(p, key) {
  const from = await guestMs(p);
  while (!(await state(p)).live.in_use?.camera) {
    if ((await guestMs(p)) - from > CAMERA_MS) throw new Error(`${key} opened no camera`);
    await pressPhone(p, key);
    await guestWait(p, await guestMs(p), 3000);
  }
}

/** The asks that stand (`stands`: the camera's `camera`, the microphone's `mic`, the compass's `compass`), and of the
 *  first its box (`card`, null: none), its title (`said`), the keys under it but the power key (`covered`), whether that
 *  is (`power`), whether its words are whole; the phone's, the display's and the stage's boxes. */
export const askOver = (p) =>
  p.eval(`(() => {
    const box = (e) => {
      const r = e?.getBoundingClientRect();
      return r ? { x: r.x, y: r.y, w: r.width, h: r.height } : null;
    };
    const at = (s) => box(document.querySelector(s));
    const asks = [...document.querySelectorAll("[data-media-ask], [data-compass-ask]")];
    const card = box(asks[0]);
    const over = (k) =>
      card !== null && k.x < card.x + card.w && card.x < k.x + k.w && k.y < card.y + card.h && card.y < k.y + k.h;
    const under = [...document.querySelectorAll("[data-phone-keys] [data-key]")]
      .filter((e) => over(box(e)))
      .map((e) => e.dataset.key);
    // each line of its words no wider than what holds it, and inside the card: none cut off, none under its edge
    const wide = (r, b) => r.left >= b.left - 1 && r.right <= b.right + 1;
    const high = (r, b) => r.top >= b.top - 1 && r.bottom <= b.bottom + 1;
    const lines = [];
    const words = asks[0] ? document.createTreeWalker(asks[0], NodeFilter.SHOW_TEXT) : null;
    while (words?.nextNode()) {
      const range = document.createRange();
      range.selectNodeContents(words.currentNode);
      const own = [...range.getClientRects()].filter((r) => r.width > 0);
      const [holder, edge] = [words.currentNode.parentElement, asks[0]].map((e) => e.getBoundingClientRect());
      lines.push(...own.map((r) => wide(r, holder) && wide(r, edge) && high(r, edge)));
    }
    const whole = lines.length > 0 && lines.every(Boolean);
    return {
      stands: asks.map((e) => e.dataset.mediaAsk ?? "compass"),
      said: asks[0]?.getAttribute("aria-label") ?? null,
      card,
      phone: at("[data-phone-keys]"),
      lcd: at("[data-lcd]"),
      stage: at("[data-stage-area]"),
      covered: under.filter((k) => k !== "power"),
      power: under.includes("power"),
      whole,
    };
  })()`);

/** The middle of the ask's Close. */
export const closeOf = (p) =>
  p.eval(`(() => {
    const r = document.querySelector('[data-media-ask] [aria-label="Close"]').getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  })()`);

/** No camera, and the question about the microphone open until `__refuse` (a preload). */
const TWO_ASKS = `(() => {
  const no = (name) => new DOMException("the scene's answer", name);
  navigator.mediaDevices.getUserMedia = (c) =>
    c?.video ? Promise.reject(no("NotFoundError")) : new Promise((_, bad) => { window.__refuse = () => bad(no("NotAllowedError")); });
  navigator.permissions.query = () => Promise.resolve({ state: "prompt" });
})()`;

export async function asksScene({ page, url, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const windows = [];
  const all = [];
  for (const [w, viewport] of Object.entries(WINDOWS)) {
    const at = new URL(url);
    at.search = "?core=demo&uses=both&compass=calibrating";
    const { b, p, errors } = await page({
      viewport: { ...viewport, mobile: Number(w) < 1000 },
      at: at.href,
      preload: TWO_ASKS,
    });
    const steps = [];
    let phone = null;
    // the ask that comes: alone, over no key, the phone where it was
    const comes = async (kind) => {
      let a = null;
      const ok = await until(
        async () => {
          a = await askOver(p);
          return a.stands.join(" ") === kind ? true : null;
        },
        10000,
        `the ask of ${kind} alone`,
      ).catch(() => false);
      await sleep(400);
      a = await askOver(p);
      if (shots) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `asks-${w}-${steps.length + 1}-${kind}.png`), Buffer.from(data, "base64"));
      }
      const moved = phone !== null && ["x", "y", "w", "h"].some((k) => Math.abs(a.phone[k] - phone[k]) > 0.5);
      phone ??= a.phone;
      steps.push({
        ok: ok && a.stands.join(" ") === kind && a.covered.length === 0 && a.whole && !moved,
        stands: a.stands,
        said: a.said,
        covered: a.covered,
        whole: a.whole,
        moved,
        ...(a.card ? { card: [a.card.x, a.card.y, a.card.w, a.card.h].map(Math.round) } : {}),
      });
    };
    const close = async () => {
      const c = await closeOf(p);
      await p.click(c.x, c.y);
    };
    try {
      const image = (await state(p)).firmwareImages.find((i) => i.product === "AB-12" && i.why === null);
      if (!image) throw new Error("the demo core has no plain phone");
      await makePhone(p, image);
      await powerOn(p);
      await comes("mic");
      await p.eval("window.__refuse()");
      await comes("camera");
      await close();
      await comes("mic");
      await close();
      await comes("compass");
      all.push(...errors);
    } finally {
      await b.close();
    }
    windows.push({ width: Number(w), ok: steps.every((s) => s.ok), steps });
  }
  return { ok: all.length === 0 && windows.every((w) => w.ok), windows, errors: all };
}

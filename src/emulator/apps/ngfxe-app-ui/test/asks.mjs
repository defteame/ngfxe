// SPDX-License-Identifier: MPL-2.0
// What the phone wants of this device's camera, microphone or person, in the page's strip
// (`../src/features/phone/stage/MediaNote.tsx`): what is said there and over what (`askOver`), said again by its sign
// (`sayAgain`), a phone brought to open its camera (`openCamera`), for `rock.mjs`'s `--notice` and `drawn-keys.mjs`'s
// `--camera`; and e2e.mjs's `asks` scene.
//
// `asks`, on the demo core with the camera and the microphone in use from its start and its compass calibrating: the
// browser finds no camera and keeps its question about the microphone open. One is said at a time, in an old small
// phone's window, a newer one's, a tablet's and a desktop's: the microphone's while the browser asks about it; the
// camera's once that is refused; the microphone's as that has folded into its sign; the compass's as that has. Each in
// the one place over the bar, over no key and no display once the keys have been let alone for a second. Both signs
// stand in the bar for as long as the phone wants both, whole, and each says its own again.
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

/** What is said (`stands`: the camera's `camera`, the microphone's `mic`, the compass's `compass`), and of that its box
 *  (`card`, null: nothing), its words (`said`), the keys (`covered`) and whether a display (`shown`) lie under it,
 *  whether its words are whole and it is at the foot of the stage; the phone's, the display's and the stage's boxes;
 *  what the signs of the phone's bar say (`signs`), and the parts of the bar that are cut off or lie over one another
 *  (`cut`). */
export const askOver = (p) =>
  p.eval(`(() => {
    const box = (e) => {
      const r = e?.getBoundingClientRect();
      return r ? { x: r.x, y: r.y, w: r.width, h: r.height } : null;
    };
    const at = (s) => box(document.querySelector(s));
    const asks = [...document.querySelectorAll("[data-media-ask], [data-compass-ask]")];
    const card = box(asks[0]);
    const meet = (a, k) => k.x < a.x + a.w - 0.5 && a.x < k.x + k.w - 0.5 && k.y < a.y + a.h - 0.5 && a.y < k.y + k.h - 0.5;
    const over = (k) => card !== null && meet(card, k);
    const under = (s) => [...document.querySelectorAll(s)].filter((e) => over(box(e)));
    // each line of its words no wider than what holds it, and inside the strip: none cut off, none under its edge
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
    const sign = (s) => document.querySelector(s)?.getAttribute("aria-label") ?? null;
    const bar = document.querySelector("[data-meters]");
    const parts = [...(bar?.querySelectorAll("button") ?? [])].map((e) => ({ name: e.getAttribute("aria-label"), ...box(e) }));
    const edge = box(bar?.closest("[data-status-line], footer"));
    const cut = parts.filter(
      (a, i) => a.w < 24 || a.x < edge.x - 0.5 || a.x + a.w > edge.x + edge.w + 0.5 || parts.some((b, j) => j > i && meet(a, b)),
    );
    const stage = at("[data-stage-area]");
    return {
      stands: asks.map((e) => e.dataset.mediaAsk ?? "compass"),
      said: asks[0]?.querySelector("[role]")?.textContent ?? null,
      card,
      phone: at("[data-phone-keys]"),
      lcd: at("[data-lcd]"),
      stage,
      covered: under("[data-phone-keys] [data-key]").map((e) => e.dataset.key),
      shown: under("[data-lcd]").length > 0,
      whole,
      foot: card !== null && Math.abs(card.y + card.h - stage.y - stage.h) <= 1,
      signs: { camera: sign("[data-camera-wanted]"), mic: sign("[data-mic-wanted]") },
      cut: cut.map((a) => a.name),
    };
  })()`);

/** How long a word of the phone's wants is said, ms (`ASK_SAID_MS`), and the phone's easing after it. */
export const SAID_MS = 8000;
const EASED_MS = 1200;

/** What the phone wants of `kind` said now: again by its sign where it has folded into that. On a phone's bar the camera
 *  and the microphone have one place, and a press says the one after the other. */
export async function sayAgain(p, kind) {
  const stands = `document.querySelector('[data-media-ask="${kind}"]') !== null`;
  if (await p.eval(stands)) return;
  const sign = kind === "camera" ? "[data-camera-wanted]" : "[data-mic-wanted]";
  const at = await p.eval(`(() => {
    const r = document.querySelector(${JSON.stringify(sign)})?.getBoundingClientRect();
    return r ? { x: r.x + r.width / 2, y: r.y + r.height / 2 } : null;
  })()`);
  if (at === null) throw new Error(`no sign that the phone wants a ${kind}`);
  await p.click(at.x, at.y);
  await until(() => p.eval(`${stands} || null`), SAID_MS + 3000, `what the phone wants of the ${kind}, by its sign`);
}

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
    // the word that comes: alone, in its place, over nothing of the phone's once that has made room
    const comes = async (kind, signs) => {
      let a = null;
      const ok = await until(
        async () => {
          a = await askOver(p);
          return a.stands.join(" ") === kind ? true : null;
        },
        SAID_MS + 6000,
        `the ask of ${kind} alone`,
      ).catch(() => false);
      await sleep(EASED_MS);
      a = await askOver(p);
      if (shots) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `asks-${w}-${steps.length + 1}-${kind}.png`), Buffer.from(data, "base64"));
      }
      const signed = Object.entries(a.signs).flatMap(([k, says]) => (says === null ? [] : [k]));
      steps.push({
        ok:
          ok &&
          a.stands.join(" ") === kind &&
          a.covered.length === 0 &&
          !a.shown &&
          a.whole &&
          a.foot &&
          a.cut.length === 0 &&
          signed.join(" ") === signs,
        stands: a.stands,
        said: a.said,
        covered: a.covered,
        shown: a.shown,
        whole: a.whole,
        foot: a.foot,
        signs: a.signs,
        cut: a.cut,
        ...(a.card ? { card: [a.card.x, a.card.y, a.card.w, a.card.h].map(Math.round) } : {}),
      });
    };
    try {
      const image = (await state(p)).firmwareImages.find((i) => i.product === "AB-12" && i.why === null);
      if (!image) throw new Error("the demo core has no plain phone");
      await makePhone(p, image);
      await powerOn(p);
      await comes("mic", "camera mic");
      await p.eval("window.__refuse()");
      await comes("camera", "camera mic");
      await comes("mic", "camera mic");
      await comes("compass", "camera mic");
      // each again by its sign, the other's word first gone
      for (const kind of ["camera", "mic"]) {
        await sayAgain(p, kind);
        await comes(kind, "camera mic");
        await until(
          async () => (await askOver(p)).stands.join(" ") === "compass" || null,
          2 * SAID_MS + 4000,
          "it folded",
        );
      }
      all.push(...errors);
    } finally {
      await b.close();
    }
    windows.push({ width: Number(w), ok: steps.every((x) => x.ok), steps });
  }
  return { ok: all.length === 0 && windows.every((w) => w.ok), windows, errors: all };
}

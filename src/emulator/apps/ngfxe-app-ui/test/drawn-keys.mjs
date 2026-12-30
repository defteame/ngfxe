// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `drawn-keys` scene: the phone of the die, drawn (Generic), every key of it on the front or an edge once and
// pressed three ways: by the mouse and by a finger in its middle, and by its PC key of the built-in key map
// (`@ngfxe/core`'s generated `tap-cases.json` holds it), which every key but the power key has. Each time the machine has
// that key down and no other (`keys_down`), the page draws it pressed, and nothing is down once let go. The power key
// comes last, tapped.
// `--camera KEY`: before that the phone's camera is opened by KEY where the computer has none or asks: every key can be
// pressed while the page says so, and the phone stands where it was once that is gone.
//
// `--shots DIR`: the drawn phone in a phone's, a tablet's and a desktop's window, dark, light and in forced colours; on
// the desktop, dark and light, also with the pointer on its middle, Menu, Edit and C keys, and with each held. The
// pictures show the phone's screen: they stay outside the repository.
//
// The page, the die's import and the options are the harness's (e2e.mjs's `page`, `importDie`, `steps`, `opt`); the
// driving is drive.mjs's.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { openCamera } from "./asks.mjs";
import { drawnDown, key, KEYS, keyCentre, powerOn, pressPhone, settledCentre, state } from "./drive.mjs";
import { toGeneric } from "./fingers.mjs";

/** The keys on no phone's front, by name: the menu has them. */
const CONNECTORS = new Set(["charger", "headset", "hook", "usb", "simout"]);

/** The Alt key's bit in the key map's modifiers and in the DevTools' key events. */
const ALT = { map: 4, event: 1 };

/** The built-in key map's PC keys (`KeyboardEvent.code`) that press phone key `name` alone or with Alt (`alt`). */
function pcKeys(name) {
  const cases = new URL("../../../libs/app/ngfxe-core/src/generated/tap-cases.json", import.meta.url);
  const { keys } = JSON.parse(readFileSync(cases, "utf8")).bindings.default;
  return keys
    .filter((k) => k.target === name && k.keyboard !== true && (k.mods === 0 || k.mods === ALT.map))
    .map((k) => ({ code: k.code, alt: k.mods !== 0 }));
}

/** The names of the keys the machine has down. */
const downs = (s) => s.phone.keys_down.map((k) => s.phone.names[k]);

/** The machine's keys down once they are `want` alone (a name; "": none), else what they were, after 10 s. */
async function downIs(p, want) {
  let last = null;
  const ok = await until(
    async () => {
      const s = await state(p);
      if (s) last = downs(s).join(" ");
      return last === want ? true : null;
    },
    10000,
    want === "" ? "every key up" : `${want} down alone`,
  ).catch(() => false);
  return ok ? null : last;
}

/** A key pressed by `down()` and let go by `up()`: null where the machine had it down alone and the page drew it
 *  pressed, and neither after; else what was wrong. */
async function press(p, name, down, up) {
  await down();
  const held = await downIs(p, name);
  const drawn = held === null ? await drawnDown(p) : null;
  await up();
  const after = await downIs(p, "");
  if (held !== null) return { down: held };
  if (drawn !== name) return { drawn };
  return after === null ? null : { still: after };
}

/** The middle of the drawn key `name` (a page expression; null: none is drawn), and whether a press there is that key's
 *  own: on the key as drawn, or on its button beside the case, which reaches over a key of the edge. */
const middle = (name) => `(() => {
  const r = document.querySelector('[data-phone-keys] [data-key=${JSON.stringify(name)}]:not([data-pill] *)')?.getBoundingClientRect();
  if (r === undefined) return null;
  const [x, y] = [r.x + r.width / 2, r.y + r.height / 2];
  return { x, y, own: document.elementFromPoint(x, y)?.closest("[data-key]")?.dataset.key === ${JSON.stringify(name)} };
})()`;

/** The middle of key `name` once it holds still (the same twice, 250 ms apart) and a press there is that key's own. */
async function settledKey(p, name) {
  let last = null;
  return until(
    async () => {
      const c = await p.eval(middle(name));
      const still = c && last && Math.abs(last.x - c.x) <= 0.5 && Math.abs(last.y - c.y) <= 0.5;
      last = c;
      if (still && c.own) return c;
      await sleep(250);
      return null;
    },
    10000,
    `the ${name} key at rest, a press of its middle its own`,
  );
}

/** One shot of the drawn phone's box, and `more` CSS pixels round it. */
async function shot(p, file, more = 12) {
  const clip = await p.eval(`(() => {
    const r = document.querySelector("[data-drawn-body]").getBoundingClientRect();
    const x = Math.max(0, r.left - ${more}), y = Math.max(0, r.top - ${more});
    return { x, y, width: Math.min(innerWidth, r.right + ${more}) - x, height: Math.min(innerHeight, r.bottom + ${more}) - y, scale: 1 };
  })()`);
  const { data } = await p.send("Page.captureScreenshot", { format: "png", clip });
  writeFileSync(file, Buffer.from(data, "base64"));
}

/** The phone's camera opened by `opens` where the computer has none or asks, then left: what is wrong of the phone while
 *  that is said and once it is gone. Each of `keys` can be reached while it is said, and the phone stands where it was
 *  after it. */
async function underNotice(p, opens, keys) {
  const box = () =>
    p.eval(`(() => {
      const r = document.querySelector("[data-phone-keys]").getBoundingClientRect();
      return [r.x, r.y, r.width, r.height].map(Math.round).join(" ");
    })()`);
  const stands = () => p.eval(`document.querySelector('[data-media-ask="camera"]') !== null`);
  const wrong = [];
  // once the drawn phone has taken the photo's place
  await sleep(600);
  const before = await box();
  const same = async (when) => {
    await sleep(600);
    const now = await box();
    if (now !== before) wrong.push({ phone: when, before, now });
  };
  await openCamera(p, opens);
  await until(async () => (await stands()) || null, 10000, "the notice about the camera");
  // the phone has made room for it, where it has to
  await sleep(1200);
  // all of them in one look: what is said folds into its sign a few seconds later
  const names = keys.map((k) => k.key);
  const covered = async () => {
    const at = await p.eval(`[${names.map(middle).join(", ")}]`);
    return names.filter((_, i) => at[i]?.own !== true);
  };
  const none = async () => ((await covered()).length === 0 ? [] : null);
  const under = await until(none, 2000, "every key in reach").catch(covered);
  if (under.length > 0) wrong.push({ covered: under });
  if (!(await stands())) wrong.push({ notice: "gone before its keys were looked at" });
  await pressPhone(p, "end");
  await until(async () => !(await stands()) || null, 60000, "the notice gone with the camera");
  await same("the notice is gone");
  return wrong;
}

const WINDOWS = [
  { id: "phone", viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true } },
  { id: "tablet", viewport: { width: 820, height: 1180, deviceScaleFactor: 2, mobile: true } },
  { id: "desktop", viewport: { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false } },
];

/** The pictures (this file's head says of what). */
async function pictures({ page, importDie, steps }, dir) {
  mkdirSync(dir, { recursive: true });
  const errors = [];
  for (const { id, viewport } of WINDOWS) {
    for (const mode of ["dark", "light", "forced"]) {
      const kept = mode === "light" ? "light" : "dark";
      const preload = `try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(kept)}); } catch {}`;
      const { b, p, errors: said } = await page({ viewport, preload });
      try {
        if (mode === "forced")
          await p.send("Emulation.setEmulatedMedia", { features: [{ name: "forced-colors", value: "active" }] });
        await importDie(p);
        await powerOn(p, steps);
        await toGeneric(p);
        await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 1, y: 1 });
        await sleep(500);
        await shot(p, join(dir, `${id}-${mode}.png`));
        if (viewport.mobile || mode === "forced") continue;
        const names = (await state(p)).phone.names.filter((n) => ["select", "menu", "edit", "clear"].includes(n));
        for (const name of names) {
          const at = await settledCentre(p, `[data-phone-keys] [data-key="${name}"]`);
          const mouse = { x: at.x, y: at.y, button: "left", clickCount: 1 };
          await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
          await sleep(400);
          await shot(p, join(dir, `${id}-${mode}-${name}-hover.png`));
          await p.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse });
          await sleep(400);
          await shot(p, join(dir, `${id}-${mode}-${name}-held.png`));
          await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse });
          await downIs(p, "");
        }
      } finally {
        errors.push(...said);
        await b.close();
      }
    }
  }
  return errors;
}

export async function drawnKeys({ page, importDie, steps, opt }) {
  const { b, p, errors } = await page();
  const wrong = [];
  let rows;
  try {
    await importDie(p);
    await powerOn(p, 1);
    if (!(await toGeneric(p))) return { ok: false, error: "no drawn phone to choose" };
    await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
    // the keys on the drawn phone: its face's, but the connectors, each once and named (a button beside the case is the
    // page's, for a key that is drawn too)
    rows = await p.eval(
      `[...document.querySelectorAll("[data-phone-keys] [data-key]:not([data-pill] *)")].map((k) => ({ key: k.dataset.key, name: k.getAttribute("aria-label"), on: k.dataset.on }))`,
    );
    const face = (await state(p)).phone.names.filter((n) => !CONNECTORS.has(n));
    if (JSON.stringify(rows.map((r) => r.key).sort()) !== JSON.stringify([...face].sort()))
      wrong.push({ face, drawn: rows.map((r) => r.key) });
    if (rows.some((r) => !r.name)) wrong.push({ unnamed: rows.filter((r) => !r.name).map((r) => r.key) });
    // the power key last: a tap of it does nothing to a phone that starts, a long press would switch it off
    const order = [...rows].sort((x, y) => (x.key === "power") - (y.key === "power"));
    const opens = opt("--camera", null);
    if (opens) wrong.push(...(await underNotice(p, opens, order)));
    for (const { key: name } of order) {
      const at = await settledKey(p, name);
      const mouse = { x: at.x, y: at.y, button: "left", clickCount: 1 };
      await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
      const tries = [
        [
          "mouse",
          () => p.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse, buttons: 1 }),
          () => p.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse }),
        ],
      ];
      const spot = await keyCentre(p, name);
      const finger = { x: spot.x, y: spot.y, radiusX: 11, radiusY: 11, id: 0 };
      tries.push([
        "finger",
        () => p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [finger] }),
        () => p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] }),
      ]);
      const pc = pcKeys(name);
      if ((pc.length === 0) !== (name === "power")) wrong.push({ key: name, pc: pc.map((k) => k.code) });
      for (const { code, alt } of pc) {
        const mods = alt ? ALT.event : 0;
        tries.push([
          `${alt ? "Alt+" : ""}${code}`,
          async () => {
            if (alt) await key(p, KEYS.alt, true, mods);
            await key(p, { code, key: "" }, true, mods);
          },
          async () => {
            await key(p, { code, key: "" }, false, mods);
            if (alt) await key(p, KEYS.alt, false);
          },
        ]);
      }
      for (const [by, down, up] of tries) {
        const w = await press(p, name, down, up);
        if (w !== null) wrong.push({ key: name, by, ...w });
      }
    }
  } finally {
    await b.close();
  }
  const shots = opt("--shots", null);
  if (shots) errors.push(...(await pictures({ page, importDie, steps }, shots)));
  return { ok: wrong.length === 0 && errors.length === 0, keys: rows, wrong, errors };
}

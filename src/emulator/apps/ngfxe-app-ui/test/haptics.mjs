// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `haptics` scene: a key's press felt and the phone's vibra followed on an iPhone's window, an Android's and
// a desktop browser's, by the DevTools' touch on the demo core. Each device's browser is stood in for by what the page
// reads of it (its user agent; Android's `navigator.vibrate`, recorded; an iPhone's native switch,
// `HTMLInputElement.prototype.switch`, and no Vibration API; a desktop Chrome as it is, `navigator.vibrate` recorded)
// and the page's own record of what it did.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { buzzFigures, holdsHand, wavSamples } from "./buzz-figures.mjs";
import { clickSettled, keyCentre, makePhone, menuAway, menuSection, powerOn, state } from "./drive.mjs";

const IPHONE_UA =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.4 Mobile/15E148 Safari/604.1";
const ANDROID_UA =
  "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36";

/** What the page gets before its own scripts on every device: its user agent, and a record of the clicks (target kind,
 *  trusted or not, when), the context menus (prevented or not) and the vibrations asked for (pattern, the event it came
 *  inside, when). */
const RECORD = (ua) => `
  ${ua === null ? "" : `Object.defineProperty(navigator, "userAgent", { get: () => ${JSON.stringify(ua)} });`}
  window.__feel = { clicks: [], menus: [], vibrate: [], downs: [] };
  document.addEventListener("click", (e) => {
    const t = e.target instanceof Element ? e.target : null;
    __feel.clicks.push({ switch: !!t?.matches("[data-tap-switch]"), key: t?.closest("[data-key]")?.getAttribute("data-key") ?? null,
      trusted: e.isTrusted, at: performance.now() });
  }, true);
  document.addEventListener("pointerdown", (e) => { __feel.downs.push(performance.now()); }, true);
  window.addEventListener("contextmenu", (e) => { __feel.menus.push(e.defaultPrevented); });
`;

/** The Vibration API, each call recorded. */
const VIBRATE = `
  Object.defineProperty(Navigator.prototype, "vibrate", { configurable: true, value(p) {
    __feel.vibrate.push({ p: Array.isArray(p) ? p : [p], in: window.event ? window.event.type : null, at: performance.now(),
      motor: !!window.__ngfxe?.state().phone?.vibra });
    return true;
  } });
`;

/** Android's Chrome. */
export const ANDROID = `${RECORD(ANDROID_UA)}${VIBRATE}`;

/** A desktop Chrome as it is (touch emulated, as on a touch laptop). */
const DESKTOP = `${RECORD(null)}${VIBRATE}`;

/** An iPhone's Safari since iOS 18: no Vibration API, the native switch. */
export const IPHONE = `${RECORD(IPHONE_UA)}
  delete Navigator.prototype.vibrate;
  Object.defineProperty(HTMLInputElement.prototype, "switch", { configurable: true,
    get() { return this.hasAttribute("switch"); }, set(v) { this.toggleAttribute("switch", !!v); } });
`;

/** The devices (`--devices iphone,android,desktop`): an iPhone's window, an Android's, and a desktop browser's as
 *  narrow as a phone's (its screenshot beside theirs), each with the way it should take. */
const DEVICES = [
  {
    id: "iphone",
    viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
    preload: IPHONE,
    way: { tick: "tap", vibra: false },
  },
  {
    id: "android",
    viewport: { width: 412, height: 915, deviceScaleFactor: 2.625, mobile: true },
    preload: ANDROID,
    way: { tick: "vibrate", vibra: true },
  },
  {
    id: "desktop",
    viewport: { width: 390, height: 844, deviceScaleFactor: 1, mobile: false },
    preload: DESKTOP,
    way: { tick: "none", vibra: false },
  },
];

/** A finger's touch point at `x`, `y` (`id`), 3 mm round at a phone's density. */
export const fingerAt = (x, y, id = 0) => ({ x, y, id, radiusX: 9, radiusY: 9, force: 1 });

/** A finger's tap at `at`, down `ms`. */
async function tap(p, at, ms = 40) {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(at.x, at.y)] });
  await sleep(ms);
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

/** What the page did and the core was given: the record's lengths, the demo core's key edges, the keys down, the
 *  page's zoom, the selection. */
function facts(p) {
  return p.eval(`(() => {
    const s = window.__ngfxe.state();
    return {
      clicks: __feel.clicks.length, switches: __feel.clicks.filter((c) => c.switch).length,
      vibrate: __feel.vibrate.length, menus: __feel.menus.length,
      keyEdges: s.core?.keyEdges ?? null, keysDown: s.phone?.keys_down ?? [],
      zoom: Math.round((visualViewport?.scale ?? 1) * 100) / 100,
      selected: String(getSelection() ?? ""),
    };
  })()`);
}

/** The facts that differ, `[before, after]` each. */
function moved(a, b) {
  return Object.fromEntries(
    Object.keys(b)
      .filter((k) => a[k] !== b[k])
      .map((k) => [k, [a[k], b[k]]]),
  );
}

/** The record's entries from index `from` on. */
function recordSince(p, kind, from) {
  return p.eval(`__feel.${kind}.slice(${from})`);
}

/** A point of the stage's ground that no key's touch area or control covers, searched on a grid over the stage outside
 *  the phone's box. */
export function groundPoint(p) {
  return p.eval(`(() => {
    const area = document.querySelector("[data-stage-area]").getBoundingClientRect();
    const phone = document.querySelector("[data-phone-keys]").getBoundingClientRect();
    for (let y = area.top + 8; y < area.bottom - 8; y += 8) {
      for (let x = area.left + 8; x < area.right - 8; x += 8) {
        if (x > phone.left && x < phone.right && y > phone.top && y < phone.bottom) continue;
        const el = document.elementFromPoint(x, y);
        if (!el || !el.closest("[data-phone-scroll]") || el.closest("button, a, input, select, [role=button]")) continue;
        if (window.__ngfxe.touch(x, y, 9) !== null) continue;
        return { x, y };
      }
    }
    return null;
  })()`);
}

/** The middle of the stage's View button (beside the size control on a desktop, at the stage's foot on a phone): a
 *  stage control, not the phone's. */
function viewPoint(p) {
  return p.eval(`(() => {
    const b = document.querySelector("[data-stage-view]")?.getBoundingClientRect();
    return b ? { x: b.left + b.width / 2, y: b.top + b.height / 2, button: true } : null;
  })()`);
}

/** The vibra's followers now: the motor (the status's); the look (the face marked; its box's strength and its sides',
 *  the beat's steps; its strips; the computed filter opacity of what a photo's strip draws of its silhouette slice, -1
 *  where none, null with no strip); where the phone's screen stands (its box's corner: nothing on the phone moves); the
 *  device's vibration and the buzz's level (the page's haptics). */
function follow(p) {
  return p.eval(`(() => {
    const s = window.__ngfxe.state();
    const h = window.__ngfxe.haptics();
    const box = document.querySelector("[data-phone-keys] [data-vibra-echo]");
    const cs = box ? getComputedStyle(box) : null;
    const slice = box?.querySelector(':scope > div[style*="background-image"]');
    const lcd = document.querySelector("[data-phone-keys] [data-lcd]")?.getBoundingClientRect();
    return {
      t: performance.now(),
      vibra: !!s.phone?.vibra,
      look: !!document.querySelector("[data-phone-keys] [data-vibra]"),
      edge: cs ? Number(cs.getPropertyValue("--vibra-alpha")) : null,
      sides: cs ? [Number(cs.getPropertyValue("--vibra-left")), Number(cs.getPropertyValue("--vibra-right"))].join() : null,
      strips: box
        ? box.querySelectorAll(":scope > div").length +
          (box.parentElement?.querySelector("[data-vibra-rim]")?.childElementCount ?? 0)
        : null,
      silhouette: slice ? Number(getComputedStyle(slice).filter.match(/opacity\\(([\\d.]+)\\)/)?.[1] ?? -1) : null,
      screen: lcd ? [Math.round(lcd.x * 10) / 10, Math.round(lcd.y * 10) / 10].join() : null,
      vibrating: h?.vibrating ?? null,
      buzz: h?.buzz.on ?? null,
      gain: h?.buzz.gain ?? null,
      sources: h?.buzz.sources ?? null,
    };
  })()`);
}

/** The followers sampled every 50 ms for `ms`. */
async function sampled(p, ms) {
  const out = [];
  const end = Date.now() + ms;
  while (Date.now() < end) {
    out.push(await follow(p));
    await sleep(50);
  }
  return out;
}

/** Puts the menu's sheet away by its foot's control, else by Escape (when its foot is under the window's edge). */
export async function sheetAway(p) {
  try {
    await menuAway(p);
  } catch {
    await p.key({ code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
    await p.key({ code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
    await until(
      async () =>
        !(await p.eval(`!!document.querySelector('[role="dialog"] [data-menu="expanded"], [data-menu="sheet"]')`)),
      5000,
      "the menu's sheet closed by Escape",
    );
  }
}

/** A call arriving from the menu's Actions (the demo phone rings with its vibrating alert): its button pressed once it
 *  stands still (a sheet still sliding moves it), again if the dialog did not come. */
async function callArrives(p) {
  const asked = () =>
    p.eval(
      `[...document.querySelectorAll('[role="dialog"] button')].some((b) => b.textContent.includes("Call the phone"))`,
    );
  for (let i = 0; i < 3 && !(await asked()); i++) {
    await menuSection(p, "actions");
    await clickSettled(p, "button", "Incoming call");
    await until(asked, 5000, "the call's dialog").catch(() => null);
  }
  await clickSettled(p, '[role="dialog"] button', "Call the phone");
  await sheetAway(p);
  await until(async () => (await follow(p)).vibra, 5000, "the phone's vibra");
}

/** A key's press felt and the phone's vibra followed (`haptics`; the demo core; `--devices iphone,android,desktop`;
 *  `--shots DIR`: the Feel row at each window's width and the buzz as a WAV), by the DevTools' touch. A key's tap
 *  presses once and is felt once: on Android a 10 ms vibration inside the pointerdown, on an iPhone one trusted click
 *  forwarded to the stage's switch, on a desktop nothing; the stage's ground and View button neither press nor are
 *  felt. The phone box never zooms, selects or opens a context menu, and two fingers hold two keys. A call's vibrating
 *  alert is followed: on Android by a vibration chunk per run and its cancel, no key tick over it and no look; on an
 *  iPhone and a desktop by the phone's edges buzzing (the strips full, the sides stepping, the screen still, standing
 *  still under reduced motion) and the buzz, silent between runs. The red key stops every follower. On the iPhone's
 *  window the buzz rendered offline holds `HAND` (`./buzz-figures.mjs`). */
export async function hapticsScene({ page, url, devices: ids, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const at = new URL(url);
  at.search = "?core=demo";
  const results = [];
  const allErrors = [];
  for (const dev of DEVICES.filter((d) => ids.includes(d.id))) {
    const { b, p, errors } = await page({ viewport: dev.viewport, at: at.href, preload: dev.preload });
    const rows = [];
    const row = (name, ok, more = {}) => {
      rows.push({ row: name, ok: !!ok, ...more });
    };
    try {
      // the demo's photo phone
      const image = (await state(p)).firmwareImages.find((i) => i.product === "CD-34" && i.why === null);
      if (!image) throw new Error("the demo core has no photo phone");
      await makePhone(p, image);
      await powerOn(p);
      await sleep(500);
      const way = await p.eval("window.__ngfxe.haptics()");
      const iphone = dev.id === "iphone";
      const android = dev.id === "android";
      row("the way", way?.tick === dev.way.tick && way.vibra === dev.way.vibra, { way });
      row(
        "the stage's area the tap's label",
        (await p.eval(`!!document.querySelector("label[data-tap-tick]")`)) === iphone,
      );

      // a key's tap: pressed once, felt once
      const five = await keyCentre(p, "5");
      const before = await facts(p);
      const downsAt = await p.eval("__feel.downs.length");
      const clicksAt = before.clicks;
      await tap(p, five, 40);
      await sleep(400);
      const after = await facts(p);
      const vib = await recordSince(p, "vibrate", before.vibrate);
      const clicks = await recordSince(p, "clicks", clicksAt);
      const downs = await recordSince(p, "downs", downsAt);
      const key = { moved: moved(before, after), vibrate: vib, clicks };
      if (iphone) {
        // the tap's own click on the key, then the switch's, trusted, in that order and no other
        const sw = clicks.findIndex((c) => c.switch);
        const ok =
          after.keyEdges - before.keyEdges === 2 &&
          vib.length === 0 &&
          clicks.length === 2 &&
          clicks[0].key === "5" &&
          clicks[0].trusted &&
          sw === 1 &&
          clicks[1].trusted;
        row("a key's tap: one press, the switch's click after the tap's", ok, {
          ...key,
          // the tick's delay after the finger's down: the tap's length, since the click comes at the lift
          late_ms: sw === 1 && downs.length > 0 ? Math.round(clicks[1].at - downs[0]) : null,
        });
      } else if (!android) {
        // nothing to feel: the press alone
        const ok = after.keyEdges - before.keyEdges === 2 && vib.length === 0 && clicks.every((c) => !c.switch);
        row("a key's tap: one press, nothing felt", ok, key);
      } else {
        const ok =
          after.keyEdges - before.keyEdges === 2 &&
          vib.length === 1 &&
          vib[0].p.join() === "10" &&
          vib[0].in === "pointerdown" &&
          clicks.every((c) => !c.switch);
        row("a key's tap: one press, 10 ms of vibration inside its pointerdown", ok, {
          ...key,
          late_ms: vib.length === 1 && downs.length > 0 ? Math.round(vib[0].at - downs[0]) : null,
        });
      }

      // a tap on the ground and on the View button: nothing pressed, nothing felt
      for (const [name, point] of [
        ["the ground", await groundPoint(p)],
        ["the View button", await viewPoint(p)],
      ]) {
        if (!point) {
          row(`a tap on ${name}: none to tap`, false, {});
          continue;
        }
        const a = await facts(p);
        await tap(p, point, 40);
        await sleep(400);
        const z = await facts(p);
        row(
          `a tap on ${name}: nothing pressed or felt`,
          z.keyEdges === a.keyEdges && z.vibrate === a.vibrate && z.switches === a.switches,
          { point, moved: moved(a, z) },
        );
        // the View button opened the View menu: closed again
        if (point.button) {
          await p.key({ code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, true);
          await p.key({ code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 }, false);
          await sleep(300);
        }
      }

      // a double tap on a key and between two keys: never a zoom
      const eight = await keyCentre(p, "8");
      for (const [name, point] of [
        ["on a key", five],
        ["between keys", { x: five.x, y: (five.y + eight.y) / 2 }],
      ]) {
        for (let i = 0; i < 2; i++) {
          await tap(p, point, 30);
          await sleep(60);
        }
        await sleep(600);
        const zoom = await p.eval("visualViewport.scale");
        row(`a double tap ${name}: no zoom`, zoom === 1, { zoom });
      }

      // a long press on a key: held while it lasts, then let go; no selection, no callout, the browser's menu kept off
      const lp = await facts(p);
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(five.x, five.y)] });
      await sleep(900);
      const held = await facts(p);
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await sleep(300);
      const up = await facts(p);
      const styles = await p.eval(`(() => {
        const st = document.querySelector("[data-phone-keys]");
        const cs = getComputedStyle(st);
        return { userSelect: cs.userSelect || cs.webkitUserSelect, touchAction: cs.touchAction,
          callout: st.className.includes("[-webkit-touch-callout:none]") };
      })()`);
      const menus = await recordSince(p, "menus", lp.menus);
      row(
        "a long press: held, then let go; no selection, no callout, no browser menu",
        held.keysDown.length > 0 &&
          up.keysDown.length === 0 &&
          up.keyEdges - lp.keyEdges === 2 &&
          up.selected === "" &&
          menus.every((m) => m) &&
          styles.userSelect === "none" &&
          styles.touchAction === "none" &&
          styles.callout,
        { styles, menus, held: held.keysDown, switches: up.switches - lp.switches },
      );

      // two fingers on two keys: both held, each let go by its own lift
      const two = await keyCentre(p, "2");
      const nine = await keyCentre(p, "9");
      const both = await facts(p);
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(two.x, two.y, 1)] });
      await sleep(60);
      await p.send("Input.dispatchTouchEvent", {
        type: "touchStart",
        touchPoints: [fingerAt(two.x, two.y, 1), fingerAt(nine.x, nine.y, 2)],
      });
      await sleep(300);
      const down2 = await p.eval(`(() => { const s = window.__ngfxe.state(); const n = s.phone.names;
        const on = (k) => s.phone.keys_down.includes(n.indexOf(k)); return [on("2"), on("9")]; })()`);
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [fingerAt(nine.x, nine.y, 2)] });
      await sleep(60);
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      await sleep(300);
      const after2 = await facts(p);
      row("two fingers on two keys: both held", down2[0] && down2[1] && after2.keysDown.length === 0, {
        down: down2,
        edges: after2.keyEdges - both.keyEdges,
      });

      // the settings, at this window's width
      if (shots) {
        await menuSection(p, "config");
        await p.eval(`document.querySelector('[data-config-row="haptics"]')?.scrollIntoView({ block: "center" })`);
        await sleep(400);
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `haptics-settings-${dev.id}-${dev.viewport.width}.png`), Buffer.from(data, "base64"));
        // and at 390 px, where the window is wider
        if (dev.viewport.width !== 390) {
          await p.send("Emulation.setDeviceMetricsOverride", { ...dev.viewport, width: 390 });
          await sleep(600);
          await p.eval(`document.querySelector('[data-config-row="haptics"]')?.scrollIntoView({ block: "center" })`);
          await sleep(300);
          const narrow = await p.send("Page.captureScreenshot", { format: "png" });
          writeFileSync(join(shots, `haptics-settings-${dev.id}-390.png`), Buffer.from(narrow.data, "base64"));
          await p.send("Emulation.setDeviceMetricsOverride", dev.viewport);
          await sleep(600);
        }
        row("the Feel row's words", true, {
          line: await p.eval(`document.querySelector("[data-feel-line]")?.textContent ?? null`),
          boxes: await p.eval(
            `[...document.querySelectorAll('[data-config-row="haptics"] [data-option]')].map((e) => e.getAttribute("data-option"))`,
          ),
        });
        await sheetAway(p);
      }

      // a call arrives: the vibrating alert followed
      const vibAt = (await facts(p)).vibrate;
      await callArrives(p);
      const ring = await sampled(p, 3600);
      // a key's tap while it rings, as a run of the motor starts: no tick asked while the motor runs
      const runStart = Date.now() + 4000;
      while (!(await follow(p)).vibra && Date.now() < runStart) await sleep(15);
      const eTap = await facts(p);
      await tap(p, await keyCentre(p, "5"), 40);
      await sleep(150);
      const eAfter = await facts(p);
      const tickOver = (await recordSince(p, "vibrate", eTap.vibrate)).some((v) => v.p.join() === "10" && v.motor);
      // less motion asked for (where the look is on by default): nothing of the look moves; its level read at its
      // fullest while the face is marked, over a few of the alert's runs (a run may end between readings)
      let still = null;
      const stillSides = new Set();
      if (!android) {
        await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
        await until(async () => (await follow(p)).look, 3000, "a run of the look");
        const end = Date.now() + 2500;
        while (Date.now() < end) {
          const s = await follow(p);
          if (s.look) {
            still = Math.max(still ?? 0, s.edge ?? 0);
            stillSides.add(s.sides);
          }
          await sleep(40);
        }
        await p.send("Emulation.setEmulatedMedia", { features: [] });
      }
      // the red key ends it
      await tap(p, await keyCentre(p, "end"), 60);
      await sleep(300);
      const end = await sampled(p, 600);
      const calls = await recordSince(p, "vibrate", vibAt);
      // a run's samples and a pause's, each settled (the two before alike: a follower lags a render)
      const steady = (want) =>
        ring.filter((s, i) => i >= 2 && [s, ring[i - 1], ring[i - 2]].every((x) => x.vibra === want));
      const on = steady(true);
      const off = steady(false);
      const runs = ring.filter((s, i) => i > 0 && s.vibra && !ring[i - 1].vibra).length + (ring[0]?.vibra ? 1 : 0);
      const settled = end.slice(-1)[0];
      const common =
        runs >= 2 &&
        on.length > 0 &&
        off.length > 0 &&
        on.every((s) => s.buzz && Math.abs(s.gain - 0.05) < 0.005 && s.sources > 0) &&
        off.every((s) => !s.buzz && s.gain < 0.005 && !s.look && s.edge < 0.05 && !s.vibrating) &&
        !settled.vibra &&
        !settled.buzz &&
        settled.gain === 0 &&
        settled.sources === 0 &&
        !settled.look &&
        !settled.vibrating &&
        eAfter.keyEdges - eTap.keyEdges === 2;
      const ringFacts = {
        runs,
        on: on.length,
        off: off.length,
        gains: [...new Set(on.map((s) => Math.round(s.gain * 1000) / 1000))].slice(0, 6),
        looked: on.filter((s) => s.look).length,
        edges: [...new Set(on.map((s) => s.edge))],
        // what the photo's layer drew of its silhouette, while a run held and between runs: all of it, then nothing
        silhouettes: [[...new Set(on.map((s) => s.silhouette))], [...new Set(off.map((s) => s.silhouette))]],
        // where the screen stood in every sample: one place; the vibra's look moves nothing
        screens: [...new Set(ring.map((s) => s.screen))],
        // each call's pattern, `*` where the motor ran as it was asked
        calls: calls.map((c) => c.p.join() + (c.motor ? "*" : "")),
        tick_over: tickOver,
        // the sides' strengths while it runs (the beat's steps), and under less motion (both whole: standing still)
        sides: [...new Set(on.map((s) => s.sides))],
        still_sides: [...stillSides],
        strips: [...new Set(on.map((s) => s.strips))],
        still,
        settled,
      };
      if (!android) {
        row(
          "a call's vibrating alert: the edges' buzz and the buzz's sound while it runs — the look's strips at full strength, its sides stepping at the beat, the photo's slices drawn with it and nothing of it between runs —, the phone never moving, the look standing still under less motion, no vibration; all stopped at the red key",
          common &&
            calls.length === 0 &&
            on.every((s) => s.look && s.edge > 0.95 && s.silhouette === 1 && s.strips > 0) &&
            new Set(on.map((s) => s.sides)).size > 1 &&
            stillSides.size === 1 &&
            stillSides.has("1,1") &&
            off.every((s) => s.silhouette === 0) &&
            new Set(ring.map((s) => s.screen)).size === 1 &&
            still !== null &&
            still > 0.95,
          ringFacts,
        );
      } else {
        // each run a chunk and its cancel, in order; no key's tick over a run; no look where the device vibrates
        const chunks = calls.filter((c) => c.p.join() === "2500").length;
        const cancels = calls.filter((c) => c.p.join() === "0").length;
        row(
          "a call's vibrating alert: a chunk of vibration each run, cancelled at its end, the buzz; no tick over it, no look",
          common &&
            chunks >= runs &&
            cancels >= runs &&
            calls
              .filter((c) => c.p.join() !== "10")
              .at(-1)
              ?.p.join() === "0" &&
            !tickOver &&
            on.every((s) => !s.look && s.vibrating),
          ringFacts,
        );
      }

      // the buzz alone, rendered offline: three 0.6 s runs, 0.4 s apart, the motor spinning up and coasting down, no
      // click, at its level (and with `--shots`, a recording of a ring's rhythm: three 0.38 s runs, as on a 6220)
      if (iphone) {
        const edges = [0.1, 0.7, 1.1, 1.7, 2.1, 2.7];
        const f = buzzFigures(
          wavSamples(Buffer.from(await p.eval(`window.__ngfxe.buzz(3, ${JSON.stringify(edges)})`), "base64")),
          edges,
        );
        const held = holdsHand(f);
        row("the buzz rendered: its motor spinning up and coasting down as its model's figures, no click", held.ok, {
          ...f,
          misses: held.misses,
        });
        if (shots) {
          const wav = await p.eval("window.__ngfxe.buzz(2, [0.1, 0.48, 0.86, 1.24, 1.62, 2])");
          writeFileSync(join(shots, "buzz.wav"), Buffer.from(wav, "base64"));
          row("the buzz recorded", wav.length > 1000, { file: "buzz.wav" });
        }
      }
      if (errors.length > 0) row("no exception", false, { errors });
    } catch (e) {
      row("the scene ran", false, { error: String(e?.stack ?? e) });
      if (shots) {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `haptics-failed-${dev.id}.png`), Buffer.from(data, "base64"));
      }
    } finally {
      allErrors.push(...errors);
      await b.close();
    }
    results.push({ device: dev.id, rows });
  }
  return { ok: results.every((r) => r.rows.every((x) => x.ok)), devices: results, errors: allErrors };
}

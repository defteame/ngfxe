// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `stage-layers` scene: how much the phone's stage asks of the compositor on a phone's window, read from its
// layer tree (every drawing layer, its device pixels). A phone kills a page for its memory because of its layers
// (Chrome's "Can't open this page", Safari's reload). The 3220 (--die its RH-37 die) on an iPhone's window, in its blue
// photo and its NFC shell's, its settings note answered, a melody playing (its grips lit) and the stage held lit; for
// each photo:
// - settled: at most `CAPS.fit` layers and device megapixels at the fit, `CAPS.large` at the largest size, and there with
//   the bar hidden `CAPS.bare`;
// - size eases (Ctrl and the wheel, out to the largest and back): every tree while it eases at most `EASE_SLACK` over
//   the larger settled tree either side, except the steps in `NAMED` (the box's paint held for the ease, the dither
//   hidden), each within `NAMED_SLACK` and under its ceiling;
// - named transients (the phone following a pinch, the typing glow's fade, the bar's slide): within `NAMED_SLACK` and
//   their own ceilings. A pinch is measured from the settled tree before the fingers to the one after.
// The melody runs the phone's motor too, and Chrome on a Mac gives the vibration's look layers of its own while it is
// drawn (3.9 to 5 device megapixels at the fit; on Windows none). So the fit is read, and each step and slide begun, as
// the look has just gone (`MOTOR_STILL`): the most a step asks for doesn't depend on the melody's moment. The bar's
// slide outlasts most of the motor's pauses, so there its peak holds the look.
//
// `NGFXE_STAGE_LAYERS_SHEET` adds a sheet that holds the page's paint through each ease: the row's own negative check,
// never set in the gate. The page, import, steps and settings answer are the harness's (`h`); the driving is
// drive.mjs's.
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { guestWait, powerOn, screen, state, takesSettingsNote, tapPhone } from "./drive.mjs";

/** An iPhone 14 Pro Max's window, touch. */
const IPHONE = { width: 430, height: 932, deviceScaleFactor: 3, mobile: true };

/** The photos: the 3220's blue one and its NFC shell's; a run may name others (`NGFXE_STAGE_LAYERS_SKINS`,
 *  comma-separated). */
const SKINS = (process.env.NGFXE_STAGE_LAYERS_SKINS ?? "rh-37/blue,rh-37/nfc-shell").split(",");

/** The settled caps: layers and device megapixels at the fit, at the largest size, and there with the bar hidden: the
 *  bars' arrow, the bar's own end while it shows, then lies over the phone and is a layer by itself (0.01 megapixels). */
export const CAPS = { fit: { layers: 10, mpx: 20 }, large: { layers: 12, mpx: 40 }, bare: { layers: 13, mpx: 40 } };

/** How far a size's ease may go over the larger of the settled trees either side of it. */
export const EASE_SLACK = 0.1;

/** How far a named ease or transient may go over the larger of the settled trees either side of it. */
export const NAMED_SLACK = 0.4;

/** The named eases and transients' ceilings, device megapixels: the worst peak over both photos (Chrome 153, this
 *  window) plus about a tenth, whole, at most 50; transients at the fit keep 25. Worst measured: the pinch's hint 46.2,
 *  `bar hidden` 20.9, `bar shown` 21.4; steps 5 to 6: 25.8 (the settled tree at 6 alone is 23.9), 6 to 7: 38.7, 7 to 8:
 *  45.9, 8 to 7: 39.2. Steps 7 to 6 and 6 to 5 stay within the tenth. */
export const NAMED = {
  "pinch out": 50,
  "pinch back": 50,
  "bar hidden": 25,
  "bar shown": 25,
  "step 5-6": 28,
  "step 6-7": 43,
  "step 7-8": 50,
  "step 8-7": 43,
};
/** The largest size the steps are taken to. */
const LARGEST = 8;

/** The machine time by which a start reaches the idle screen, ms (measured 15 s; the operator's settings note comes
 *  about 10 s later). */
const IDLE_MS = 15000;

/** Gallery > Tones from the idle screen, its first melody highlighted (the rh37 scenarios' `gallery-tones`). */
const TO_TONES = ["select", "down", "down", "down", "down", "select", "down", "down", "down", "down", "select"];

/** A sheet put in the page before the app's own (`NGFXE_STAGE_LAYERS_SHEET`): the row's own negative check. */
const SHEET = process.env.NGFXE_STAGE_LAYERS_SHEET ?? null;

/** The scenes, over the harness's helpers (`h`). */
export function stageScenes(h) {
  return { test_stage_layers: () => stageLayers(h) };
}

/** A wheel's step of the size (Ctrl and the wheel over the stage): `dir` -1 out, 1 in. */
const WHEEL = (dir) =>
  `(document.querySelector("[data-phone-scroll]").dispatchEvent(new WheelEvent("wheel", { deltaY: ${String(120 * dir)}, ctrlKey: true, bubbles: true, cancelable: true })), true)`;

/** Whether the vibration's look is drawn: the motor runs, or the look's fade after it (`useVibraLook.ts`). */
const LOOK = `(document.querySelector("[data-vibra-shown]") !== null)`;

/** Resolves, in the page, as the look has just gone from the phone, so a whole pause of the motor lies ahead; a motor
 *  still for 5 s is not waited for. One that never stops fails the scene. */
const MOTOR_STILL = `new Promise((done, fail) => {
  const shown = () => ${LOOK};
  let ran = shown();
  const end = (settle, v) => { watch.disconnect(); clearTimeout(still); clearTimeout(late); settle(v); };
  const watch = new MutationObserver(() => {
    if (shown()) ran = true;
    else if (ran) end(done, true);
  });
  const still = setTimeout(() => { if (!ran) end(done, true); }, 5000);
  const late = setTimeout(() => end(fail, new Error("the phone's motor never stops")), 60000);
  watch.observe(document.body, { subtree: true, attributes: true, attributeFilter: ["data-vibra-shown"] });
})`;

async function stageLayers({ page, importDie, steps, answerSettings }) {
  const preload =
    SHEET === null
      ? null
      : `document.addEventListener("DOMContentLoaded", () => { const s = document.createElement("style"); s.textContent = ${JSON.stringify(SHEET)}; document.head.append(s); });`;
  // each photo in its own page (a fresh browser, the die imported again): after the address is reloaded in the same
  // tab, the DevTools' touches no longer reach the page (the driver's fault, not the app's: a photo switched in the
  // page as a person does pinches like the first)
  const photos = [];
  const errors = [];
  for (const skin of SKINS) {
    const { b, p, errors: own } = await page({ viewport: IPHONE, dsp: "lle", preload });
    try {
      await importDie(p);
      await powerOn(p, steps);
      // the idle screen as the first start shows it, to tell the note apart after each later start
      const idle = await screen(p);
      const answer = () => answerSettings(p, { idle, note: takesSettingsNote("RH-37") });
      photos.push({ skin, ...(await measure(b, p, (await state(p)).phone.key, skin, answer)) });
    } finally {
      errors.push(...own);
      await b.close();
    }
  }
  const easeOk = (e) => {
    const name = `step ${String(e.from)}-${String(e.to)}`;
    return name in NAMED
      ? e.peak <= (1 + NAMED_SLACK) * Math.max(e.before, e.after) + 0.01 && e.peak <= NAMED[name]
      : e.peak <= (1 + EASE_SLACK) * Math.max(e.before, e.after) + 0.01;
  };
  const transientOk = (e) =>
    e.what in NAMED && e.peak <= (1 + NAMED_SLACK) * Math.max(e.before, e.after) + 0.01 && e.peak <= NAMED[e.what];
  const within = (r, cap) => r !== null && r.layers <= cap.layers && r.mpx <= cap.mpx;
  const lines = {
    lit: photos.every((x) => x.lit),
    settledFit: photos.every((x) => within(x.fit, CAPS.fit)),
    settledLarge: photos.every((x) => x.large.scale === LARGEST && within(x.large, CAPS.large)),
    settledBare: photos.every((x) => x.bare.scale === LARGEST && within(x.bare, CAPS.bare)),
    sizeEases: photos.every((x) => x.eases.length >= 2 * (LARGEST - x.fit.scale) && x.eases.every(easeOk)),
    transients: photos.every(
      (x) =>
        x.transients.length === 4 &&
        x.transients.every(transientOk) &&
        x.transients.filter((e) => e.what.startsWith("pinch")).every((e) => e.taken > 0),
    ),
    errors: errors.length === 0,
  };
  return {
    ok: Object.values(lines).every(Boolean),
    lines,
    caps: CAPS,
    sheet: SHEET,
    photos: photos.map((x) => ({
      skin: x.skin,
      lit: x.lit,
      fit: brief(x.fit),
      large: brief(x.large),
      bare: brief(x.bare),
      eases: x.eases.map((e) => ({ ...e, ok: easeOk(e) })),
      transients: x.transients.map((e) => ({ ...e, cap: NAMED[e.what] ?? null, ok: transientOk(e) })),
    })),
    errors,
  };
}

/** One photo's readings: the phone started again from the address in `skin` at the fit, the settings note answered
 *  (`answer`), the melody played, the stage held lit; the settled trees at the fit and the largest size, each wheel
 *  step's ease, the pinch out and back, the bar hidden and shown, at the largest size too. */
async function measure(b, p, key, skin, answer) {
  const at = new URL(await p.eval("location.href"));
  at.searchParams.set("power", key);
  at.searchParams.set("skin", skin);
  at.searchParams.set("scale", "0");
  await p.send("Page.navigate", { url: at.href });
  await until(async () => ((await state(p).catch(() => null))?.phone?.powered ? true : null), 180000, "the phone on");
  // the operator's welcome after first registration covers the idle screen: answered first, as on a person's first
  // start, so the walk starts from the idle screen
  await guestWait(p, 0, IDLE_MS);
  await answer();
  for (const k of TO_TONES) await tapPhone(p, k, 200, 900);
  // the melody opened: it plays, its grips lit
  await tapPhone(p, "select", 200, 300);
  const lit = await until(
    () => p.eval(`[...document.querySelectorAll("[data-light^=grip]")].some((e) => Number(e.style.opacity) > 0)`),
    15000,
    "a grip lit by the melody",
  ).catch(() => false);
  // the stage held lit
  await p.eval(`(() => {
    const hold = () => { const s = document.querySelector(".stage"); if (s && !s.hasAttribute("data-lit")) s.setAttribute("data-lit", ""); };
    hold();
    new MutationObserver(hold).observe(document.body, { subtree: true, attributes: true, attributeFilter: ["data-lit"] });
    return true;
  })()`);
  const c = await compositor(b, p);
  try {
    await sleep(2000);
    await p.eval(MOTOR_STILL);
    const fit = { scale: (await state(p)).phone.scale, ...(await c.now()) };
    // the size eases: a step at a time out to the largest and back, by Ctrl and the wheel
    const eases = [];
    let large = null;
    for (const dir of [-1, 1]) {
      for (;;) {
        const s = (await state(p)).phone.scale;
        if (dir < 0 ? s >= LARGEST : s <= fit.scale) break;
        const before = await c.now();
        if (s === LARGEST) large = { scale: s, ...before };
        // watched from the look's end, and the wheel sent only while it is gone
        do {
          await p.eval(MOTOR_STILL);
          c.watch();
        } while (!(await p.eval(`!${LOOK} && ${WHEEL(dir)}`)));
        const to = await until(
          async () => {
            const n = (await state(p)).phone.scale;
            return n !== s ? n : null;
          },
          10000,
          `a step from ${String(s)}`,
        );
        await sleep(1200);
        const { mpx: peak, largest } = await c.peak();
        eases.push({ from: s, to, before: before.mpx, after: (await c.now()).mpx, peak, largest });
      }
    }
    // the pinch: out to the largest with two fingers, then back to the fit, each measured from the settled tree before
    // the fingers to the one after they lift
    const transients = [];
    let bare = null;
    for (const [what, to] of [
      ["pinch out", LARGEST],
      ["pinch back", fit.scale],
    ]) {
      const before = (await c.now()).mpx;
      c.watch();
      const taken = await pinch(p, to);
      await sleep(1500);
      const { mpx: peak, largest } = await c.peak();
      transients.push({
        what,
        before,
        after: (await c.now()).mpx,
        peak,
        largest,
        taken,
        scale: (await state(p)).phone.scale,
      });
      // the phone at its largest without the bar, which is there again before the fingers come back
      if (to === LARGEST) {
        await pressBar(p);
        await p.eval(MOTOR_STILL);
        bare = { scale: (await state(p)).phone.scale, ...(await c.now()) };
        await pressBar(p);
      }
    }
    // the bar hidden and shown at the fit
    for (const what of ["bar hidden", "bar shown"]) {
      const before = (await c.now()).mpx;
      await p.eval(MOTOR_STILL);
      c.watch();
      if (!(await pressBar(p))) break;
      const { mpx: peak, largest } = await c.peak();
      transients.push({ what, before, after: (await c.now()).mpx, peak, largest });
    }
    return { lit, fit, large, bare, eases, transients };
  } finally {
    await c.stop();
  }
}
/** The bars' arrow pressed by a finger, and its slide waited out: whether there is one. */
async function pressBar(p) {
  const at = await p.eval(
    `(() => { const e = document.querySelector("[data-bar-toggle]"); if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`,
  );
  if (at === null) return false;
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ ...at, id: 0 }] });
  await sleep(60);
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await sleep(1500);
  return true;
}

/** A reading in brief: the scale, the layers, device megapixels, the five largest. */
function brief(r) {
  return { scale: r.scale, layers: r.layers, mpx: r.mpx, largest: r.list.slice(0, 5) };
}

/** The compositor's layer tree on page `p`: `now()` reads it afresh (each drawing layer, its device pixels, a canvas's
 *  its own backing, its node); `watch()` starts tracking the peak over every tree sent after; `peak()` reads it. */
async function compositor(b, p) {
  const dpr2 = IPHONE.deviceScaleFactor ** 2;
  let tree = [];
  let peak = null;
  const canvases = new Map();
  const area = (l) => {
    const c = l.backendNodeId ? canvases.get(l.backendNodeId) : undefined;
    return c ? c[0] * c[1] : l.width * l.height * dpr2;
  };
  const sum = (layers) => layers.filter((l) => l.drawsContent && !l.invisible).reduce((a, l) => a + area(l), 0) / 1e6;
  let peakTree = [];
  const off = b.cdp.on((m) => {
    if (m.method !== "LayerTree.layerTreeDidChange" || m.sessionId !== p.sessionId || !m.params.layers) return;
    tree = m.params.layers;
    if (peak === null) return;
    const s = sum(tree);
    if (s > peak) {
      peak = s;
      peakTree = tree.filter((l) => l.drawsContent && !l.invisible);
    }
  });
  const fresh = async () => {
    for (let tries = 0; ; tries++) {
      await p.send("LayerTree.disable").catch(() => {});
      tree = [];
      await p.send("LayerTree.enable");
      // a still page may send no tree at once: a one-pixel layer added and removed asks for one
      if (tries > 0)
        await p.eval(
          `(() => { const e = document.createElement("div"); e.style.cssText = "position:fixed;left:0;top:0;width:1px;height:1px;will-change:transform;pointer-events:none"; document.body.append(e); requestAnimationFrame(() => requestAnimationFrame(() => e.remove())); return true; })()`,
        );
      const got = await until(async () => (tree.length > 0 ? true : null), 8000, "a layer tree").catch(() => null);
      if (got) {
        // the pixel's layer gone again: the tree after it
        if (tries > 0) await sleep(500);
        return;
      }
      if (tries >= 2) throw new Error("no layer tree from the compositor");
    }
  };
  const name = async (id) => {
    try {
      const { object } = await p.send("DOM.resolveNode", { backendNodeId: id });
      const v = await p.send("Runtime.callFunctionOn", {
        objectId: object.objectId,
        functionDeclaration:
          "function () { const e = this; return { canvas: e instanceof HTMLCanvasElement ? [e.width, e.height] : null, name: e.nodeName.toLowerCase() + (e.dataset?.light ? `[${e.dataset.light}]` : '') + (typeof e.className === 'string' && e.className ? '.' + e.className.split(' ')[0] : '') }; }",
        returnByValue: true,
      });
      return v.result?.value ?? null;
    } catch {
      return null;
    }
  };
  // every canvas's backing by node, before any tree is summed (a canvas that is a layer only briefly counts its own)
  const known = async () => {
    try {
      const { root } = await p.send("DOM.getDocument", { depth: 0 });
      const { nodeIds } = await p.send("DOM.querySelectorAll", { nodeId: root.nodeId, selector: "canvas" });
      for (const id of nodeIds) {
        const { node } = await p.send("DOM.describeNode", { nodeId: id });
        const a = node.attributes ?? [];
        const at = (k) => Number(a[a.indexOf(k) + 1] ?? NaN);
        const w = at("width");
        const h = at("height");
        if (Number.isFinite(w) && Number.isFinite(h)) canvases.set(node.backendNodeId, [w, h]);
      }
    } catch {
      // the next reading tries again
    }
  };
  await p.send("DOM.enable").catch(() => {});
  await fresh();
  return {
    async now() {
      await known();
      await fresh();
      const drawing = tree.filter((l) => l.drawsContent && !l.invisible);
      const list = [];
      for (const l of drawing) {
        const n = l.backendNodeId ? await name(l.backendNodeId) : null;
        if (n?.canvas) canvases.set(l.backendNodeId, n.canvas);
        const why = await p.send("LayerTree.compositingReasons", { layerId: l.layerId }).catch(() => null);
        list.push({
          node: n?.name ?? null,
          mpx: Math.round(area(l) / 1e4) / 100,
          why: why?.compositingReasonIds ?? [],
        });
      }
      list.sort((a, c) => c.mpx - a.mpx);
      return { layers: drawing.length, mpx: Math.round(sum(tree) * 100) / 100, list };
    },
    watch() {
      peak = sum(tree);
      peakTree = [];
      return Math.round(peak * 100) / 100;
    },
    /** The most any tree held since `watch()`, and that tree's largest layers. */
    async peak() {
      const v = peak ?? 0;
      peak = null;
      const largest = [...peakTree].sort((a, c) => area(c) - area(a)).slice(0, 4);
      const named = [];
      for (const l of largest)
        named.push(
          `${(l.backendNodeId ? (await name(l.backendNodeId))?.name : null) ?? "?"} ${String(Math.round(area(l) / 1e4) / 100)}`,
        );
      return { mpx: Math.round(v * 100) / 100, largest: named };
    },
    async stop() {
      off?.();
      await p.send("LayerTree.disable").catch(() => {});
    },
  };
}

/** Two fingers on the screen (a second finger on a key would press it, not pinch) take the size to `to`: the phone
 *  follows them as it stands, and is laid out at that size as they lift. Returns the steps taken. */
async function pinch(p, to) {
  const s0 = (await state(p)).phone.scale;
  if (to === s0) return 0;
  const mid = await p.eval(
    `(() => { const r = document.querySelector("[data-lcd]").getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, h: r.height / 2 - 4 }; })()`,
  );
  const h0 = Math.max(6, Math.min(50, mid.h));
  const at = (h) => [
    { x: mid.x, y: mid.y - h, id: 0 },
    { x: mid.x, y: mid.y + h, id: 1 },
  ];
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [at(h0)[0]] });
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at(h0) });
  // the size follows once each has moved by 6 px
  const target = ((h0 + 6 * Math.sign(to - s0)) * to) / s0;
  const moves = 4 * Math.abs(to - s0);
  for (let i = 1; i <= moves; i++) {
    await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: at(h0 + ((target - h0) * i) / moves) });
    await sleep(60);
  }
  const meanwhile = (await state(p)).phone.scale;
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  const reached = await until(
    async () => {
      const s = (await state(p)).phone.scale;
      return s !== s0 ? s : null;
    },
    10000,
    `a step from ${String(s0)}`,
  ).catch(() => s0);
  return meanwhile === s0 ? Math.abs(reached - s0) : 0;
}

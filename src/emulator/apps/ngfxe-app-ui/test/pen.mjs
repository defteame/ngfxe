// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `pen` scene, on the demo core's phone of one wide display that takes touch (`skins=wide`), which draws
// where it is touched: a finger in an upright phone's window, a sideways one and a tablet's, the mouse in a desktop's.
// The four places a phone asks for to measure its film each leave a dot at their own pixel; a line drawn off the
// display goes on along its edge and presses none of the keys there; two fingers are no pen, they change the phone's
// size; on a phone larger than the stage a line scrolls nothing; and with *Precise pen* the phone is touched where a
// finger lifts, not on its way there. A key beside the display is still a key. The phone starts whole, and lies on its
// side in the window that stands; in a phone's sideways window it starts with its keys drawn beside the display. A
// finger is the pen where the display is then, and so in *Screen and keys*.
// What the page says of that stays over the touches, and nothing moves by them. The machine's side is the core's own
// tests'.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  closeView,
  keyCentre,
  openView,
  QUARTERS,
  settledCentre,
  sizeFit,
  sizeStep,
  state,
  stateWhen,
} from "./drive.mjs";
import { fingerAt } from "./haptics.mjs";

const WINDOWS = {
  "390x844": { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
  "844x390": { width: 844, height: 390, deviceScaleFactor: 3, mobile: true },
  "820x1180": { width: 820, height: 1180, deviceScaleFactor: 2, mobile: true },
  "1440x900": { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false },
};
/** The window the phone lies on its side in. */
const TURNED = "390x844";
/** The window it starts in with its keys drawn. */
const DRAWN = "844x390";
/** Those where it can be larger than its stage. */
const LARGE = new Set(["820x1180", "1440x900"]);
/** Where the display's edges are, and what lies between them clear of the four places below and of what it shows. */
const EDGES = (w, h) => [
  [0, 0, w, 3],
  [0, h - 3, w, h],
  [0, 0, 3, h],
  [w - 3, 0, w, h],
];
const INSIDE = [100, 60, 540, 300];
/** The display's size, and the places a tenth of it from its edges, where the Nokia 7710 asks for a tap. */
const [W, H] = [640, 320];
const TARGETS = [
  [64, 32],
  [576, 288],
  [64, 288],
  [576, 32],
];
/** Four others, for the display shown larger: the first four keep their dots. */
const OTHERS = [
  [120, 80],
  [520, 240],
  [120, 240],
  [520, 80],
];

/** The display's box on the page. */
const display = (p) =>
  p.eval(`(() => {
    const r = document.querySelector("[data-phone-keys] [data-lcd] canvas").getBoundingClientRect();
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  })()`);

/** The dark pixels of the display in the box `x0..x1`, `y0..y1`: their bounds and how many. */
const ink = (p, x0, y0, x1, y1) =>
  p.eval(`(() => {
    const c = document.querySelector("[data-phone-keys] [data-lcd] canvas");
    const [x0, y0] = [Math.max(0, ${x0}), Math.max(0, ${y0})];
    const [w, h] = [Math.min(c.width, ${x1}) - x0, Math.min(c.height, ${y1}) - y0];
    const { data } = c.getContext("2d").getImageData(x0, y0, w, h);
    const at = [];
    for (let i = 0; i < w * h; i++) if (data[4 * i] + data[4 * i + 1] + data[4 * i + 2] < 200) at.push([x0 + (i % w), y0 + Math.floor(i / w)]);
    const xs = at.map((a) => a[0]), ys = at.map((a) => a[1]);
    return { n: at.length, x: [Math.min(...xs), Math.max(...xs)], y: [Math.min(...ys), Math.max(...ys)] };
  })()`);

/** What a pointer could have moved besides the pen: the core's key edges, the phone's size, the stage's and the page's
 *  scroll, the page's zoom. */
const facts = (p) =>
  p.eval(`(() => {
    const s = window.__ngfxe.state();
    const g = document.querySelector("[data-phone-scroll]");
    return JSON.stringify([s.core?.keyEdges, s.phone.scale, s.phone.size, g?.scrollLeft, g?.scrollTop, scrollX, scrollY, visualViewport?.scale]);
  })()`);

/** One finger, or the mouse: down, on in steps, up. */
function pointer(p, mouse) {
  const touch = (type, points) => p.send("Input.dispatchTouchEvent", { type, touchPoints: points });
  const click = (type, at, buttons) =>
    p.send("Input.dispatchMouseEvent", { type, x: at.x, y: at.y, button: "left", buttons, clickCount: 1 });
  return async (from, ...way) => {
    if (mouse) await click("mousePressed", from, 1);
    else await touch("touchStart", [fingerAt(from.x, from.y)]);
    let at = from;
    await sleep(40);
    for (const to of way) {
      const was = at;
      for (let i = 1; i <= 8; i++) {
        at = { x: was.x + ((to.x - was.x) * i) / 8, y: was.y + ((to.y - was.y) * i) / 8 };
        if (mouse) await click("mouseMoved", at, 1);
        else await touch("touchMove", [fingerAt(at.x, at.y)]);
        await sleep(20);
      }
    }
    if (mouse) await click("mouseReleased", at, 0);
    else await touch("touchEnd", []);
    await sleep(80);
  };
}

export async function penScene({ page, url, tap, shots }) {
  if (shots) mkdirSync(shots, { recursive: true });
  const windows = [];
  const all = [];
  for (const [w, viewport] of Object.entries(WINDOWS)) {
    const at = new URL(url);
    at.search = "?core=demo&skins=wide";
    const { b, p, errors } = await page({ viewport, at: at.href });
    const steps = [];
    const shot = async (name) => {
      if (!shots) return;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `pen-${w}-${steps.length + 1}-${name}.png`), Buffer.from(data, "base64"));
    };
    try {
      const start = await settledCentre(p, 'button[aria-label="Start Wide phone"]');
      if (viewport.mobile) await tap(p, start);
      else await p.click(start.x, start.y);
      await stateWhen(p, (s) => s.phone?.open && s.phone.state === "running", 20000, "the phone running");
      await sleep(600);
      const draw = pointer(p, !viewport.mobile);
      let box = await display(p);
      const quarters = await p.eval(QUARTERS);
      /** The middle of a pixel of the display, on the page. */
      const on = (x, y) =>
        // turned a quarter to the right, its width runs down the window
        quarters === 1
          ? { x: box.x + box.w - ((y + 0.5) * box.w) / H, y: box.y + ((x + 0.5) * box.h) / W }
          : { x: box.x + ((x + 0.5) * box.w) / W, y: box.y + ((y + 0.5) * box.h) / H };
      const closeUp = () => p.eval(`document.querySelector("[data-close-up]") !== null`);
      /** A tap near each corner is the pen there, and nothing else. A pointer's place is a CSS pixel's part: within a
       *  pixel of the display's either way. */
      const taps = async (name, targets) => {
        const was = await facts(p);
        const dots = [];
        for (const [x, y] of targets) {
          await draw(on(x, y));
          dots.push(await ink(p, x - 12, y - 12, x + 13, y + 13));
        }
        const near = ([a, z], want) => Math.abs((a + z) / 2 - want) <= 1;
        const right = dots.every(
          (d, i) => d.n > 0 && d.n <= 25 && near(d.x, targets[i][0]) && near(d.y, targets[i][1]),
        );
        steps.push({ name, ok: right && (await facts(p)) === was, dots });
      };
      const sideways = box.h > box.w;
      const ok = (await closeUp()) === (w === DRAWN) && sideways === (w === TURNED) && quarters === (sideways ? 1 : 0);
      steps.push({ name: "the window's view", ok, box, quarters });
      await taps("a tap at each corner", TARGETS);
      await shot("taps");
      const now = await display(p);
      const still = ["x", "y", "w", "h"].every((k) => Math.abs(now[k] - box[k]) < 0.1);
      steps.push({ name: "nothing moved by them", ok: still, box: now });
      const view = async (item) => {
        const sheet = await openView(p);
        await p.eval(`document.querySelector(${JSON.stringify(`${sheet} [data-item="${item}"]`)}).click()`);
        await closeView(p);
        await sleep(600);
        box = await display(p);
      };
      if (w === DRAWN) await view("as-whole");
      const whole = box;
      await view("as-large");
      const larger = box.w * box.h > whole.w * whole.h;
      steps.push({ name: "Screen and keys", ok: larger && (await closeUp()), box });
      await taps("four taps on the larger display", OTHERS);
      const [undone] = JSON.parse(await facts(p));
      await draw(await keyCentre(p, "home"));
      await stateWhen(p, (s) => s.phone.keys_down.length === 0, 5000, "the key let go");
      const [done] = JSON.parse(await facts(p));
      steps.push({ name: "a key under it", ok: done === undone + 2, before: undone, after: done });
      await shot("screen-and-keys");
      await view("as-whole");
      // as large as before, or larger by the room the page's words had
      const back = box.w > whole.w - 0.1 && Math.abs(box.w / box.h - whole.w / whole.h) < 0.01;
      steps.push({ name: "the whole phone again", ok: back && !(await closeUp()), box });
      const before = await facts(p);

      // from the middle out over two keys, one above the other, beside the display: along the edge there
      const [menu, next] = [await keyCentre(p, "menu"), await keyCentre(p, "home")];
      await draw(on(320, 130), menu, next);
      const edges = [];
      for (const e of EDGES(W, H)) edges.push((await ink(p, ...e)).n);
      const line = await ink(p, ...INSIDE);
      const kept = (await facts(p)) === before;
      steps.push({ name: "a line off the display", ok: kept && line.n > 100 && Math.max(...edges) > 20, edges, line });
      await shot("line");

      if (viewport.mobile) {
        const two = (type, a, b) =>
          p.send("Input.dispatchTouchEvent", { type, touchPoints: [fingerAt(a.x, a.y, 0), fingerAt(b.x, b.y, 1)] });
        const round = () => ink(p, 250, 180, 390, 220);
        const had = await round();
        const [a, z] = [on(300, 200), on(340, 200)];
        await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [fingerAt(a.x, a.y, 0)] });
        await two("touchStart", a, z);
        for (let i = 1; i <= 8; i++) {
          await two("touchMove", { x: a.x - i * 6, y: a.y }, { x: z.x + i * 6, y: z.y });
          await sleep(20);
        }
        await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        await sleep(500);
        const now = await facts(p);
        const [[edges, scale], [edgesNow, scaleNow]] = [before, now].map((f) => JSON.parse(f));
        const drawn = (await round()).n - had.n;
        await sizeFit(p);
        await sleep(400);
        const [, , size] = JSON.parse(await facts(p));
        const ok = edgesNow === edges && scaleNow > scale && drawn === 0 && size === "fit";
        steps.push({ name: "two fingers", ok, before, now, drawn, size });
      }

      // larger than the stage: the display's own middle in it (close up: `display-zoom.mjs`)
      if (LARGE.has(w)) {
        for (let i = 0; i < 3; i++) await sizeStep(p, "Larger");
        await sleep(400);
        const large = await display(p);
        const view = await p.eval(`(() => {
          const r = document.querySelector("[data-phone-scroll]").getBoundingClientRect();
          return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
        })()`);
        const still = await facts(p);
        await draw(view, { x: view.x - 60, y: view.y - 40 });
        const pixel = [((view.x - large.x) * W) / large.w, ((view.y - large.y) * H) / large.h].map(Math.floor);
        const drawn = await ink(p, pixel[0] - 6, pixel[1] - 6, pixel[0] + 7, pixel[1] + 7);
        const moved = await facts(p);
        steps.push({ name: "larger than the stage", ok: moved === still && drawn.n > 0, still, moved, pixel, drawn });
        await shot("large");
        for (let i = 0; i < 3; i++) await sizeStep(p, "Smaller");
        await sleep(400);
      }

      // a finger that aims first (*Precise pen*): a glass while it goes, the phone touched where it lifts and nowhere on
      // the way
      if (w === TURNED) {
        const sheet = "[data-view-sheet]";
        const has = (selector) => p.eval(`document.querySelector(${JSON.stringify(selector)}) !== null`);
        await tap(p, await settledCentre(p, "[data-stage-view]"));
        await tap(p, await settledCentre(p, `${sheet} [data-sheet-row="precise-pen"] [role="switch"]`));
        const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
        await p.key(esc, true);
        await p.key(esc, false);
        await until(async () => !(await has(sheet)), 5000, "the View sheet closed");
        const finger = (type, ...at) =>
          p.send("Input.dispatchTouchEvent", { type, touchPoints: at.map((a) => fingerAt(a.x, a.y)) });
        const [from, to] = [
          [140, 90],
          [200, 110],
        ];
        const round = ([x, y]) => ink(p, x - 12, y - 12, x + 13, y + 13);
        await finger("touchStart", on(...from));
        for (let i = 1; i <= 8; i++) {
          await finger("touchMove", on(from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8));
          await sleep(20);
        }
        await sleep(120);
        const aims = { glass: await has('[data-loupe="aims"]'), ink: (await round(from)).n + (await round(to)).n };
        await shot("aims");
        await finger("touchEnd");
        await sleep(200);
        const [left, dot, gone] = [(await round(from)).n, await round(to), !(await has("[data-loupe]"))];
        const there =
          dot.n > 0 && dot.n <= 25 && [dot.x, dot.y].every(([a, z], i) => Math.abs((a + z) / 2 - to[i]) <= 1);
        steps.push({
          name: "a finger that aims first",
          ok: aims.glass && aims.ink === 0 && left === 0 && there && gone,
          aims,
          left,
          dot,
          gone,
        });
      }

      const [pressed] = JSON.parse(await facts(p));
      await draw(await keyCentre(p, "back"));
      await stateWhen(p, (s) => s.phone.keys_down.length === 0, 5000, "the key let go");
      const [after] = JSON.parse(await facts(p));
      steps.push({ name: "a key beside it", ok: after === pressed + 2, pressed, after });
      const { phone } = await state(p);
      steps.push({ name: "still running", ok: phone.open && phone.state === "running", state: phone.state });
    } catch (e) {
      // the steps before it stay in the report: the first red one is the cause
      steps.push({ name: "the whole way", ok: false, error: e instanceof Error ? e.message : String(e) });
    } finally {
      all.push(...errors);
      await b.close();
    }
    windows.push({ window: w, ok: steps.every((s) => s.ok), steps });
  }
  return { ok: all.length === 0 && windows.every((w) => w.ok), windows, errors: all };
}

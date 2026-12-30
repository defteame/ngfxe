// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `pinch` scene, on the demo core's phone of one wide display that takes touch (`skins=wide`) in a phone's
// window: two fingers on the phone, and what can come between. While they are down the phone follows them and nothing is
// laid out; as the first of them lifts it is laid out once, at a whole size, from exactly where they left it. A third
// finger ends the pinch there, and the two that stay go on from their own distance; the window turned under the fingers
// ends it at the size the phone has then; and so do the page hidden, the window left and a touch the system takes. A
// call that comes, its window over the stage, leaves the fingers their pinch or ends it, no more. After each the holder
// is as it was, a finger alone is no second one, and the pen touches the display at its own pixel.
//
// The fingers are the page's own events in every browser (pointer events, and the touch events that carry both places):
// no driver but Chrome's moves two (`size-control.mjs` pinches with those).
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { clickSettled, menuAway, menuSection, QUARTERS, settledCentre, state, stateWhen } from "./drive.mjs";

const UP = [430, 932];
const SIDE = [932, 430];

/** The display's size, its own pixels. */
const [W, H] = [640, 320];

/** The page's side: the fingers down by their number, each with the element it came down on, and each frame's box of the
 *  phone as drawn. `down`, `move` and `up` take the fingers they name; the touch events name all that are down. */
const HANDS = `(() => {
  const down = new Map();
  const point = (type, f, on) => on.dispatchEvent(new PointerEvent(type, {
    pointerId: 500 + f.id, pointerType: "touch", isPrimary: f.id === 1, clientX: f.x, clientY: f.y, width: 18, height: 18,
    bubbles: true, cancelable: true, composed: true, buttons: type === "pointerup" ? 0 : 1 }));
  const touch = (type, on) => {
    const e = new Event(type, { bubbles: true, cancelable: true, composed: true });
    const all = [...down.values()].map((f) => ({ identifier: f.id, clientX: f.x, clientY: f.y, target: f.target }));
    Object.defineProperty(e, "touches", { value: all });
    Object.defineProperty(e, "changedTouches", { value: [{ identifier: 0, clientX: 0, clientY: 0, target: on }] });
    on.dispatchEvent(e);
  };
  window.__hands = {
    down(...fs) {
      for (const f of fs) {
        const target = document.elementFromPoint(f.x, f.y);
        down.set(f.id, { ...f, target });
        point("pointerdown", f, target);
        touch("touchstart", target);
      }
    },
    move(...fs) {
      for (const f of fs) {
        Object.assign(down.get(f.id), f);
        point("pointermove", f, down.get(f.id).target);
      }
      touch("touchmove", down.get(fs[0].id).target);
    },
    up(type, ...ids) {
      for (const id of ids) {
        const f = down.get(id);
        down.delete(id);
        // what it came down on is gone from the page: its touch has nowhere to end
        const gone = type === "gone";
        point(type === "touchcancel" ? "pointercancel" : "pointerup", f, gone ? document.body : f.target);
        if (!gone) touch(type, f.target);
      }
    },
  };
  return true;
})()`;

/** What a pinch may leave or change: the phone's size, its box as drawn, what it sets on the holder, the ease under way.
 *  A window on its side may show the display and the keys alone, which have no such holder. */
const FACTS = `(() => {
  const s = window.__ngfxe.state().phone;
  const b = document.querySelector("[data-phone-keys]");
  const h = b.closest("[data-scene-host]");
  const r = document.querySelector("[data-phone-keys] [data-lcd] canvas").getBoundingClientRect();
  return { scale: s.scale, size: s.size, holder: ["scale", "transition", "transform-origin", "will-change"].map((n) => h?.style.getPropertyValue(n)).filter(Boolean).join("; "), k: Number(h?.style.scale || 1),
    eases: b.getAnimations().length, marked: b.hasAttribute("data-easing"), keys: s.keys_down.length,
    display: [r.left, r.top, r.width, r.height] };
})()`;

/** `how` done, and the ease that comes of it held at its first and its last moment: the display's box at each. Null: none
 *  comes. Waited for in the page, as on a busy computer it is over before the driver's next word. */
const easeOf = (how) => `(async () => {
  ${how};
  const b = document.querySelector("[data-phone-keys]");
  const from = performance.now();
  let a = null;
  while ((a = b.getAnimations()[0] ?? null) === null) {
    if (performance.now() - from > 300) return null;
    await new Promise((then) => setTimeout(then, 0));
  }
  const box = () => { const r = document.querySelector("[data-phone-keys] [data-lcd] canvas").getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; };
  const { duration } = a.effect.getComputedTiming();
  a.pause();
  a.currentTime = 0;
  const first = box();
  a.currentTime = duration - 0.01;
  const last = box();
  a.play();
  return { first, last };
})()`;

/** Two places on the phone where neither a key nor the display is, about 120 px apart; where the display fills the
 *  stage, the stage is scrolled to an end of the phone first. Null: none. */
const PLACES = `(() => {
  const scroll = document.querySelector("[data-phone-scroll]");
  const places = () => {
    const stage = scroll.getBoundingClientRect();
    const lcd = document.querySelector("[data-phone-keys] [data-lcd] canvas").getBoundingClientRect();
    const taken = [lcd, ...[...document.querySelectorAll("[data-phone-keys] [data-key]")].map((e) => e.getBoundingClientRect())];
    const free = (x, y) => {
      const e = document.elementFromPoint(x, y);
      const near = taken.some((r) => x > r.left - 16 && x < r.right + 16 && y > r.top - 16 && y < r.bottom + 16);
      return e?.closest("[data-phone-scroll]") && !e.closest("button, a") && !near && window.__ngfxe.touch(x, y, 9) === null;
    };
    const all = [];
    for (let y = stage.top + 8; y < stage.bottom - 8; y += 12)
      for (let x = stage.left + 6; x < stage.right - 6; x += 12) if (free(x, y)) all.push({ x, y });
    let best = null;
    for (const a of all) for (const b of all) {
      const d = Math.hypot(a.x - b.x, a.y - b.y);
      if (d > 60 && (best === null || Math.abs(d - 120) < Math.abs(best.d - 120))) best = { d, a, b };
    }
    return best;
  };
  for (const to of [null, 0, 1e6]) {
    if (to !== null) scroll.scrollTo(to, to);
    const found = places();
    if (found) return found;
  }
  return null;
})()`;

const near = (a, b, by) => a.every((v, i) => Math.abs(v - b[i]) <= by);

export async function pinchScene({ page, url, browser }) {
  const at = new URL(url);
  at.search = "?core=demo&skins=wide";
  const viewport = { width: UP[0], height: UP[1], deviceScaleFactor: 3, mobile: true };
  // Firefox's driver has no device's window: one of that size, and the fingers are the page's own events anyway
  const { b, p, errors } = await page({ viewport: browser === "firefox" ? null : viewport, at: at.href });
  const steps = [];
  const facts = () => p.eval(FACTS);
  const hands = (call) => p.eval(`(window.__hands.${call}, true)`);
  const j = JSON.stringify;
  const size = async ([width, height]) => {
    const mobile = browser !== "firefox";
    await p.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 3, mobile });
    await sleep(700);
  };
  try {
    if (browser === "firefox") await size(UP);
    const start = await settledCentre(p, 'button[aria-label="Start Wide phone"]');
    await p.click(start.x, start.y);
    await stateWhen(p, (s) => s.phone?.open && s.phone.state === "running", 20000, "the phone running");
    await sleep(600);
    await p.eval(HANDS);
    const still = async () => {
      await until(async () => ((await facts()).eases === 0 ? true : null), 5000, "the ease over");
      await sleep(120);
      return facts();
    };
    /** Two fingers put down, then moved to `times` their distance in `n` moves; the facts before and meanwhile. */
    const spread = async (times, n = 8) => {
      const at = await p.eval(PLACES);
      if (at === null) throw new Error("no place for two fingers beside the display and the keys");
      const before = await facts();
      const place = (id, k) => {
        const [mx, my] = [(at.a.x + at.b.x) / 2, (at.a.y + at.b.y) / 2];
        const from = id === 1 ? at.a : at.b;
        return { id, x: mx + (from.x - mx) * k, y: my + (from.y - my) * k };
      };
      await hands(`down(${j(place(1, 1))}, ${j(place(2, 1))})`);
      const seen = [];
      for (let i = 1; i <= n; i++) {
        const k = 1 + ((times - 1) * i) / n;
        await hands(`move(${j(place(1, k))}, ${j(place(2, k))})`);
        seen.push(await facts());
        await sleep(16);
      }
      return { before, seen, now: seen.at(-1), place, times };
    };
    /** Fingers lifted, or anything else that ends a pinch (`how`), and what came of it: the phone laid out exactly where
     *  it was seen, easing from there to where it then stands. */
    const ended = async (how) => {
      const was = await facts();
      const ease = await p.eval(easeOf(how));
      const then = await still();
      const clean = then.holder === "" && !then.marked;
      const joins = ease === null || (near(ease.first, was.display, 0.75) && near(ease.last, then.display, 0.75));
      return { was, ease, then, clean, joins };
    };
    const whole = (f) => Number.isInteger(f.scale);
    const lift = (type, ...ids) => `window.__hands.up(${[type, ...ids].map((x) => j(x)).join(", ")})`;

    /** The phone brought back to the size it began at, by two fingers. */
    const small = async (scale) => {
      for (let i = 0; i < 4 && (await facts()).scale > scale; i++) {
        await spread(0.4);
        await ended(lift("touchend", 1, 2));
      }
      return facts();
    };

    // out and lifted, one finger first; the other, moved on, is no pinch and presses nothing
    const first = await still();
    const out = await spread(1.9);
    const follows = out.seen.every(
      (f, i, all) => f.scale === first.scale && f.eases === 0 && (i === 0 || f.k > all[i - 1].k),
    );
    const one = await ended(lift("touchend", 1));
    await hands(`move(${j(out.place(2, 3))})`);
    const alone = await facts();
    await hands(`up("touchend", 2)`);
    steps.push({
      name: "a finger lifted first",
      ok:
        follows &&
        one.clean &&
        one.joins &&
        one.ease !== null &&
        whole(one.then) &&
        one.then.scale > first.scale &&
        near(alone.display, one.then.display, 0.1) &&
        alone.keys === 0,
      follows,
      ...one,
      alone,
    });

    // in again: back towards the fit
    const inward = await spread(0.55);
    const back = await ended(lift("touchend", 2, 1));
    steps.push({
      name: "pinched back",
      ok: back.clean && back.joins && back.then.scale < inward.before.scale,
      ...back,
    });

    // a third finger, and the first lifted: the two that stay begin at their own distance, so nothing jumps
    const three = await spread(1.7);
    const third = await ended(`window.__hands.down(${j({ ...three.place(1, 1), id: 3 })})`);
    await hands(`up("touchend", 1)`);
    await hands(`move(${j(three.place(2, 1.7))})`);
    const resumed = await facts();
    const rest = await ended(lift("touchend", 2, 3));
    steps.push({
      name: "a third finger",
      ok:
        third.clean &&
        third.joins &&
        whole(third.then) &&
        near(resumed.display, third.then.display, 0.5) &&
        rest.then.scale === third.then.scale &&
        rest.clean &&
        rest.then.keys === 0,
      ...third,
      resumed,
      rest: rest.then,
    });

    // the window turned under the fingers
    const under = await spread(1.6);
    await size(SIDE);
    const turned = await still();
    await hands(`move(${j(under.place(1, 1.6))}, ${j(under.place(2, 1.6))})`);
    const again = await facts();
    const over = await ended(lift("touchend", 1, 2));
    await size(UP);
    const upright = await still();
    steps.push({
      name: "the window turned under the fingers",
      ok:
        turned.holder === "" &&
        !turned.marked &&
        near(again.display, turned.display, 0.5) &&
        over.clean &&
        over.then.scale === turned.scale &&
        upright.holder === "",
      turned,
      again,
      over: over.then,
      upright,
    });

    // the page hidden, the window left, the touch taken by the system: the size reached, and no finger remembered
    const HIDDEN = (on) =>
      `(Object.defineProperty(document, "hidden", { configurable: true, get: () => ${String(on)} }), document.dispatchEvent(new Event("visibilitychange")))`;
    for (const [name, how, after] of [
      [
        "the page hidden",
        HIDDEN(true),
        `(delete document.hidden, document.dispatchEvent(new Event("visibilitychange")))`,
      ],
      ["the window left", `window.dispatchEvent(new Event("blur"))`, "0"],
      ["the touch taken", lift("touchcancel", 1, 2), null],
      ["what they were on gone", lift("gone", 1, 2), null],
    ]) {
      await small(first.scale);
      const s = await spread(1.6);
      const e = await ended(how);
      if (after !== null) await p.eval(`(${after}, ${lift("touchend", 1, 2)}, true)`);
      // one finger alone, off the keys, then a second: a pinch again
      const next = await spread(0.7);
      const n = await ended(lift("touchend", 1, 2));
      steps.push({
        name,
        ok:
          e.clean &&
          e.joins &&
          whole(e.then) &&
          e.then.scale > s.before.scale &&
          next.now.k < 1 &&
          n.clean &&
          n.then.scale <= e.then.scale &&
          n.then.keys === 0,
        ...e,
        next: next.now,
        n: n.then,
      });
    }

    // the pen right after a pinch, the phone at the size it came to: each tap a dot at its own pixel
    await small(first.scale);
    await spread(1.4);
    const pinched = await ended(lift("touchend", 1, 2));
    const q = await p.eval(QUARTERS);
    /** A pixel of the display on the page, its box `[x, y, w, h]`. */
    const on = (px, py, [x, y, w, h] = pinched.then.display) =>
      q === 1
        ? { x: x + w - ((py + 0.5) * w) / H, y: y + ((px + 0.5) * h) / W }
        : { x: x + ((px + 0.5) * w) / W, y: y + ((py + 0.5) * h) / H };
    const stage = await p.eval(
      `(() => { const r = document.querySelector("[data-phone-scroll]").getBoundingClientRect(); return [r.left, r.top, r.right, r.bottom]; })()`,
    );
    /** What is drawn round a pixel of the display, each from it. */
    const inkAt = (px, py) =>
      p.eval(`(() => {
        const c = document.querySelector("[data-phone-keys] [data-lcd] canvas");
        const { data } = c.getContext("2d").getImageData(${px - 12}, ${py - 12}, 25, 25);
        const at = [];
        for (let i = 0; i < 625; i++) if (data[4 * i] + data[4 * i + 1] + data[4 * i + 2] < 200) at.push([(i % 25) - 12, Math.floor(i / 25) - 12]);
        return at;
      })()`);
    const dots = [];
    for (const [px, py] of [
      [320, 200],
      [250, 120],
      [390, 240],
      [300, 90],
    ]) {
      const c = on(px, py);
      if (c.x < stage[0] + 4 || c.x > stage[2] - 4 || c.y < stage[1] + 4 || c.y > stage[3] - 4) continue;
      await hands(`down(${j({ id: 1, ...c })})`);
      await sleep(60);
      await hands(`up("touchend", 1)`);
      await sleep(120);
      const ink = await inkAt(px, py);
      const mean = (k) => ink.reduce((a, v) => a + v[k], 0) / Math.max(1, ink.length);
      dots.push({ at: [px, py], n: ink.length, off: [mean(0), mean(1)] });
    }
    steps.push({
      name: "the pen after a pinch",
      ok: dots.length >= 3 && dots.every((d) => d.n > 0 && d.n <= 25 && d.off.every((v) => Math.abs(v) <= 1)),
      scale: pinched.then.scale,
      dots,
    });
    // two fingers on the display itself are no pen, whenever the second comes: before the first is told as the pen (it
    // then never was, and draws nothing), or after (its stroke ends there: a dot under the first, none under the second)
    for (const [name, wait, py] of [
      ["two fingers on the display at once", 15, 40],
      ["two fingers on the display, the second late", 150, 280],
    ]) {
      const from = await small(first.scale);
      const [a, b] = [
        [180, py],
        [460, py],
      ];
      const [pa, pb] = [a, b].map(([px, y]) => on(px, y, from.display));
      const inks = async () => [(await inkAt(...a)).length, (await inkAt(...b)).length];
      const were = await inks();
      const move = (k) => {
        const [mx, my] = [(pa.x + pb.x) / 2, (pa.y + pb.y) / 2];
        const at = (id, c) => ({ id, x: mx + (c.x - mx) * k, y: my + (c.y - my) * k });
        return hands(`move(${j(at(1, pa))}, ${j(at(2, pb))})`);
      };
      await hands(`down(${j({ id: 1, ...pa })})`);
      await sleep(wait);
      await hands(`down(${j({ id: 2, ...pb })})`);
      for (const k of [1.1, 1.3, 1.6]) {
        await move(k);
        await sleep(16);
      }
      const e = await ended(lift("touchend", 1, 2));
      await sleep(150);
      const are = await inks();
      steps.push({
        name,
        ok:
          e.clean &&
          e.joins &&
          whole(e.then) &&
          e.then.scale > from.scale &&
          e.then.keys === 0 &&
          are[1] === were[1] &&
          (wait < 40 ? are[0] === were[0] : are[0] - were[0] <= 25),
        were,
        are,
        ...e,
      });
    }
    // a call that comes while the fingers are down: its window asked for over the stage, then the phone ringing
    await small(first.scale);
    const calls = await spread(1.4);
    await menuSection(p, "actions");
    await clickSettled(p, "button", "Incoming call");
    await clickSettled(p, '[role="dialog"] button', "Call the phone");
    await menuAway(p);
    const rings = await stateWhen(p, (s) => s.phone.call === "ringing", 5000, "the phone ringing");
    await hands(`move(${j(calls.place(1, 1.7))}, ${j(calls.place(2, 1.7))})`);
    const during = await facts();
    const rung = await ended(lift("touchend", 1, 2));
    steps.push({
      name: "a call under the fingers",
      ok: rung.clean && rung.joins && whole(rung.then) && rung.then.scale > calls.before.scale && rung.then.keys === 0,
      call: rings.phone.call,
      during,
      ...rung,
    });
    const { phone } = await state(p);
    steps.push({ name: "still running", ok: phone.open && phone.state === "running", state: phone.state });
  } catch (e) {
    // the steps before it stay in the report: the first red one is the cause
    steps.push({ name: "the whole way", ok: false, error: e instanceof Error ? e.message : String(e) });
  } finally {
    await b.close();
  }
  return { ok: errors.length === 0 && steps.every((s) => s.ok), steps, errors };
}

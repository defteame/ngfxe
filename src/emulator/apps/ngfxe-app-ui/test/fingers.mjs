// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `two-fingers` and `touch-keys` scenes: each finger holding its own key; a finger's touch areas on every
// phone, real fingers beside each key, quick taps at the machine's pace. The page, the die's import and the options are
// the harness's (e2e.mjs's `page`, `importDie`, `steps`, `opt`); the driving is drive.mjs's.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import {
  altShift,
  chooseSkin,
  drawnDown,
  guestMs,
  guestWait,
  isDown,
  keyCentre,
  KEYS,
  looks,
  mouseAndFinger,
  oneAtATime,
  powerOn,
  pressPhone,
  runFor,
  screen,
  state,
  stateWhen,
} from "./drive.mjs";

export async function twoFingers({ page, importDie, steps }) {
  const portrait = { width: 390, height: 844, deviceScaleFactor: 3, mobile: true };
  const { b, p, errors } = await page({ viewport: portrait });
  try {
    await importDie(p);
    await powerOn(p, steps);
    // the machine stopped while the page looks (the status still shows the keys the core's translator holds)
    await runFor(p, 0);
    const at = (name) => keyCentre(p, name);
    const [two, nine, five] = [await at("2"), await at("9"), await at("5")];
    const touch = (type, points) =>
      p.send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([c, id]) => ({ x: c.x, y: c.y, id })) });
    // the keys down in the machine's `keys_down`, and those drawn pressed
    const downs = (s) => ["2", "5", "9"].filter((k) => isDown(s, k)).join(" ");
    const drawn = () => drawnDown(p);
    const when = (want, what) => stateWhen(p, (s) => downs(s) === want, 5000, what);
    await touch("touchStart", [[two, 0]]);
    const before = await when("2", "the 2 down under the first finger");
    // a phone that reads one key at a time lets go of the 2 for the 9, once the 2 has had its least time in the machine;
    // on screen both stay pressed, as the fingers press them
    const one = oneAtATime(before);
    const together = one ? "9" : "2 9";
    await touch("touchStart", [
      [two, 0],
      [nine, 1],
    ]);
    if (one) await runFor(p, 100);
    const both = await when(together, one ? "the 9 down, the 2 let go for it" : "the 2 and the 9 down together");
    const bothDrawn = await drawn();
    // the two fingers slide apart, as two thumbs on a game's keys do: no pinch takes them; what is held stays, the
    // phone's size and the page's zoom unchanged, the stage not scrolled
    const apart = (c, dx) => ({ x: c.x + dx, y: c.y });
    for (const dx of [6, 12, 18]) {
      await touch("touchMove", [
        [apart(two, -dx), 0],
        [apart(nine, dx), 1],
      ]);
      await sleep(60);
    }
    const slid = await state(p);
    const view = await p.eval(
      `({ zoom: visualViewport.scale, scrolled: (() => { const g = document.querySelector("[data-phone-scroll]"); return g.scrollLeft + g.scrollTop; })() })`,
    );
    await touch("touchMove", [
      [two, 0],
      [nine, 1],
    ]);
    // held through the machine's own time: its keypad scan has them
    const ran = await runFor(p, 300);
    const held = downs(ran);
    // the first finger lifts (a touch end naming its point only): the 2 lets go, the 9 stays
    await touch("touchEnd", [[two, 0]]);
    if (one) await runFor(p, 100);
    const first = await when("9", "the 2 up, the 9 still down");
    const firstDrawn = await drawn();
    await touch("touchEnd", []);
    const second = await when("", "the 9 up once its own finger lifts");
    // two fingers on one key: down once, held until the second lifts
    const near = { x: five.x + 2, y: five.y + 2 };
    await touch("touchStart", [[five, 2]]);
    await touch("touchStart", [
      [five, 2],
      [near, 3],
    ]);
    const shared = await when("5", "the 5 down under two fingers");
    await touch("touchEnd", [[five, 2]]);
    await sleep(500);
    const oneLifted = downs(await state(p));
    await touch("touchEnd", []);
    // a pointer's press is held at least the core's minimum of machine time: the machine runs past it
    await runFor(p, 100);
    const bothLifted = await when("", "the 5 up once both lifted");
    // the mouse and a finger together, the machine running again: each its own key
    await altShift(p, KEYS.p);
    await stateWhen(p, (s) => !s.phone.paused, 10000, "the machine running again");
    const mixed = await mouseAndFinger(p, "3", "7");
    return {
      ok:
        bothDrawn === "2 9" &&
        downs(slid) === together &&
        slid.phone.scale === both.phone.scale &&
        view.zoom === 1 &&
        view.scrolled === 0 &&
        held === together &&
        firstDrawn === "9" &&
        oneLifted === "5" &&
        !!second &&
        !!shared &&
        !!bothLifted &&
        mixed.ok &&
        errors.length === 0,
      one_at_a_time: one,
      skin: both.phone.skin,
      photo: both.phone.photo,
      slid_apart: { keys: downs(slid), scale: [both.phone.scale, slid.phone.scale], ...view },
      both: {
        keys_down: both.phone.keys_down,
        drawn: bothDrawn,
        held_through_ms: ran.phone.guest_ms - both.phone.guest_ms,
      },
      first_lifted: { keys_down: first.phone.keys_down, drawn: firstDrawn },
      one_key_two_fingers: { one_lifted: oneLifted },
      mouse_and_finger: mixed,
      errors,
    };
  } finally {
    await b.close();
  }
}

/** The keys whose touch areas reach out beside the phone (the side keys and the power key on top), listed apart. */
const SIDE_NAMES = new Set(["volup", "voldown", "power", "ptt", "camera"]);

/** The touch areas' table on the phone shown: every key's box, points 1.5 mm and 3 mm outside the middle of each side
 *  (`mmPx` CSS pixels per mm; a point inside another key's own outline is that key's and counted apart), what the exact
 *  outline found there (`hit`, before) and what a finger there presses (`touch`, the page's own path, a finger of
 *  `contact` CSS pixels' half size). */
async function touchTable(p, mmPx, contact) {
  return p.eval(`(() => {
    const sc = window.__ngfxe.scene();
    const names = window.__ngfxe.state().phone.names;
    const [ox, oy] = sc.origin;
    const boxOf = (s) => {
      if (s.rect) return s.rect;
      if (s.ellipse) return s.ellipse;
      const xs = s.polygon.map((q) => q[0]);
      const ys = s.polygon.map((q) => q[1]);
      const x = Math.min(...xs), y = Math.min(...ys);
      return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
    };
    const name = (h) => (h === null || h === undefined ? null : typeof h === "number" ? names[h] : "key" in h ? names[h.key] : "move");
    const rows = [];
    for (const item of sc.scene.items) {
      for (const pl of item.places) {
        if (!("key" in pl)) continue;
        const b = boxOf(pl.shape);
        const me = names[pl.key];
        const row = { key: me, w_mm: +(b.w / ${mmPx}).toFixed(1), h_mm: +(b.h / ${mmPx}).toFixed(1), points: 0, neighbours: 0, screen: 0, before: 0, after: 0, other: 0, none: 0, lost: 0 };
        for (const mm of [1.5, 3]) {
          const d = mm * ${mmPx};
          for (const [x, y] of [[b.x - d, b.y + b.h / 2], [b.x + b.w + d, b.y + b.h / 2], [b.x + b.w / 2, b.y - d], [b.x + b.w / 2, b.y + b.h + d]]) {
            const before = name(window.__ngfxe.hit(ox + x, oy + y));
            if (before !== null && before !== me) {
              row.neighbours++;
              continue;
            }
            // a display takes no finger
            if (item.screens.some((q) => x >= q.box.x && y >= q.box.y && x < q.box.x + q.box.w && y < q.box.y + q.box.h)) {
              row.screen++;
              continue;
            }
            row.points++;
            if (before === me) row.before++;
            const after = name(window.__ngfxe.touch(ox + x, oy + y, ${contact}));
            if (after === me) row.after++;
            else if (after === null) {
              row.none++;
              // a finger 1.5 mm off a key that presses nothing: lost
              if (mm === 1.5) {
                row.lost++;
                (row.lostAt ??= []).push([Math.round(x), Math.round(y)]);
                row.shape = JSON.stringify(pl.shape).slice(0, 400);
              }
            } else row.other++;
          }
        }
        rows.push(row);
      }
    }
    return { skin: sc.skin, rows };
  })()`);
}

/** The table's sums: the points where a finger just outside a key pressed it, before (exact outlines) and after. */
function tableSums(t) {
  const sum = (rows, k) => rows.reduce((n, r) => n + r[k], 0);
  const side = t.rows.filter((r) => SIDE_NAMES.has(r.key));
  return {
    skin: t.skin,
    keys: t.rows.length,
    points: sum(t.rows, "points"),
    before: sum(t.rows, "before"),
    after: sum(t.rows, "after"),
    side: {
      keys: side.map((r) => r.key),
      points: sum(side, "points"),
      before: sum(side, "before"),
      after: sum(side, "after"),
    },
  };
}

/** A real finger (the DevTools' touch, `radius` CSS pixels) beside each key, 1.5 mm outside the middle of its box's
 *  side facing away from the phone's middle, the machine running: the key the machine got (`keys_down`), each let go
 *  before the next. */
async function fingersBeside(p, mmPx, radius, mm = 1.5, only = null) {
  const spots = await p.eval(`(() => {
    const sc = window.__ngfxe.scene();
    const names = window.__ngfxe.state().phone.names;
    const [ox, oy] = sc.origin;
    const out = [];
    for (const item of sc.scene.items) {
      const cx = item.body.x + item.body.w / 2;
      for (const pl of item.places) {
        if (!("key" in pl)) continue;
        const s = pl.shape;
        const b = s.rect ?? s.ellipse ?? (() => {
          const xs = s.polygon.map((q) => q[0]);
          const ys = s.polygon.map((q) => q[1]);
          const x = Math.min(...xs), y = Math.min(...ys);
          return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
        })();
        if (${JSON.stringify(only)} !== null && !${JSON.stringify(only)}.includes(names[pl.key])) continue;
        const d = ${mm} * ${mmPx};
        const left = b.x + b.w / 2 < cx;
        const x = left ? b.x - d : b.x + b.w + d;
        const y = b.y + b.h / 2;
        const exact = window.__ngfxe.hit(ox + x, oy + y);
        if (exact !== null) continue; // inside another key's own outline: that key's anyway
        // beyond the window (a phone as wide as the screen has no ground beside it): no finger lands there
        if (ox + x < 1 || ox + x > innerWidth - 1 || oy + y < 1 || oy + y > innerHeight - 1) continue;
        out.push({ key: names[pl.key], x: ox + x, y: oy + y, page: window.__ngfxe.touch(ox + x, oy + y, ${radius}) });
      }
    }
    return out;
  })()`);
  const names = (await state(p)).phone.names;
  const rows = [];
  for (const s of spots) {
    if (s.key === "power") continue; // a press of the power key switches nothing here, but its long press would
    await p.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [{ x: s.x, y: s.y, radiusX: radius, radiusY: radius, id: 0 }],
    });
    const got = await until(
      async () => {
        const st = await state(p);
        if (!st) return null;
        const down = st.phone.keys_down.map((k) => names[k]);
        return down.length > 0 ? down.join(" ") : null;
      },
      5000,
      `a key down under a finger beside ${s.key}`,
    ).catch(() => "-");
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await until(async () => ((await state(p))?.phone.keys_down.length === 0 ? true : null), 10000, "the key up").catch(
      () => null,
    );
    rows.push({ key: s.key, pressed: got, page: s.page === null ? "-" : names[s.page] });
  }
  return rows;
}

/** Whether two screens (PNGs, base64) show the same number being dialled: their pixels alike in the band of the dialled
 *  digits, between the signal bars on the left and the battery on the right, which move on their own. */
function sameDigits(a, b) {
  const pa = pngPixels(Buffer.from(a, "base64"));
  const pb = pngPixels(Buffer.from(b, "base64"));
  if (pa.w !== pb.w || pa.h !== pb.h) return false;
  const [x0, x1] = [Math.floor(pa.w * 0.08), Math.floor(pa.w * 0.9)];
  const [y0, y1] = [Math.floor(pa.h * 0.62), Math.floor(pa.h * 0.86)];
  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      const i = (y * pa.w + x) * 4;
      if (pa.px[i] !== pb.px[i] || pa.px[i + 1] !== pb.px[i + 1] || pa.px[i + 2] !== pb.px[i + 2]) return false;
    }
  }
  return true;
}

/** Quick taps of the 2, the 5 and the 8 with a finger, each held `ms` of wall time: at the machine's own pace
 *  (`stopped` false), or with the machine stopped while the finger is down and run 400 ms of its time after each tap,
 *  the slowest a machine can be beside a finger (CPU throttling does not slow the core's worker: 99 % at 4×). The
 *  screen after them must match the same digits typed as the tests type them (each held 300 ms of machine time): the
 *  firmware took each tap once. */
async function quickTaps(p, stopped, ms, shots) {
  const clear = async () => {
    await pressPhone(p, "end");
    await pressPhone(p, "end");
  };
  await clear();
  const at = {};
  for (const k of ["2", "5", "8"]) at[k] = await keyCentre(p, k);
  for (const k of ["2", "5", "8"]) {
    if (stopped) await runFor(p, 0);
    await p.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [{ x: at[k].x, y: at[k].y, radiusX: 15, radiusY: 15, id: 0 }],
    });
    await sleep(ms);
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    if (stopped) await runFor(p, 400);
    else await sleep(400);
  }
  if (stopped) {
    await altShift(p, KEYS.p);
    await stateWhen(p, (s) => !s.phone.paused, 10000, "the machine running again");
  }
  await guestWait(p, await guestMs(p), 1500);
  const tapped = await screen(p);
  await clear();
  for (const k of ["2", "5", "8"]) await pressPhone(p, k);
  await guestWait(p, await guestMs(p), 1500);
  const typed = await screen(p);
  await clear();
  // --shots DIR: both screens kept there (the evidence of a difference)
  if (shots) {
    mkdirSync(shots, { recursive: true });
    const name = `taps-${stopped ? "stopped" : "running"}-${ms}`;
    writeFileSync(join(shots, `${name}-tapped.png`), Buffer.from(tapped, "base64"));
    writeFileSync(join(shots, `${name}-typed.png`), Buffer.from(typed, "base64"));
  }
  return { stopped, ms, same: sameDigits(tapped, typed) };
}

/** Two quick taps at a point (`gap` ms apart): the page's own zoom after them. */
async function doubleTap(p, at, gap = 60) {
  for (let i = 0; i < 2; i++) {
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at.x, y: at.y, id: 0 }] });
    await sleep(30);
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(gap);
  }
  await sleep(600);
  return p.eval("visualViewport.scale");
}

/** The phone's looks in turn: its photo (the default) and the drawn phone (Generic, by the View menu's looks). */
export async function toGeneric(p) {
  if (!(await p.eval(`!!document.querySelector("[data-stage-view]")`))) return false;
  const generic = (await looks(p).catch(() => [])).map((l) => l.name).find((t) => /generic/i.test(t)) ?? null;
  if (generic === null) return false;
  await chooseSkin(p, generic);
  await stateWhen(p, (s) => s.phone.photo === false, 20000, "the drawn phone");
  await sleep(1000);
  return true;
}

export async function touchKeys({ page, importDie, steps, opt }) {
  const devices = [
    // an iPhone's points (153 an inch at 3 pixels a point), an Android's 160 an inch
    {
      id: "iphone",
      viewport: { width: 390, height: 844, deviceScaleFactor: 3, mobile: true },
      mmPx: 153 / 25.4,
      ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1",
    },
    {
      id: "android",
      viewport: { width: 412, height: 915, deviceScaleFactor: 2.625, mobile: true },
      mmPx: 160 / 25.4,
      ua: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36",
    },
  ].filter((d) => opt("--devices", "iphone").split(",").includes(d.id));
  // the quick taps' lengths, ms of wall time (none: no taps)
  const tapMs = (opt("--taps", "") || "")
    .split(",")
    .filter((x) => x !== "")
    .map(Number);
  const out = { ok: true, devices: [] };
  for (const dev of devices) {
    // the device's own user agent, which sets the page's density (an iPhone's points, Android's 160 an inch)
    const ua = `Object.defineProperty(navigator, "userAgent", { get: () => ${JSON.stringify(dev.ua)} });`;
    const { b, p, errors } = await page({ viewport: dev.viewport, preload: ua });
    try {
      await importDie(p);
      const taps = tapMs.length > 0 && dev.id === "iphone";
      await powerOn(p, taps ? steps : 1);
      // a finger's contact: 3 mm round (a fingertip's 6 mm across, at its lightest)
      const radius = 3 * dev.mmPx;
      const r = { device: dev.id, skins: [] };
      for (const generic of [false, true]) {
        if (generic && !(await toGeneric(p))) continue;
        const table = await touchTable(p, dev.mmPx, radius);
        const sums = tableSums(table);
        const fingers = dev.id === "iphone" ? await fingersBeside(p, dev.mmPx, radius) : [];
        // a side key from 8 mm out beside the phone, over the stage's ground
        if (dev.id === "iphone") {
          const outward = await fingersBeside(p, dev.mmPx, radius, 8, ["volup", "voldown", "ptt"]);
          fingers.push(...outward.map((f) => ({ ...f, mm: 8 })));
          if (outward.some((f) => f.pressed !== f.key)) {
            out.ok = false;
            r.outward = outward;
          }
        }
        r.skins.push({ ...sums, rows: table.rows, fingers });
        // every point a finger just outside a key reaches that key or a nearer neighbour, none falls through to
        // nothing within 1.5 mm; the real fingers press what the page's path says
        const missed = table.rows.filter((x) => x.lost > 0);
        const wrong = fingers.filter((f) => f.pressed !== f.page && !(f.page === "-" && f.pressed === "-"));
        if (sums.after <= sums.before || missed.length > 0 || wrong.length > 0) {
          out.ok = false;
          r.missed = missed.map((x) => x.key);
          r.wrong = wrong;
        }
      }
      // a double tap on a key's edge, and on the phone's body: the page never zooms
      const five = await keyCentre(p, "5");
      r.double_tap = { key_edge: await doubleTap(p, { x: five.x + five.w / 2 - 1, y: five.y }) };
      if (r.double_tap.key_edge !== 1) out.ok = false;
      if (taps) {
        // the machine's pace, at this page's full speed and slowed by CPU throttling (as a phone runs it)
        r.taps = [];
        for (const stopped of [false, true])
          for (const ms of tapMs) r.taps.push(await quickTaps(p, stopped, ms, opt("--shots")));
        if (!r.taps.every((t) => t.same)) out.ok = false;
      }
      if (errors.length > 0) out.ok = false;
      r.errors = errors;
      out.devices.push(r);
    } finally {
      await b.close();
    }
  }
  return out;
}

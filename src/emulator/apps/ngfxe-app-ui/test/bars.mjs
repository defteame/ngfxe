// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `bars` scene, on the demo core: on a phone's window the bar can be had back from every state. The states
// follow each other in every order, two by two, in one walk: a press of the arrow in the bar's corner, the page turned
// upright and to either side, the browser's full screen on or off, a while passed, the menu opened, the page loaded
// again; and, for a phone held on its side, the page turned round by the person. After each step the arrow is pressed
// twice by a finger. Of a bar that is there, each item is on top where it is drawn and the bar is as long as the edge it
// stands along; of one that is away nothing but the arrow can be pressed; that is the page's one control of the bar in
// every state, at one place whether the bar is there or not; no key and no display of the phone lies under it or under
// the bar; and the phone is where it was once the bar has come and gone.
//
// On a page on its side the stage ends above the home indicator, keeps clear of the notch and has the room at the other
// end but for the glass's round corners; what lies round it is its own ground.
//
// Before the walk two fingers on the bar are tried: they zoom nothing. Over a menu they are the browser's own zoom of the
// page, and the page zoomed so is brought back by two fingers on the bar.
//
// `live`: the browser's made-up camera and microphone in the phone's use, the page has a sign of both in sight (whole in
// the window, nothing over it) with the bar there and without it, in a computer's window and its full screen and in a
// phone's window on its side.
//
// `--phones`: some of them, by commas (`live` among them); `--shots DIR`: a picture where something is wrong, and of
// each look of `live`.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { choose, click, configure, openView, powerOn, saveConfig, state } from "./drive.mjs";

/** A phone held upright, one held on its side and one that is so while it is open. */
const PHONES = {
  drawn: { name: "Everyday phone" },
  wide: { skins: "wide", name: "Wide phone", lies: true },
  communicator: { skins: "communicator", name: "Communicator", lies: true, opens: true },
};

/** A phone's browser held upright and to either side, with the safe areas of a phone with a notch. */
const HELD = {
  upright: { width: 393, height: 700, angle: 0, safe: { top: 0, right: 0, bottom: 0, left: 0 } },
  left: { width: 852, height: 335, angle: 90, safe: { top: 0, right: 59, bottom: 21, left: 59 } },
  right: { width: 852, height: 335, angle: 270, safe: { top: 0, right: 59, bottom: 21, left: 59 } },
};

/** The bar as a finger finds it: which of its items are on top at their middle, how long it is beside the window's edge
 *  it stands along, the controls in its corner that a press reaches, and the phone's box. */
const READ = `(() => {
  const bar = document.querySelector("footer[data-status-line]");
  if (bar === null) return null;
  const mid = (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
  const top = (e) => { const at = document.elementFromPoint(...mid(e)); return at !== null && e.contains(at); };
  const items = ["[data-speed]", "[data-net]", "[data-stage-view]", "[data-menu-toggle]"]
    .map((m) => bar.querySelector(m)).filter((e) => e !== null);
  const r = bar.getBoundingClientRect();
  const lies = r.width > r.height;
  // whatever says that it has the bar, or is marked so
  const controls = [...document.querySelectorAll("button, [role=button]")].filter((e) =>
    e.matches("[data-bar-toggle]") || /\\bbars?\\b/i.test(e.getAttribute("aria-label") ?? e.textContent));
  const corner = controls.filter(top);
  const phone = document.querySelector("[data-phone-keys]")?.getBoundingClientRect();
  const stage = document.querySelector("[data-stage-area]").getBoundingClientRect();
  const ground = (e) => getComputedStyle(e).backgroundColor;
  return {
    stage: [stage.left, innerWidth - stage.right, innerHeight - stage.bottom].map(Math.round),
    // what is seen round the stage: the first part it stands in that has a ground
    round: (() => {
      let at = document.querySelector('[data-slot="app-frame-middle"]');
      while (ground(at) === "rgba(0, 0, 0, 0)" && at.parentElement !== null) at = at.parentElement;
      return ground(at);
    })(),
    past: ground(document.body),
    items: items.length,
    seen: items.filter(top).length,
    short: Math.round((lies ? innerWidth - r.width : innerHeight - r.height) * 10) / 10,
    corner: corner.map((e) => ({ at: mid(e).map(Math.round), words: e.getAttribute("aria-label") })),
    // what a press at the place of a control finds that it does not reach
    under: corner.length > 0 ? null : controls.map((e) => {
      const at = document.elementFromPoint(...mid(e));
      return mid(e).map(Math.round).join(" ") + ": " + (at === null ? "nothing" : at.outerHTML.slice(0, 160));
    }),
    // the arrow's place: its box, its ground, its button's box and which way its sign points
    tab: corner.map((e) => {
      const tab = e.closest("[data-bar-corner]");
      const box = (at) => {
        const r = at.getBoundingClientRect();
        return [r.left, r.top, r.width, r.height].map(Math.round).join(" ");
      };
      // drawn pointing down; what folds and turns it, from the inside out
      let [x, y] = [0, 1];
      for (let at = tab.querySelector("[data-bar-sign] path"); at !== tab; at = at.parentElement) {
        const own = getComputedStyle(at);
        const m = new DOMMatrix(own.rotate === "none" ? undefined : "rotate(" + own.rotate + ")");
        if (own.transform !== "none") m.multiplySelf(new DOMMatrix(own.transform));
        [x, y] = [m.a * x + m.c * y, m.b * x + m.d * y].map(Math.round);
      }
      const points = { "0,1": "down", "0,-1": "up", "1,0": "right", "-1,0": "left" }[x + "," + y] ?? x + "," + y;
      return [box(tab), ground(tab), box(e), "points " + points].join(", ");
    })[0] ?? null,
    full: document.querySelector("[data-immersive]") !== null,
    // what of the phone lies under the arrow's own box, or under a bar that is there; a key on the case's own edge, which
    // goes on under the bar, is read and pressed by its sign on the case (a word of the page's lies over that for a moment)
    covered: [...corner.map((e) => e.closest("[data-bar-corner]")), ...(bar.closest("[inert]") ? [] : [bar])].flatMap((e) => {
      const c = e.getBoundingClientRect();
      return [...document.querySelectorAll("[data-phone-keys] :is([data-key], [data-lcd], [data-sub-display])")].filter((k) => {
        const r = k.getBoundingClientRect();
        return r.width > 0 && r.left < c.right - 0.5 && r.right > c.left + 0.5 && r.top < c.bottom - 0.5 && r.bottom > c.top + 0.5;
      }).map((k) => k.dataset.key ?? "the display")
        .filter((key) => ![...document.querySelectorAll("[data-pill]")].some((sign) => sign.dataset.pill.split(" ").includes(key) && (top(sign) || document.elementFromPoint(...mid(sign))?.closest("[data-note-strip]") !== null)));
    }),
    turned: document.documentElement.dataset.turned ?? "as the window",
    phone: phone === undefined ? null : [phone.left, phone.top, phone.width, phone.height].map(Math.round).join(" "),
  };
})()`;

/** Each of `n` things followed by each other and by itself, once. */
function everyPair(n) {
  const walk = [];
  const next = Array.from({ length: n }, () => 0);
  const go = (from) => {
    while (next[from] < n) {
      const to = next[from]++;
      go(to);
      walk.push(to);
    }
  };
  go(0);
  return walk.reverse();
}

/** What says that a camera or a microphone is live and is seen: whole in the window, and nothing over it. */
const LIVE = `[...document.querySelectorAll("[data-live-lamp], [data-live], [data-live-sign]")].filter((e) => {
  const r = e.getBoundingClientRect();
  if (r.width < 8 || r.height < 8 || r.left < 0 || r.top < 0 || r.right > innerWidth || r.bottom > innerHeight) return false;
  // the arrow's sign lets a press through to the arrow's button: not for this look
  e.style.pointerEvents = "auto";
  const over = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
  e.style.pointerEvents = "";
  return (e.matches("[data-live-lamp]") ? e.closest("button") : e).contains(over);
}).map((e) => e.dataset.liveSign ?? e.dataset.liveLamp ?? e.querySelector("button").textContent)`;

/** The looks of `live`: what is seen in each, by its words, and what is wrong. */
async function live({ page, url, shots }) {
  const at = new URL(url);
  at.search = "?core=demo&skins=wide";
  const extra = ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--window-size=1440,900"];
  const { b, p, errors } = await page({ at: at.href, extra });
  const seen = {};
  const look = async (name) => {
    await sleep(700);
    seen[name] = await p.eval(LIVE);
    if (shots === null) return;
    const { data } = await p.send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, `live-${name.replaceAll(" ", "-")}.png`), Buffer.from(data, "base64"));
  };
  const away = `document.querySelector("[data-bar-corner][data-away]") !== null`;
  const barsBack = async () => {
    await click(p, "[data-bar-toggle]", "");
    await until(() => p.eval(`!(${away}) || null`), 5000, "the bar there");
  };
  try {
    const { name } = PHONES.wide;
    await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
    await configure(p, name);
    for (const kind of ["camera", "mic"]) {
      await choose(p, kind, "ask");
      await until(async () => (await state(p))?.live[kind].chosen ?? null, 30000, `the browser's ${kind}`);
    }
    await saveConfig(p);
    await powerOn(p, 1, name);
    const named = async () => {
      const now = (await state(p))?.live.status;
      return now?.camera && now.mic ? now : null;
    };
    await until(named, 30000, "the phone's status naming both");
    await look("a computer");
    await openView(p);
    await click(p, '[data-item="immersive"]', "");
    await until(() => p.eval(`${away} || null`), 5000, "the bars gone");
    await look("a computer in full screen");
    await barsBack();
    await look("its bars back");
    await openView(p);
    await click(p, '[data-item="immersive"]', "");
    const { width, height, angle, safe } = HELD.left;
    await p.send("Emulation.setSafeAreaInsetsOverride", { insets: safe });
    await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    await p.send("Emulation.setDeviceMetricsOverride", {
      width,
      height,
      deviceScaleFactor: 2,
      mobile: true,
      screenOrientation: { type: "landscapePrimary", angle },
    });
    await until(() => p.eval(`${away} || null`), 5000, "a phone's window");
    await look("a phone on its side");
    await barsBack();
    await look("its bar there");
  } catch (e) {
    errors.push(String(e.message ?? e));
    await look("failed").catch(() => undefined);
  } finally {
    await b.close();
  }
  const [both, bar] = [["camera and microphone"], ["LIVE camera and microphone"]];
  const due = {
    "a computer": bar,
    "a computer in full screen": both,
    "its bars back": bar,
    "a phone on its side": both,
    "its bar there": ["camera", "mic"],
  };
  const bad = Object.entries(due)
    .filter(([name, is]) => JSON.stringify(seen[name]) !== JSON.stringify(is))
    .map(([name, is]) => ({ at: `live: ${name}`, due: is, seen: seen[name] ?? null }));
  if (errors.length > 0) bad.push({ at: "live", errors });
  return { seen, bad };
}

export async function bars({ page, url, opt }) {
  const only = opt("--phones", null)?.split(",") ?? [...Object.keys(PHONES), "live"];
  const shots = opt("--shots", null);
  if (shots !== null) mkdirSync(shots, { recursive: true });
  const bad = [];
  const steps = {};
  if (only.includes("live")) {
    const looked = await live({ page, url, shots });
    steps.live = looked.seen;
    bad.push(...looked.bad);
  }
  for (const id of only.filter((x) => x !== "live")) {
    const phone = PHONES[id];
    const at = new URL(url);
    at.search = "";
    for (const [k, v] of Object.entries({ core: "demo", still: "1", ...(phone.skins && { skins: phone.skins }) }))
      at.searchParams.set(k, v);
    const { b, p, errors } = await page({ at: at.href });
    const tap = async ([x, y]) => {
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y, id: 0 }] });
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    };
    let held = "upright";
    /** The tab of a bar that is away, by how the window is held and how the page lies in it. */
    const tabs = {};
    const hold = async (how) => {
      held = how;
      const { width, height, angle, safe } = HELD[how];
      await p.send("Emulation.setSafeAreaInsetsOverride", { insets: safe });
      await p.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: 2,
        mobile: true,
        screenOrientation: { type: angle === 0 ? "portraitPrimary" : "landscapePrimary", angle },
      });
    };
    const start = async () => {
      await until(async () => (await state(p))?.phase === "ready" || null, 60000, "the app's Home");
      await p.eval(`document.querySelector(${JSON.stringify(`button[aria-label="Start ${phone.name}"]`)}).click()`);
      await until(
        async () => {
          const s = await state(p);
          return (s.phone?.open && s.phone.state === "running") || null;
        },
        20000,
        "the phone running",
      );
      if (!phone.opens) return;
      await p.eval(`document.querySelector('[data-pose-switch="open"]')?.click()`);
      await until(async () => (await state(p)).phone.pose === "open" || null, 5000, "the phone open");
    };
    /** A row of the View menu, by a script with a press's leave (the browser's full screen asks for one): this is about
     *  the bar, not the way to its menu. */
    const view = async (row) => {
      await p.eval(`document.querySelector("[data-stage-view]").click()`);
      const item = `[data-view-sheet] :is([data-item="${row}"], [data-sheet-row="${row}"] [role="switch"])`;
      await until(() => p.eval(`document.querySelector('${item}') !== null || null`), 5000, `View's ${row}`);
      await p.send("Runtime.evaluate", { expression: `document.querySelector('${item}').click()`, userGesture: true });
      await escape();
    };
    const escape = async () => {
      if (await p.eval(`document.querySelector('[role="dialog"]') === null`)) return;
      const key = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
      await p.key(key, true);
      await p.key(key, false);
      await until(() => p.eval(`document.querySelector('[role="dialog"]') === null || null`), 5000, "the menu closed");
    };
    /** What `read` finds in the page once it finds the same twice, `what` in words. */
    const still = async (read, what) => {
      let was = "";
      return until(
        async () => {
          await sleep(120);
          const now = await p.eval(read);
          const same = JSON.stringify(now) === was;
          was = JSON.stringify(now);
          return same && now !== null ? now : null;
        },
        6000,
        `${what} still`,
      );
    };
    /** The bar once it stands still. */
    const settled = () => still(READ, "the bar");
    /** What is wrong with the bar as it was read, `due` to be there or away. */
    const wrong = (now, due) => {
      if (now.corner.length !== 1) return `${String(now.corner.length)} controls in the corner`;
      if (now.seen !== (due ? now.items : 0)) return `${String(now.seen)} of ${String(now.items)} items to press`;
      if (now.covered.length > 0) return `under the ${due ? "bar" : "arrow"}: ${now.covered.join(" ")}`;
      if (due && Math.abs(now.short) > 0.5) return `${String(now.short)} px shorter than its edge`;
      if (now.full && now.past !== now.round) return `${now.past} past the page, ${now.round} round the stage`;
      if (held === "upright") return null;
      const [left, right, under] = now.stage;
      const [notch, foot] = held === "left" ? [left, right] : [right, left];
      if (under < 21) return `the stage ends ${String(under)} px above the page's foot`;
      if (notch !== 59) return `the stage begins ${String(notch)} px beside the notch's edge`;
      return now.full && !due && foot !== 12 ? `the stage ends ${String(foot)} px before the other edge` : null;
    };
    /** How large the browser draws the page, and the point of it at the glass's top left. */
    const ZOOM = `(() => {
      const v = window.visualViewport;
      return [v.scale, v.offsetLeft, v.offsetTop].map((n) => Math.round(n * 100) / 100);
    })()`;
    /** The View sheet's box, whole in the window and not moving. */
    const SHEET = `(() => {
      const e = document.querySelector("[data-view-sheet]");
      const moves = document.getAnimations().some((a) => a.playState === "running" && a.effect?.target?.contains(e));
      const r = e.getBoundingClientRect();
      return moves || r.bottom > innerHeight + 1 ? null : [r.left, r.top, r.width, r.height].map(Math.round);
    })()`;
    /** Two fingers on what `selector` finds, drawn apart or together; how the browser draws the page (`ZOOM`) once that
     *  stands still. A zoomed page is brought to where it shows that first, as a person pans to it. */
    const pinch = async (selector, apart) => {
      const on = JSON.stringify(selector);
      await p.eval(`document.querySelector(${on}).scrollIntoView({ block: "nearest", inline: "nearest" })`);
      await still(ZOOM, "the browser's zoom");
      const [x, y, w] = await p.eval(`(() => {
        const r = document.querySelector(${on}).getBoundingClientRect();
        const v = window.visualViewport;
        // where a zoomed page has it on the glass
        const [l, r2] = [Math.max(r.left, v.offsetLeft), Math.min(r.right, v.offsetLeft + v.width)];
        const [t, b] = [Math.max(r.top, v.offsetTop), Math.min(r.bottom, v.offsetTop + v.height)];
        return [(l + r2) / 2 - v.offsetLeft, (t + b) / 2 - v.offsetTop, r2 - l].map((n) => n * v.scale);
      })()`);
      const [near, far] = [w * 0.12, w * 0.4];
      const under = await p.eval(`(() => {
        const v = window.visualViewport;
        return [${x - (apart ? near : far)}, ${x + (apart ? near : far)}]
          .map((x) => document.elementFromPoint(x / v.scale + v.offsetLeft, ${y} / v.scale + v.offsetTop))
          .filter((e) => !e?.closest(${on}))
          .map((e) => e?.outerHTML.slice(0, 120) ?? "nothing");
      })()`);
      if (under.length > 0) bad.push({ at: `${id}: two fingers`, selector, zoom: await p.eval(ZOOM), under });
      const at = (d) => [
        { x: x - d, y, id: 0 },
        { x: x + d, y, id: 1 },
      ];
      const [from, to] = apart ? [near, far] : [far, near];
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: at(from) });
      for (let i = 1; i <= 12; i++) {
        await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: at(from + ((to - from) * i) / 12) });
        await sleep(20);
      }
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      return still(ZOOM, "the browser's zoom");
    };
    const pinches = async () => {
      const bar = "footer[data-status-line]";
      const onBar = await pinch(bar, true);
      await p.eval(`document.querySelector("[data-stage-view]").click()`);
      await until(() => p.eval(`document.querySelector("[data-view-sheet]") !== null || null`), 5000, "the View sheet");
      // the browser zooms in on the place under the fingers: of a sheet still on its way, another than the sheet's
      await still(SHEET, "the View sheet");
      const onSheet = await pinch("[data-view-sheet]", true);
      await escape();
      const back = [];
      while (back.length < 4 && (back.at(-1) ?? onSheet)[0] > 1) back.push(await pinch(bar, false));
      const ok = onBar[0] === 1 && onSheet[0] > 1.2 && back.at(-1)?.[0] === 1;
      if (!ok) bad.push({ at: `${id}: two fingers`, onBar, onSheet, back });
    };
    const shot = async () => {
      if (shots === null) return;
      try {
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(shots, `bars-${id}-${String(bad.length)}.png`), Buffer.from(data, "base64"));
      } catch (e) {
        bad.at(-1).shot = String(e.message ?? e);
      }
    };
    const STEPS = {
      press: async () => tap((await settled()).corner[0].at),
      upright: () => hold("upright"),
      left: () => hold("left"),
      right: () => hold("right"),
      "full screen": () => view("immersive"),
      wait: () => sleep(5000),
      menu: async () => {
        await p.eval(`document.querySelector("[data-menu-toggle]").click()`);
        await sleep(400);
        await escape();
      },
      reload: async () => {
        await p.eval("window.__before = true");
        await p.reload();
        // asked while it goes, the old page answers with an error
        const again = () => p.eval("window.__before === undefined || null").catch(() => null);
        await until(again, 20000, "the page again");
        await start();
      },
      ...(phone.lies && { "turned round": () => view("turn-round") }),
    };
    const names = Object.keys(STEPS);
    let [before, taken] = ["the start", 0];
    try {
      await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await hold("upright");
      await start();
      await pinches();
      for (const n of everyPair(names.length)) {
        const step = names[n];
        const label = `${id}: ${step} after ${before}`;
        before = step;
        taken++;
        await STEPS[step]();
        const was = await settled();
        const there = was.seen > 0;
        if (was.corner.length !== 1) {
          bad.push({ at: label, why: wrong(was, there), now: was });
          await shot();
          continue;
        }
        for (const [due, press] of [
          [there, false],
          [!there, true],
          [there, true],
        ]) {
          if (press) await tap((await settled()).corner[0]?.at ?? [0, 0]);
          const now = await settled();
          const why =
            wrong(now, due) ??
            (due === there && now.phone !== was.phone ? `the phone moved from ${was.phone} to ${now.phone}` : null) ??
            (now.corner[0].at.some((v, i) => Math.abs(v - was.corner[0].at[i]) > 40)
              ? "the corner's control moved"
              : null);
          if (now.seen === 0) (tabs[`${held}, ${now.turned}`] ??= new Set()).add(now.tab);
          if (why === null) continue;
          bad.push({ at: label, press, due, why, now });
          await shot();
          break;
        }
        if (bad.length > 12) break;
      }
      for (const [how, are] of Object.entries(tabs))
        if (are.size !== 1) bad.push({ at: `${id}: the tab of a bar away, ${how}`, tabs: [...are] });
      if (errors.length > 0) bad.push({ at: id, errors });
    } catch (e) {
      bad.push({ at: `${id}: ${before}`, why: String(e.message ?? e) });
      await shot();
    } finally {
      await b.close();
    }
    steps[id] = taken;
  }
  return { ok: bad.length === 0, steps, bad };
}

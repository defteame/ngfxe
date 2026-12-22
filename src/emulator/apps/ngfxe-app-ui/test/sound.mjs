// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `sound-return` scene: the page's sound back after it returns from the background, WebKit's interruptions
// played on the page's real audio context, and a sound kept whole played while the phone plays its own. e2e.mjs's
// helpers are given to `soundScenes`.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  click,
  clickSettled,
  guestMs,
  guestWait,
  menuAway,
  menuSection,
  settledCentre,
  state,
  takesSettingsNote,
} from "./drive.mjs";

/** How long the WebKit stand-in's `interrupted-still` lets a resumed clock run before standing it still, ms [S]: a
 *  moment, a few render quanta. The clock the page reads can still move once after that, as its audio device takes its
 *  sound (50 ms at once on a virtual output [D]). */
const MOVES_MS = 50;

/** The scenes, over e2e.mjs's helpers: its page (`page`), waits and readings, the sound tap's script, the run's options
 *  and the app's address. */
export function soundScenes({ page, stillScreen, soundItem, fingerTap, toStation, audible, SOUND_TAP, opt, url }) {
  /** WebKit's interruptions of a page's sound (Safari and every iOS browser) played on the page's real AudioContexts
   *  (`page`'s `preload`). When the page is hidden, the newest context goes as `window.__webkit.next` says, the real
   *  one suspended under it:
   *  - `suspended`: left suspended, as an interruption's end that does not resume it;
   *  - `interrupted`: so too after the return (WebKit bugs 276016, 273511); its resume waits for the person's
   *    activation, as WebKit's `resumeRendering` does;
   *  - `interrupted-still`: as `interrupted`, but the let-through resume runs its clock `MOVES_MS` and stands it still,
   *    reading `running`, then acts as `silent`;
   *  - `dead`: its resume never answered, even with the activation;
   *  - `silent`: `running` with its clock stopped (bugs 263627, 217606); suspend and resume do not mend it.
   *
   *  Contexts made afterwards are Chrome's own. `window.__webkit.applied` lists what was played. */
  const WEBKIT = `(() => {
    const Real = window.AudioContext;
    if (!Real) return;
    const shim = { next: null, applied: [] };
    window.__webkit = shim;
    const stateOf = Object.getOwnPropertyDescriptor(BaseAudioContext.prototype, "state").get;
    const made = [];
    window.AudioContext = function AudioContext(...args) {
      const ctx = new Real(...args);
      made.push(ctx);
      let mode = null;
      let fake = null;
      const waiting = [];
      const resume = Real.prototype.resume.bind(ctx);
      const suspend = Real.prototype.suspend.bind(ctx);
      Object.defineProperty(ctx, "state", { configurable: true, get: () => fake ?? stateOf.call(ctx) });
      const say = (s) => { fake = s; ctx.dispatchEvent(new Event("statechange")); };
      ctx.resume = () => {
        if (mode === "interrupted" || mode === "interrupted-still") {
          if (!navigator.userActivation.isActive) return new Promise((ok) => waiting.push(ok));
          const still = mode === "interrupted-still";
          mode = null;
          fake = null;
          return resume().then(() => {
            for (const ok of waiting.splice(0)) ok();
            if (still) setTimeout(() => { mode = "silent"; fake = "running"; void suspend(); }, ${MOVES_MS});
          });
        }
        if (mode === "dead") return new Promise(() => {});
        if (mode === "silent") { if (fake !== "running") say("running"); return Promise.resolve(); }
        return resume();
      };
      ctx.suspend = () => {
        if (mode === "silent") { say("suspended"); return Promise.resolve(); }
        return suspend();
      };
      ctx.__interrupt = (m) => {
        mode = m === "suspended" ? null : m;
        if (m === "silent") fake = "running";
        return suspend().then(() => {
          if (m === "interrupted" || m === "interrupted-still" || m === "dead") say("interrupted");
        });
      };
      return ctx;
    };
    window.AudioContext.prototype = Real.prototype;
    window.addEventListener("visibilitychange", () => {
      if (document.visibilityState !== "hidden" || shim.next === null) return;
      const ctx = made.filter((c) => stateOf.call(c) !== "closed").at(-1);
      if (!ctx) return;
      shim.applied.push(shim.next);
      void ctx.__interrupt(shim.next);
      shim.next = null;
    }, true);
  })();`;

  /** The clocks around each resume since `from` (the page's `performance.now()`), as the sound tap read them
   *  (`SOUND_TAP`'s `around`): each series' start (ms after `from`), its events (the person's taps and the resumes
   *  asked, ms after its start) and its readings as each context's `stretches`. */
  async function clocksAround(p, from) {
    const around = await p.eval(`window.__soundTap.around.filter((s) => s.at >= ${from})`);
    return around.map((s) => ({ at: Math.round(s.at - from), events: s.events, clocks: stretches(s.readings) }));
  }

  /** A series' readings ([ms, context, state, clock]) as each context's stretches in the order they began: [context,
   *  state, `moving` or `still`, first and last reading's ms, first and last clock (seconds, to the microsecond),
   *  readings]. A reading moves where its clock differs from the context's previous one, so a resumed clock that moved
   *  briefly and stood still reads as a short moving stretch and a long still one. */
  function stretches(readings) {
    const out = [];
    const open = new Map();
    for (const [ms, context, state, raw] of readings) {
      const clock = Math.round(raw * 1e6) / 1e6;
      const o = open.get(context);
      const how = o !== undefined && clock !== o.clock ? "moving" : "still";
      const s = o?.s;
      if (s && s[1] === state && (s[2] === how || s[7] === 1)) {
        s[2] = how;
        s[4] = ms;
        s[6] = clock;
        s[7]++;
        open.set(context, { clock, s });
      } else {
        const n = [context, state, how, ms, ms, clock, clock, 1];
        out.push(n);
        open.set(context, { clock, s: n });
      }
    }
    return out;
  }

  /** Where the browser's pages stand (reported when a page did not go hidden): each page's id (first eight) and its
   *  name in `names` (by target id), its opener (a popup's), url, whether attached, its own visibility and focus (read
   *  in it: which one is in front), and its window's id, state and bounds. */
  async function pagesNow(b, names = {}) {
    const { targetInfos } = await b.cdp.send("Target.getTargets");
    const rows = [];
    for (const t of targetInfos.filter((x) => x.type === "page")) {
      const row = {
        id: t.targetId.slice(0, 8),
        is: names[t.targetId] ?? null,
        opener: t.openerId ? (names[t.openerId] ?? t.openerId.slice(0, 8)) : null,
        url: t.url.slice(0, 60),
        attached: t.attached,
      };
      try {
        const { sessionId } = await b.cdp.send("Target.attachToTarget", { targetId: t.targetId, flatten: true });
        const r = await b.cdp.send(
          "Runtime.evaluate",
          { expression: "[document.visibilityState, document.hasFocus()]", returnByValue: true },
          sessionId,
        );
        [row.visibility, row.focus] = r.result?.value ?? [];
        await b.cdp.send("Target.detachFromTarget", { sessionId });
      } catch (e) {
        row.read = e.message;
      }
      try {
        const w = await b.cdp.send("Browser.getWindowForTarget", { targetId: t.targetId });
        row.window = [w.windowId, w.bounds.windowState, w.bounds.left, w.bounds.top, w.bounds.width, w.bounds.height];
      } catch (e) {
        row.window = e.message;
      }
      rows.push(row);
    }
    return rows;
  }

  /** The pages made in the browser since the scene began (`watchPages`): ms after, id (first eight), url, opener (a
   *  popup's: ours or another's); reported with a page that did not go hidden. */
  let pagesMade = [];

  /** Starts `pagesMade` for the browser `b` (our page `p` named as such in it). */
  async function watchPages(b, p) {
    const t0 = Date.now();
    pagesMade = [];
    b.cdp.on((m) => {
      if (m.method !== "Target.targetCreated" || m.params.targetInfo.type !== "page") return;
      const t = m.params.targetInfo;
      const opener = t.openerId ? (t.openerId === p.targetId ? "ours" : t.openerId.slice(0, 8)) : null;
      pagesMade.push([Date.now() - t0, t.targetId.slice(0, 8), t.url.slice(0, 60), opener]);
    });
    await b.cdp.send("Target.setDiscoverTargets", { discover: true });
  }

  /** The page hidden by another tab in front (a real `visibilitychange`) for `ms`, `frozen` meanwhile where asked (the
   *  DevTools' lifecycle state), then shown by closing that tab. Our page is brought to the front first so the tab
   *  opens in its window; a tab in another window fails at once. A page not hidden in time fails with its visibility
   *  and focus changes, when the tab answered, and where every page stands (`pagesNow`, `pagesMade`). */
  async function away(b, p, ms, frozen = false) {
    await b.cdp.send("Target.activateTarget", { targetId: p.targetId });
    const t0 = Date.now();
    const other = await b.cdp.send("Target.createTarget", { url: "about:blank", background: false });
    const made = Date.now() - t0;
    const names = { [p.targetId]: "ours", [other.targetId]: "new" };
    const windowOf = async (id) => (await b.cdp.send("Browser.getWindowForTarget", { targetId: id })).windowId;
    if ((await windowOf(other.targetId)) !== (await windowOf(p.targetId))) {
      const pages = await pagesNow(b, names).catch((x) => x.message);
      throw new Error(
        `the new tab came in another window than our page's: our page stays in front of its own (the pages: ` +
          `${JSON.stringify(pages)}; the pages made since the scene began [ms, id, url, opener]: ${JSON.stringify(pagesMade)})`,
      );
    }
    const went = [];
    await until(
      async () => {
        const [v, focus] = await p.eval("[document.visibilityState, document.hasFocus()]");
        const last = went.at(-1);
        if (!last || last[1] !== v || last[2] !== focus) went.push([Date.now() - t0, v, focus]);
        return v === "hidden" ? true : null;
      },
      10000,
      "the page hidden",
    ).catch(async (e) => {
      const pages = await pagesNow(b, names).catch((x) => x.message);
      throw new Error(
        `${e.message} (the new tab answered after ${made} ms; ours ` +
          `[ms, visibility, focus]: ${JSON.stringify(went)}; the pages: ${JSON.stringify(pages)}; the pages made since the ` +
          `scene began [ms, id, url, opener]: ${JSON.stringify(pagesMade)})`,
      );
    });
    if (frozen) await p.send("Page.setWebLifecycleState", { state: "frozen" });
    await sleep(ms);
    if (frozen) await p.send("Page.setWebLifecycleState", { state: "active" });
    await b.cdp.send("Target.closeTarget", { targetId: other.targetId });
    await until(
      async () => ((await p.eval("document.visibilityState")) === "visible" ? true : null),
      10000,
      "the page shown",
    );
  }

  /** What the page's newest context played since `from`: how many of its windows ran (`running`) and were heard; its
   *  clock now and a second later (advancing); how many contexts the page made. */
  async function newestHeard(p, from) {
    const clock0 = await p.eval(`window.__soundTap.contexts.at(-1)?.currentTime ?? null`);
    await sleep(1000);
    return p.eval(`(() => {
      const tap = window.__soundTap;
      const at = tap.contexts.length - 1;
      const w = tap.windows.filter((x) => x[0] >= ${from} && x[4] === at && x[5] === "sink");
      const ran = w.filter((x) => x[1] === "running");
      return { contexts: tap.contexts.length, state: tap.contexts[at]?.state ?? null, windows: w.length,
        running: ran.length, loud: ran.filter((x) => x[2] > 0.01).length,
        rms_max: Math.max(0, ...ran.map((x) => x[2])),
        clock: [${clock0}, tap.contexts[at]?.currentTime ?? null] };
    })()`);
  }

  /** The newest context plays on: all its windows ran, and its clock moved on. */
  function playsOn(m) {
    const [a, b] = m.clock;
    return m.windows > 0 && m.running === m.windows && a !== null && b !== null && b - a > 0.5;
  }

  /** Heard again: most of the newest context's windows ran and were loud, and its clock moved on. */
  function heardAgain(m) {
    const [a, b] = m.clock;
    return m.windows > 0 && m.loud * 2 > m.windows && m.rms_max > 0.01 && a !== null && b !== null && b - a > 0.5;
  }

  /** The station after a return: about five seconds of the newest context, with the phone's time they began at
   *  (`phone_ms`); measured once more only where the context plays on and was quiet. The station's tune follows the
   *  phone's time alone, 136.6 s long, its last five near silence: a measurement that begins 130 to 134 s into it hears
   *  less than half its windows on a page that plays it [D: the tune's own loudness, which the scene's quiet returns
   *  follow], and one that begins five seconds later most of them. */
  async function stationAgain(p) {
    const tries = [];
    for (;;) {
      const from = await p.eval("performance.now()");
      const phone_ms = await guestMs(p);
      await guestWait(p, phone_ms, 4000);
      const m = { phone_ms: Math.round(phone_ms), ...(await newestHeard(p, from)) };
      tries.push(m);
      if (tries.length === 2 || heardAgain(m) || !playsOn(m)) return tries;
    }
  }

  /** How loud the station was at each measurement of a return (`stationAgain`), in words: a second one never hides the
   *  first. */
  const loudness = (tries) =>
    tries.map(
      (m, i) =>
        `${i === 0 ? "first" : "again"}: ${m.loud} of ${m.windows} windows loud, the loudest ${m.rms_max.toFixed(3)}, ` +
        `the phone at ${(m.phone_ms / 1000).toFixed(1)} s`,
    );

  /** A return's new contexts (`replaced`, the sound tap's count) as intended, `why` being the page's reason for its
   *  latest replacement (`replacedFor` in `src/app/audio.ts`): one on the tap for `dead` (resume never answered) and
   *  `silent` (running, clock stopped); one for `interrupted-still`, for `resume-still` (resumed by the tap, then its
   *  clock standing still); none for `interrupted`, or one where the browser's own resume left its clock still, for
   *  that reason only; none for a return with no tap. */
  function replacedAsMeant(how, replaced, why) {
    if (how === "dead" || how === "silent") return replaced === 1;
    if (how === "interrupted-still") return replaced === 1 && why === "resume-still";
    if (how === "interrupted") return replaced === 0 || (replaced === 1 && why === "resume-still");
    return replaced === 0;
  }

  /** A sound kept whole played from Phone › Captured sounds (on a phone's window, the same list in the sheet's Status)
   *  while the phone plays its own: the line playing, its button Stop, the phone's output lowered
   *  (`window.__ngfxe.state().sound.out`), the sound heard, and at its end Play again and the output raised;
   *  `keep(name)` keeps a picture meanwhile. Also measured: the loudest of the phone's own sound before and of the kept
   *  sound. */
  async function playKept(p, keep = async () => {}) {
    // the desktop's menu bar's Phone › Captured sounds (a dialog); on a phone's window the menu sheet's Status (also a
    // dialog, the list in it)
    const bar = await p.eval(`!!document.querySelector('[role="menubar"]')`);
    if (bar) {
      await click(p, '[role="menuitem"]', "Phone");
      await click(p, '[role="menuitem"]', "Captured sounds");
    } else {
      await menuSection(p, "status");
    }
    const name = await until(
      () => p.eval(`document.querySelector('[role="dialog"] [data-sound-take]')?.dataset.soundTake ?? null`),
      60000,
      "a sound kept whole in the list",
    );
    const seconds = (await state(p)).sounds.find((x) => x.name === name)?.seconds ?? 0;
    const before = await p.eval("performance.now()");
    await sleep(1000);
    const loudest = (from, to, kind) =>
      p.eval(`(() => {
        const w = window.__soundTap.windows.filter((x) => x[0] >= ${from} && x[0] <= ${to} && x[5] === "${kind}");
        return { windows: w.length, loud: w.filter((x) => x[2] > 0.01).length,
          rms: Math.max(0, ...w.map((x) => x[2])), peak: Math.max(0, ...w.map((x) => x[3])) };
      })()`);
    const phone = await loudest(before, await p.eval("performance.now()"), "sink");
    const at = await settledCentre(p, `[role="dialog"] [data-sound-take="${name}"] button[aria-label^="Play "]`);
    const t0 = await p.eval("performance.now()");
    await p.click(at.x, at.y);
    const playing = await until(
      () => p.eval(`!!document.querySelector('[role="dialog"] [data-sound-take="${name}"][data-playing]') || null`),
      5000,
      "its line playing",
    ).catch(() => false);
    await sleep(Math.min(1500, seconds * 500));
    const during = await p.eval("window.__ngfxe.state().sound");
    const stop = await p.eval(`!!document.querySelector('[role="dialog"] button[aria-label="Stop"]')`);
    const said = await p.eval(
      `document.querySelector('[role="dialog"] [data-playing] [data-played]')?.textContent ?? null`,
    );
    await keep("kept-playing");
    await until(
      () => p.eval(`!document.querySelector('[role="dialog"] [data-playing]') || null`),
      (seconds + 6) * 1000,
      "the sound's end",
    );
    const t1 = await p.eval("performance.now()");
    await sleep(300);
    const after = await p.eval("window.__ngfxe.state().sound");
    const again = await p.eval(
      `!!document.querySelector('[role="dialog"] [data-sound-take="${name}"] button[aria-label^="Play "]')`,
    );
    const heardKept = await loudest(t0, t1, "kept");
    if (bar) await clickSettled(p, '[role="dialog"] [data-slot="dialog-close"]', "Close");
    else await menuAway(p);
    const played = (t1 - t0) / 1000;
    return {
      ok:
        !!playing &&
        stop &&
        during.playing === true &&
        during.out !== null &&
        during.out < 0.05 &&
        heardKept.loud > 0 &&
        after.playing === false &&
        after.out > 0.95 &&
        again &&
        played >= seconds - 0.5 &&
        played <= seconds + 3,
      name,
      seconds,
      played,
      said,
      during,
      after,
      phone,
      heard: heardKept,
      mixed_peak: phone.peak + heardKept.peak,
    };
  }

  /** The sound back after the page returns from the background (--good ID: the 6220's pre-built image; `--finger on`:
   *  the taps are a finger's): Try it's phone playing its radio station (`toStation`), then the page hidden and shown
   *  six times, the station heard after each return: `frozen` (no tap needed, the same context), `suspended` (resumed
   *  at the return), `interrupted` (held until the next tap resumes it), `interrupted-still` and `dead` (the tap
   *  replaces the context: `replacedAsMeant`), and `silent` (held once its clock is seen still; the tap replaces it).
   *  Each return is heard at the page's output and the sound item reads "on"; its line keeps the clocks around its taps
   *  and resumes (`clocksAround`). */
  async function test_sound_return() {
    const good = opt("--good");
    if (!good) throw new Error("the sound-return test needs --good ID (the 6220's ready-made image)");
    const finger = opt("--finger", "off") === "on";
    // --shots DIR: the page as each return left it, held and let through (`sound-return-<mouse|finger>-<how>-…png`)
    const shots = opt("--shots");
    if (shots) mkdirSync(shots, { recursive: true });
    const keep = async (name) => {
      if (!shots) return;
      const { data } = await p.send("Page.captureScreenshot", { format: "png" });
      writeFileSync(
        join(shots, `sound-return-${finger ? "finger" : "mouse"}-${name}.png`),
        Buffer.from(data, "base64"),
      );
    };
    const { b, p, errors } = await page({ dsp: null, preload: SOUND_TAP + WEBKIT });
    try {
      await watchPages(b, p);
      if (finger) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
      await p.send("Page.navigate", { url: new URL("try/6220", url).href });
      await until(
        async () => {
          const s = await state(p);
          return s?.phone.open && s.tryIt === null && s.phone.state === "running" && s.phone.steps > 0 ? s : null;
        },
        300000,
        "Try it's phone running",
      );
      const first = await stillScreen(p, 3000, 300000);
      const road = await toStation(p, "RH-20", { idle: first, note: takesSettingsNote("RH-20") }, finger);
      /** A tap that only gives the page the person's activation: View, on every shell's bar for a finger and a mouse
       *  alike; its menu (or sheet) opened by the tap and closed by Escape, a key that gives no activation itself. The
       *  phone's sound waits for the tap, never for the key. */
      const layers = `document.querySelectorAll('[role="menu"], [role="dialog"]').length`;
      const touch = async () => {
        const before = await p.eval(layers);
        const at = await settledCentre(p, "[data-stage-view]");
        if (finger) await fingerTap(p, at.x, at.y);
        else await p.click(at.x, at.y);
        await until(async () => ((await p.eval(layers)) > before ? true : null), 5000, "View opened by the tap");
        const esc = { code: "Escape", key: "Escape", windowsVirtualKeyCode: 27 };
        await p.send("Input.dispatchKeyEvent", { type: "keyDown", ...esc });
        await p.send("Input.dispatchKeyEvent", { type: "keyUp", ...esc });
        await until(async () => ((await p.eval(layers)) <= before ? true : null), 5000, "View closed again");
      };
      const sign = async (want, ms) =>
        until(
          async () => ((await soundItem(p))?.out === want ? true : null),
          ms,
          `the status bar's sound ${want}`,
        ).catch(() => false);
      const returns = [];
      for (const how of ["frozen", "suspended", "interrupted", "interrupted-still", "dead", "silent"]) {
        const began = await p.eval("performance.now()");
        const before = await p.eval("window.__soundTap.contexts.length");
        await p.eval(`window.__webkit.next = ${how === "frozen" ? "null" : JSON.stringify(how)}`);
        // longer than a tap's activation lasts (five seconds): the return has none
        await away(b, p, 6000, how === "frozen");
        const tapped = !["frozen", "suspended"].includes(how);
        let held = null;
        if (tapped) {
          held = { sign: await sign("held", 8000), sound: await p.eval("window.__ngfxe.state().sound") };
          await keep(`${how}-held`);
          await touch();
        }
        const on = await sign("on", 8000);
        await keep(`${how}-on`);
        const tries = await stationAgain(p);
        const m = tries.at(-1);
        const replaced = m.contexts - before;
        const sound = await p.eval("window.__ngfxe.state().sound");
        const ok =
          heardAgain(m) &&
          on === true &&
          (held === null || held.sign === true) &&
          replacedAsMeant(how, replaced, sound?.replacedFor ?? null);
        const around = await clocksAround(p, began);
        returns.push({ how, ok, loudness: loudness(tries), held, on, replaced, heard: tries, sound, around });
      }
      const applied = await p.eval("window.__webkit.applied");
      // a sound kept whole (the start-up tune: the page's DSP is the phone's own code) played while the station plays
      const kept = await playKept(p, keep);
      return {
        ok:
          road.plugged &&
          road.searched &&
          audible(road.music) &&
          returns.every((r) => r.ok) &&
          applied.join() === "suspended,interrupted,interrupted-still,dead,silent" &&
          kept.ok &&
          errors.length === 0,
        finger,
        clock: road.music.clock,
        station: road.music,
        returns,
        applied,
        kept,
        errors,
      };
    } finally {
      await b.close();
    }
  }

  return { test_sound_return };
}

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

/** The station's tune, which goes by the phone's time alone: its length, and where it is itself quieter than the sound
 *  tap's bar for longer than a window or two (ms into it) [D: the tune's own loudness, set to the level the page plays
 *  it at]. */
const TUNE_MS = 136_620;
const TUNE_QUIET = [
  [19_500, 20_100],
  [41_500, 42_200],
  [85_600, 86_300],
  [132_400, TUNE_MS],
];
/** The presses of the volume key up that bring the radio of the 6220 and the 6610i to that level: it starts 12 dB below
 *  its file. */
export const STATION_LOUDER = 4;
/** The furthest the tune is heard behind the phone, ms: the longest queue offered. */
const BEHIND_MS = 2000;
/** How long the tap may hear nothing where the tune is loud, ms: the ring filled again to its target, and the tap's own
 *  windows, a tenth of a second each. */
const HOLE_MS = 400;
/** The most sound a ring at its target holds, ms: it is trimmed past twice the target (50 ms). */
const IN_STEP_MS = 100;
/** The phone's time from a return's beginning to the end of its measurement, ms, and how far into the tune the sound is
 *  past the queue's wait at its start. */
const RETURN_MS = 14_000;
const TUNE_ON_MS = 4_000;
/** The gaps the core reports that the scene reads (`AudioGap`'s kinds): the driver's model of the ring ran dry, or
 *  trimmed a burst; the page's output let a sound wait for its queue. */
const MODEL_RAN_DRY = 11;
const MODEL_TRIM = 12;
const QUEUE_WAIT = 13;
/** How long the machine has kept up once an output put in place of another goes on at once, ms (`DRAIN_CALM_US`), and
 *  the time a report may be old. */
const KEPT_UP_MS = 10_000;
const REPORT_MS = 500;
/** The part of its length that a queue the sound holds is short of or over once the machine did not keep up: a little
 *  less than the driver's quarter (`STEADY_BAND_PCT`), for a row tells the fill at its end, not at its lowest. */
const OUT_OF_BAND = 0.2;
/** The driver's rows (`TraceRow`, a tenth of a second each) as the core's reports bring them, `window.__rows`: each
 *  row's end, the sound handed out in it, what the page's output held as it said last, and how far the machine was behind
 *  at most in the row and at its end, ms. A report holds three seconds of them, and a page in the background still looks
 *  once a second. */
const ROWS = `(() => {
  const rows = (window.__rows = []);
  setInterval(() => {
    for (const r of window.__ngfxe?.state?.()?.core?.stats?.rows ?? [])
      if (!(r.t / 1000 <= rows.at(-1)?.[0])) rows.push([r.t, r.pcm * 62.5, r.fill * 62.5, r.late_max, r.lag].map((us) => us / 1000));
  }, 250);
})();`;

/** Whether a queue of `ms` was out of its band in the ten seconds before `at`, going by the driver's `rows`: the sound
 *  handed out less the time gone by, against its middle value. The driver reports no gap then, for none is heard. */
export function outOfBand(rows, at, ms) {
  const near = rows.filter(([t]) => t >= at - KEPT_UP_MS - REPORT_MS && t <= at);
  let fill = 0;
  const fills = near.slice(1).map(([t, sound], i) => (fill += sound - (t - near[i][0])));
  const usual = fills.toSorted((a, b) => a - b)[fills.length >> 1];
  return fills.some((f) => Math.abs(f - usual) >= ms * OUT_OF_BAND);
}

/** What the driver said of the sound in the ten seconds before a wait at `at`, for the record: its gaps, each with its
 *  kind, and from its `rows` how far what was queued went under and over its middle value at their ends, how far under at
 *  most within one, the longest row, the least and the most the page's output held, and how far the machine was behind at
 *  most, ms.
 *
 *  `outOfBand` can't see a stop that begins and ends within one row: the sound made up in it hides it. The driver lets
 *  the sound queue then too, so a wait that isn't due by the rows, with `within` far under `under`, had that reason. */
export function beforeWait(rows, gaps, at) {
  const since = at - KEPT_UP_MS - REPORT_MS;
  const near = rows.filter(([t]) => t >= since && t <= at);
  const told = gaps
    .filter(([t, ms]) => t + ms >= since && t <= at + REPORT_MS)
    .map(([t, ms, kind]) => [t - at, ms, kind].map(Math.round));
  if (near.length < 2) return { rows: near.length, gaps: told };
  let fill = 0;
  const [ends, lows, lengths] = [[], [], []];
  for (const [i, [t, sound]] of near.slice(1).entries()) {
    lengths.push(t - near[i][0]);
    lows.push(fill - lengths.at(-1));
    fill += sound - lengths.at(-1);
    ends.push(fill);
  }
  const usual = ends.toSorted((a, b) => a - b)[ends.length >> 1];
  const of = (n) => near.map((row) => row[n] ?? 0);
  return {
    rows: near.length,
    gaps: told,
    under: Math.round(Math.min(...ends) - usual),
    over: Math.round(Math.max(...ends) - usual),
    within: Math.round(Math.min(...lows) - usual),
    longest: Math.round(Math.max(...lengths)),
    held: [Math.min(...of(2)), Math.max(...of(2))].map(Math.round),
    behind: Math.round(Math.max(...of(3), ...of(4))),
  };
}

/** The scenes, over e2e.mjs's helpers: its page (`page`), waits and readings, the sound tap's script, the run's options
 *  and the app's address. */
export function soundScenes({ page, stillScreen, soundGoes, fingerTap, toStation, audible, SOUND_TAP, opt, url }) {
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

  /** Whether the station's tune is loud throughout what may be heard at the phone's time `ms`: up to `BEHIND_MS` behind
   *  it. */
  function tuneLoud(ms) {
    const at = ms % TUNE_MS;
    // the tune's end is quiet too, so what is heard behind its start is not
    return at >= BEHIND_MS && TUNE_QUIET.every(([from, to]) => at + 200 < from || at - BEHIND_MS > to);
  }

  /** The sound's gaps as the core reported them last ([start, length, kind], ms of the core's clock). */
  async function gapsNow(p) {
    return ((await state(p))?.core?.stats?.gaps ?? []).map((g) => [g.t / 1000, g.len / 1000, g.kind]);
  }

  /** The sound the page's output holds, ms, as its worklet said last: how far behind the phone a listener hears it. */
  async function heldNow(p) {
    const audio = (await state(p))?.core?.stats?.driver?.audio;
    return audio ? Math.round(audio.fill / 16) : null;
  }

  /** What the page's newest context played since `from`, the phone at `phone` ms then: how many of its windows ran
   *  (`running`) and were heard (`loud`); of those in which the station's tune is loud (`due`), how many were heard and
   *  the longest time none was (`hole_ms`, from the context's first window on); its clock now and a second later
   *  (advancing); how many contexts the page made. */
  async function newestHeard(p, from, phone) {
    const clock0 = await p.eval(`window.__soundTap.contexts.at(-1)?.currentTime ?? null`);
    await sleep(1000);
    const [m, w, to] = await p.eval(`(() => {
      const tap = window.__soundTap;
      const at = tap.contexts.length - 1;
      const w = tap.windows.filter((x) => x[0] >= ${from} && x[4] === at && x[5] === "sink");
      const ran = w.filter((x) => x[1] === "running");
      return [{ contexts: tap.contexts.length, state: tap.contexts[at]?.state ?? null, windows: w.length,
        running: ran.length, loud: ran.filter((x) => x[2] > 0.01).length,
        rms_max: Math.max(0, ...ran.map((x) => x[2])),
        clock: [${clock0}, tap.contexts[at]?.currentTime ?? null] },
        w.map((x) => [x[0] - ${from}, x[1] === "running" && x[2] > 0.01]), performance.now() - ${from}];
    })()`);
    // the phone's time at each window, its pace even over the few seconds
    const pace = ((await guestMs(p)) - phone) / to;
    let due = 0;
    let heard = 0;
    let hole_ms = 0;
    let quiet = null;
    let last = null;
    for (const [ms, loud] of w) {
      if (!tuneLoud(phone + ms * pace)) {
        quiet = null;
        continue;
      }
      due++;
      if (loud) {
        heard++;
        quiet = null;
      } else {
        quiet ??= last ?? ms;
        hole_ms = Math.max(hole_ms, Math.round(ms - quiet));
      }
      last = ms;
    }
    return { ...m, due, heard, hole_ms };
  }

  /** The newest context plays on: all its windows ran, and its clock moved on. */
  function playsOn(m) {
    const [a, b] = m.clock;
    return m.windows > 0 && m.running === m.windows && a !== null && b !== null && b - a > 0.5;
  }

  /** The tune was loud long enough to judge by: a second and a half of windows. */
  const judged = (m) => m.due >= 15;

  /** Heard again: the newest context's clock moved on, and the tap heard the tune wherever it is loud, but for
   *  `HOLE_MS` and, where the sound had to wait for its queue, that wait (`queued_ms`). */
  function heardAgain(m) {
    const [a, b] = m.clock;
    return (
      judged(m) && m.hole_ms <= HOLE_MS + m.queued_ms && m.rms_max > 0.01 && a !== null && b !== null && b - a > 0.5
    );
  }

  /** No further behind the phone than before the return (`before`, `heldNow`), but where the sound had to wait for its
   *  queue. */
  const noFurtherBehind = (m, before) =>
    m.queued_ms > 0 || (m.held_ms !== null && m.held_ms <= Math.max(before ?? 0, 0) + IN_STEP_MS);

  /** Where the tune's quiet end would come into a return's measurement: until the tune is on again. */
  async function tuneAhead(p) {
    const now = await guestMs(p);
    const at = now % TUNE_MS;
    if (at + RETURN_MS > TUNE_QUIET.at(-1)[0]) await guestWait(p, now, TUNE_MS - at + TUNE_ON_MS);
  }

  /** The station after a return, `gaps` being those reported before it: about five seconds of the newest context, with
   *  the phone's time they began at (`phone_ms`) and the sound held at their end (`held_ms`); measured once more only
   *  where the context plays on and the tune was too quiet to judge by. `queued_ms`: how long the sound waited for its
   *  queue since; `due_wait`: whether it had to, the driver's model of the ring having run dry or trimmed a burst in
   *  the ten seconds before, or the queue it held having been out of its band (`outOfBand`); `null`: no wait.
   *  `before_wait`: what the driver said before each wait (`beforeWait`). */
  async function stationAgain(p, gaps) {
    const seen = Math.max(0, ...gaps.map(([t]) => t));
    const tries = [];
    for (;;) {
      const from = await p.eval("performance.now()");
      const phone_ms = await guestMs(p);
      await guestWait(p, phone_ms, 4000);
      const m = { phone_ms: Math.round(phone_ms), ...(await newestHeard(p, from, phone_ms)) };
      m.held_ms = await heldNow(p);
      const now = await gapsNow(p);
      const waits = now.filter(([t, , kind]) => kind === QUEUE_WAIT && t > seen);
      const rows = await p.eval("window.__rows");
      m.queued_ms = Math.round(Math.max(0, ...waits.map(([, ms]) => ms)));
      m.due_wait =
        waits.length === 0
          ? null
          : waits.every(
              ([at, queue]) =>
                outOfBand(rows, at, queue) ||
                now.some(
                  ([t, ms, kind]) =>
                    (kind === MODEL_RAN_DRY || kind === MODEL_TRIM) &&
                    t <= at + REPORT_MS &&
                    t + ms >= at - KEPT_UP_MS - REPORT_MS,
                ),
            );
      m.before_wait = waits.map(([at]) => beforeWait(rows, now, at));
      tries.push(m);
      if (tries.length === 2 || judged(m) || !playsOn(m)) return tries;
    }
  }

  /** What was heard of the station at each measurement of a return (`stationAgain`), in words: a second one never hides
   *  the first. */
  const loudness = (tries) =>
    tries.map(
      (m, i) =>
        `${i === 0 ? "first" : "again"}: ${m.heard} of the ${m.due} windows the tune is loud in, silent for ` +
        `${m.hole_ms} ms at most, ${m.queued_ms} ms of them its queue's, ${m.held_ms} ms behind, the loudest ` +
        `${m.rms_max.toFixed(3)}, the phone at ${(m.phone_ms / 1000).toFixed(1)} s`,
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
   *  and resumes (`clocksAround`). A new context goes on at once where the emulator kept up; its sound waits for the
   *  queue only where it did not (`due_wait`), and is else no further behind the phone than before the return
   *  (`noFurtherBehind`). A return that would meet the tune's quiet end, the last as a rule, comes after the tune began
   *  again (`tuneAhead`), so with the queue that its start waited for. */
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
    const { b, p, errors } = await page({ dsp: null, preload: SOUND_TAP + WEBKIT + ROWS });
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
      const idle = { idle: first, note: takesSettingsNote("RH-20") };
      const road = await toStation(p, "RH-20", idle, finger, STATION_LOUDER);
      /** A tap that only gives the page the person's activation: View, on every shell's bar for a finger and a mouse
       *  alike; its menu opened by the tap and closed by a second one, its sheet by one beside it. No key: one cuts what
       *  the sound's output holds, so a return after it would not show what a new output is given. */
      const layers = `document.querySelectorAll('[role="menu"], [role="dialog"]').length`;
      /** A point beside View's sheet or menu once it stands: above one at the page's foot, else on the wider side of one as tall
       *  as the page, which a page on its side has. */
      const beside = async () => {
        let last = null;
        return until(
          async () => {
            const at = await p.eval(`(() => {
              const r = document.querySelector('[data-view-sheet], [role="menu"]').getBoundingClientRect();
              if (r.top > 16) return { x: r.left + r.width / 2, y: r.top / 2 };
              return { x: r.left > innerWidth - r.right ? r.left / 2 : (r.right + innerWidth) / 2, y: r.top + r.height / 2 };
            })()`);
            const stands = last !== null && last.x === at.x && last.y === at.y;
            last = at;
            return stands ? at : null;
          },
          5000,
          "View to stand",
        );
      };
      const touch = async () => {
        const before = await p.eval(layers);
        const at = await settledCentre(p, "[data-stage-view]");
        const tap = (x, y) => (finger ? fingerTap(p, x, y) : p.click(x, y));
        await tap(at.x, at.y);
        await until(async () => ((await p.eval(layers)) > before ? true : null), 5000, "View opened by the tap");
        const off = finger ? await beside() : at;
        await tap(off.x, off.y);
        await until(async () => ((await p.eval(layers)) <= before ? true : null), 5000, "View closed again");
      };
      const sign = async (want, ms) =>
        until(async () => ((await soundGoes(p)) === want ? true : null), ms, `the phone's sound ${want}`).catch(
          () => false,
        );
      const returns = [];
      for (const how of ["frozen", "suspended", "interrupted", "interrupted-still", "dead", "silent"]) {
        await tuneAhead(p);
        const began = await p.eval("performance.now()");
        const before = await p.eval("window.__soundTap.contexts.length");
        const gaps = await gapsNow(p);
        const heldBefore = await heldNow(p);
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
        const tries = await stationAgain(p, gaps);
        const m = tries.at(-1);
        const replaced = m.contexts - before;
        const sound = await p.eval("window.__ngfxe.state().sound");
        const ok =
          heardAgain(m) &&
          noFurtherBehind(m, heldBefore) &&
          m.due_wait !== false &&
          on === true &&
          (held === null || held.sign === true) &&
          replacedAsMeant(how, replaced, sound?.replacedFor ?? null);
        const around = await clocksAround(p, began);
        returns.push({
          how,
          ok,
          loudness: loudness(tries),
          held_before_ms: heldBefore,
          held,
          on,
          replaced,
          heard: tries,
          sound,
          around,
        });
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

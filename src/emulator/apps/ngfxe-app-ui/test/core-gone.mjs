// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `core-gone` scene: a running phone's core is gone (its module panicked, or its worker ended with an error),
// the page says so, and the phone starts again in a core of its own, by *Start again* twice in a row and by *Back to
// Home* and its card's *Start*. Each time the phone is heard, this device's camera and microphone reach it as before,
// and its folder holds the newest state it had kept, byte for byte. A core that only its page counts as gone (`error`)
// goes on keeping states until the page ends it: what the folder holds is read once that core has let go of the phone's
// lock, with the next core held before its first line. The core is ended from the DevTools, in its worker; the app is
// the one that ships. The page, the die's phone and what the page heard are the harness's (`h`: e2e.mjs's `page`,
// `importDie`, `heard`, `livePill`, `FAKE_DEVICES` and `SOUND_TAP`).
import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  choose,
  clickSettled,
  configure,
  guestMs,
  guestWait,
  powerOn,
  pressPhone,
  saveConfig,
  state,
  untilMachine,
} from "./drive.mjs";
import { committedIn } from "./kept.mjs";

/** The core's own worker as the build names it: neither its maker's nor a second one's. */
const CORE = /\/worker(-(lle|tiku|wd2|upp-omap1))?-[\w-]{8}\.js/;

/** What ends a core, run in its worker. `panic`: a clock that fails once under the module's own code leaves its state
 *  borrowed, so the next call into it panics as a fault of its own does. `error`: an error nobody catches ends the
 *  worker's work. */
const ENDS = {
  panic: `(() => {
    self.addEventListener("error", (e) => e.preventDefault());
    const now = performance.now.bind(performance);
    Object.defineProperty(performance, "now", {
      configurable: true,
      value: () => {
        if (!/wasm/.test(new Error().stack)) return now();
        delete performance.now;
        throw new Error("core-gone: a clock that fails");
      },
    });
  })()`,
  error: `void setTimeout(() => { throw new Error("core-gone: an error nobody catches"); })`,
};

/** The page's console lines that `ENDS` make, and those of the module that panicked. */
const MADE = /core-gone: |panicked at |already (mutably )?borrowed|the core's worker stopped/;

/** Until when a phone starts, ms of its own time from the session's start: no key before. 23 s after its first power-on
 *  the 7610 is at its idle screen, or asks for the time where its flash image has none. A key it gets between its
 *  start-up application's first look at the keys and its first drawing (some 0.1 s, about 16 s on) ends the animation
 *  from inside that drawing; what comes next then fails ("App. closed", "Startup") and the phone goes on without a
 *  sound. That is the phone's own order of events. */
const STARTING_MS = 25000;

/** How long a core that the page ended may keep the phone's lock, ms. A start waits for the lock half as long, then
 *  says that the phone is open elsewhere. */
const GONE_MS = 60000;

/** Whether a core still has the phone of `folder`: it holds the phone's lock from before it opens the first of the
 *  phone's files to its own end. */
function locked(p, folder) {
  const name = JSON.stringify(`ngfxe-phone:${folder}`);
  return p.eval(`navigator.locks.query().then(({ held }) => held.some((l) => l.name === ${name}))`);
}

/** The SHA-256 of a phone's kept media beside its die (a 6230's NAND, a memory card), by file name. */
function besideDie(p, folder) {
  return p.eval(`(async () => {
    let d = await navigator.storage.getDirectory();
    for (const x of ${JSON.stringify(`ngfxe/${folder}/media`)}.split("/")) d = await d.getDirectoryHandle(x);
    const out = {};
    for await (const [name, f] of d.entries()) {
      if (f.kind !== "file" || name === "upp.nor" || name === "upp.sim") continue;
      const sum = await crypto.subtle.digest("SHA-256", await (await f.getFile()).arrayBuffer());
      out[name] = [...new Uint8Array(sum)].map((x) => x.toString(16).padStart(2, "0")).join("");
    }
    return Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1)));
  })()`);
}

export async function coreGone(h) {
  // the next core's worker once it is asked for (`holdNext`): held before its first line until it is let go
  let next = null;
  const { b, p, errors } = await h.page({
    extra: [h.FAKE_DEVICES, "--use-fake-ui-for-media-stream"],
    preload: h.SOUND_TAP,
    workerStart: (_, t) => {
      if (next === null || t.type !== "worker" || !CORE.test(t.url)) return undefined;
      const held = next;
      next = null;
      held.made = true;
      return held.free;
    },
  });
  /** Holds the next core made: `made` once its worker is there, held until `go`. */
  const holdNext = () => {
    const { promise: free, resolve: go } = Promise.withResolvers();
    next = { made: false, free, go };
    return next;
  };
  /** What the phone's folder holds: its kept state (`committedIn`) and its media beside the die. */
  const holds = async (folder) => ({ ...(await committedIn(p, folder)), beside_die: await besideDie(p, folder) });
  const cores = () => p.workers().filter((w) => w.type === "worker" && CORE.test(w.url));
  const clock = () => p.eval("performance.now()");
  /** The cores in the browser's list once one alone answers, or after 30 s: when each was made, or that it answers
   *  nothing. A core the page ended (a change of the phone's family ends one too) stays in that list until its thread
   *  is gone, at times for as long as the page is open, and answers nothing. A second core that the page kept answers. */
  const coresLeft = async () => {
    const from = performance.now();
    const made = (c) =>
      Promise.race([
        p.evalIn(c.session, "performance.timeOrigin").catch((e) => String(e)),
        sleep(5000).then(() => "no answer"),
      ]);
    let listed = [];
    const alone = async () => {
      listed = await Promise.all(cores().map(made));
      return listed.filter((x) => typeof x === "number").length === 1 ? true : null;
    };
    const one = await until(alone, 30000, "one core that answers").catch(() => false);
    return { one, waited_ms: Math.round(performance.now() - from), made: listed };
  };
  /** The phone at work since `from` (the page's clock): a camera frame and a second of the microphone in its session,
   *  a state kept, the pill, and the phone heard (its start-up tone, or a key's once it started: `STARTING_MS`). */
  const atWork = async (from) => {
    const fed = await untilMachine(
      p,
      (s) => {
        const st = s?.core?.stats;
        return s?.phone.state === "running" && st?.live_frames >= 1 && st.live_samples >= 8000 && st.persists >= 1
          ? { frames: st.live_frames, samples: st.live_samples, persists: st.persists }
          : null;
      },
      "a camera frame, the microphone's sound and a kept state",
      { guest: 120000 },
    );
    const pill = (await until(() => h.livePill(p), 30000, "the LIVE pill")).text;
    let sound = await h.heard(p, from);
    while (sound.loud === 0 && (await guestMs(p)) < STARTING_MS) {
      await guestWait(p, await guestMs(p), 1000);
      sound = await h.heard(p, from);
    }
    for (let i = 0; i < 40 && sound.loud === 0; i++) {
      await pressPhone(p, "5");
      await guestWait(p, await guestMs(p), 1000);
      sound = await h.heard(p, from);
    }
    return { ...fed, pill, loud: sound.loud, rms_max: sound.rms_max, clock: sound.clock };
  };
  try {
    const made = await h.importDie(p);
    await configure(p);
    for (const [name, kind] of [
      ["camera", "camera"],
      ["mic", "mic"],
    ]) {
      await choose(p, name, "ask");
      await until(
        async () => ((await state(p))?.live[kind].chosen ?? null) !== null || null,
        30000,
        `a ${name} chosen`,
      );
    }
    await saveConfig(p);
    const first = await powerOn(p, 1);
    const folder = first.phone.folder.replace(/^this browser's /, "");
    let work = await atWork(0);
    const start = work;
    const rounds = [];
    for (const [end, way] of [
      ["panic", "again"],
      ["error", "again"],
      ["panic", "home"],
    ]) {
      const session = (await state(p)).phone.session;
      // the newest: the core of the family before may still be listed, and answers nothing
      const core = cores().at(-1);
      if (core === undefined)
        throw new Error(`no core's worker among ${JSON.stringify(p.workers().map((w) => w.url))}`);
      const running = (await committedIn(p, folder)).newest;
      if (!(await locked(p, folder))) throw new Error("a running phone without its lock");
      await p.evalIn(core.session, ENDS[end]);
      const ended = await until(
        async () => {
          const s = await state(p);
          return s?.phone.state.startsWith("failed") ? s.phone.state : null;
        },
        30000,
        `the phone stopped by the core's ${end}`,
      );
      const said = await until(
        () => p.eval(`document.querySelector('[role="dialog"]')?.innerText ?? null`),
        10000,
        "the page's word on it",
      );
      const held = holdNext();
      const from = await clock();
      await clickSettled(p, '[role="dialog"] button', way === "again" ? "Start again" : "Back to all phones");
      const ending = performance.now();
      let ended_ms;
      let before;
      try {
        await until(() => held.made, 30000, `a core in the place of the one that was gone (${end}, ${way})`);
        await until(
          async () => !(await locked(p, folder)),
          GONE_MS,
          `the phone's lock, still held by the core that was gone (${end}, ${way})`,
        );
        ended_ms = Math.round(performance.now() - ending);
        before = await holds(folder);
      } finally {
        held.go();
      }
      if (way === "home") {
        await until(
          async () => {
            const s = await state(p);
            return s && !s.phone.open && s.route === "home" && !s.model.scanning ? s : null;
          },
          60000,
          "Home",
        );
        await powerOn(p, 1, made.name);
      }
      const on = await until(
        async () => {
          const s = await state(p);
          if (s?.phone.open && s.phone.session !== session && s.phone.state.startsWith("failed")) return s;
          return s?.phone.open && s.phone.session !== session && s.phone.state === "running" ? s : null;
        },
        120000,
        "the phone started again",
      );
      if (on.phone.state !== "running") throw new Error(`started again after the core's ${end}: ${on.phone.state}`);
      // read before the phone keeps its next state, ten seconds on
      const after = await holds(folder);
      const persists = (await state(p)).core.stats?.persists ?? 0;
      work = await atWork(from);
      await sleep(500);
      const left = await coresLeft();
      rounds.push({
        end,
        way,
        ended,
        said: said.split("\n").slice(0, 3),
        checks: {
          said: said.includes("The emulator failed"),
          read_in_time: persists === 0,
          // the folder's newest whole record, once nothing writes there any more, is no older than the running phone's
          never_older: running !== null && before.newest >= running,
          // and the phone started again from it. An older one always shows in the clock kept with it; its blocks can be
          // the same
          kept: before.committed !== null && after.committed === before.committed,
          card_and_clock: JSON.stringify(after.beside) === JSON.stringify(before.beside),
          beside_the_die: JSON.stringify(after.beside_die) === JSON.stringify(before.beside_die),
          sound: work.loud > 0,
          camera_and_microphone: work.pill === "LIVE camera and microphone",
          one_core: left.one,
        },
        newest: { running, before: before.newest },
        ended_ms,
        work,
        left,
        workers: p.workers().map((w) => w.url.split("/").at(-1)),
      });
    }
    const others = errors.filter((e) => !MADE.test(e));
    return {
      ok: start.loud > 0 && rounds.every((r) => Object.values(r.checks).every(Boolean)) && others.length === 0,
      start,
      rounds,
      errors: others,
    };
  } finally {
    await b.close();
  }
}

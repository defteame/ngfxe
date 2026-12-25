// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `core-gone` scene: a running phone's core is gone (its module panicked, or its worker ended with an error),
// the page says so, and the phone starts again in a core of its own, by *Start again* twice in a row and by *Back to
// Home* and its card's *Start*. Each time the phone is heard, this device's camera and microphone reach it as before,
// and its folder holds the state it had kept, byte for byte. The core is ended from the DevTools, in its worker; the
// app is the one that ships. The page, the die's phone and what the page heard are the harness's (`h`: e2e.mjs's
// `page`, `importDie`, `heard`, `livePill`, `FAKE_DEVICES` and `SOUND_TAP`).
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
const CORE = /\/worker(-(lle|tiku|wd2))?-[\w-]{8}\.js/;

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

/** Until when a phone starts, ms of its own time from the session's start: no key before. The 7610 asks for the time
 *  23 s after its first power-on. A key it gets between its start-up application's first look at the keys and its first
 *  drawing (some 0.1 s, about 16 s on) ends the animation from inside that drawing; the question for the time then
 *  fails ("App. closed", "Startup") and the phone goes on without a sound. That is the phone's own order of events. */
const STARTING_MS = 25000;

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
  const { b, p, errors } = await h.page({
    extra: [h.FAKE_DEVICES, "--use-fake-ui-for-media-stream"],
    preload: h.SOUND_TAP,
  });
  const cores = () => p.workers().filter((w) => w.type === "worker" && CORE.test(w.url));
  const clock = () => p.eval("performance.now()");
  /** The core's workers once one alone is left, or after 30 s, when each was made and whether it answers, and how long
   *  that took. A worker the page ended stays in the browser's list until its thread is gone: seconds on a busy
   *  computer, over a minute on a starved one, and it answers nothing. A second core that the page kept answers. */
  const coresLeft = async () => {
    const from = performance.now();
    await until(() => (cores().length === 1 ? true : null), 30000, "one core left").catch(() => null);
    const waited_ms = Math.round(performance.now() - from);
    const made = (c) =>
      Promise.race([
        p.evalIn(c.session, "performance.timeOrigin").catch((e) => String(e)),
        sleep(5000).then(() => "no answer"),
      ]);
    return { waited_ms, made: await Promise.all(cores().map(made)) };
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
      const [core] = cores();
      if (core === undefined)
        throw new Error(`no core's worker among ${JSON.stringify(p.workers().map((w) => w.url))}`);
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
      const before = { ...(await committedIn(p, folder)), beside_die: await besideDie(p, folder) };
      const from = await clock();
      if (way === "again") await clickSettled(p, '[role="dialog"] button', "Start again");
      else {
        await clickSettled(p, '[role="dialog"] button', "Back to Home");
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
      const after = { ...(await committedIn(p, folder)), beside_die: await besideDie(p, folder) };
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
          kept: before.committed !== null && after.committed === before.committed,
          card_and_clock: JSON.stringify(after.beside) === JSON.stringify(before.beside),
          beside_the_die: JSON.stringify(after.beside_die) === JSON.stringify(before.beside_die),
          sound: work.loud > 0,
          camera_and_microphone: work.pill === "LIVE camera and microphone",
          one_core: left.made.length === 1,
        },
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

// SPDX-License-Identifier: MPL-2.0
// `run` in a browser's dedicated worker: the bench's wasm module (src/wasm.rs) stepped in calls of `call` steps with a
// yield between them, as the web app's core runs in its worker; the die, the held snapshot and the scene (and an
// earlier run's translator profile, for a warm start) come from the page as bytes. It posts `{ result }` (the worker's
// wall time from the first call to the last, the counts and the proxy in `run`'s words) or `{ error }`. With `maker`
// the translator's blocks are made on `makers` workers beside this one (./maker.mjs, the hook ./maker-hook.mjs; one
// when not given), as the web core's LLE worker makes them (a run with it yields between calls: the answers are
// messages).

import init, { Bench } from "./ngfxe_bench.js";
import { useMaker } from "./maker-hook.mjs";

/** `bytes`' SHA-256, as hex. */
async function sha256(bytes) {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(d, (b) => b.toString(16).padStart(2, "0")).join("");
}

// a yield as the web core's (a MessageChannel: a nested setTimeout is clamped to 4 ms)
const ch = new MessageChannel();
let woken = null;
ch.port1.onmessage = () => woken();
const yieldNow = () =>
  new Promise((ok) => {
    woken = ok;
    ch.port2.postMessage(0);
  });

self.onmessage = async (e) => {
  const job = e.data;
  try {
    await init();
    let hook = null;
    if (job.maker) {
      const ws = [];
      for (let i = 0; i < (job.makers || 1); i++) {
        const w = new Worker(new URL("./maker.mjs", import.meta.url), { type: "module" });
        w.postMessage({
          glue: new URL("./ngfxe_bench.js", import.meta.url).href,
          delay: job.makerDelay ?? 0,
          seed: i + 1,
        });
        ws.push(w);
      }
      hook = useMaker(ws, false, true, job.warmAhead ?? undefined);
    }
    const m = new Bench(job.die, job.snapshot ?? undefined, job.scene ?? undefined, job.args);
    // a warm start: an earlier run's profile, as run.mjs's --profile-in
    if (job.profile && !m.xlat_warm(job.profile)) {
      throw new Error("the profile was not taken (no translator, or not a profile)");
    }
    const s0 = m.steps();
    const t0 = performance.now();
    // the MCU translator's in-process A/B (run.mjs's): its turns, [ms, running] each
    // its sides: paused and running, or with `mcuAbHeads` offered at every step's top and
    // only at a head
    const side = (on) => (job.mcuAbHeads ? m.mcu_xlat_heads(on) : m.mcu_xlat_pause(!on));
    const can = typeof m.mcu_xlat_pause === "function" && (!job.mcuAbHeads || typeof m.mcu_xlat_heads === "function");
    const mcuTurns = job.mcuAb && can && side(false) ? [] : null;
    while (!m.done()) {
      let end = Infinity;
      let tw = 0;
      let on = false;
      if (mcuTurns) {
        on = mcuTurns.length % 4 === 1 || mcuTurns.length % 4 === 2;
        side(on);
        end = m.steps() + job.mcuAb;
        tw = performance.now();
      }
      do {
        // the web core's slices with a maker (its driver's SLICE_MAKER, SLICE_MAKING while makings wait on the loop)
        const slice = hook && !hook.ring ? Math.min(job.call, hook.busy() >= 1 ? 26000 : 104000) : job.call;
        m.run(Math.min(slice, end - m.steps()));
        if (job.yield || job.maker) await yieldNow();
      } while (mcuTurns && !m.done() && m.steps() < end);
      if (mcuTurns) mcuTurns.push([performance.now() - tw, on]);
    }
    if (mcuTurns) {
      m.mcu_xlat_pause(false);
      if (job.mcuAbHeads) m.mcu_xlat_heads(true);
    }
    const ms = performance.now() - t0;
    self.postMessage({
      result: {
        ran: m.steps() - s0,
        ms,
        counts: m.counts(),
        proxy: m.proxy(),
        parts: typeof m.parts === "function" ? m.parts() : undefined,
        xlat: typeof m.xlat === "function" ? (m.xlat() ?? undefined) : undefined,
        // the MCU's translator's report, and the makings handed to the makers by guest
        mcu: typeof m.mcu_xlat === "function" ? (m.mcu_xlat() ?? undefined) : undefined,
        makings: hook ? { jobs: hook.jobs, by: hook.jobsBy } : undefined,
        mcuTurns: mcuTurns ?? undefined,
        stop: m.stop() ?? null,
        steps: m.steps(),
        // the end's snapshot's SHA-256 (`--hashes`): every schedule's must be the same
        snapshot: job.hashes ? await sha256(m.snapshot()) : undefined,
      },
    });
    m.free();
  } catch (err) {
    self.postMessage({ error: String(err && err.stack ? err.stack : err) });
  }
};

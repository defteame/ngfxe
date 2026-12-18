// SPDX-License-Identifier: MPL-2.0
// The page's worker: loads the harness module and runs a job -- the gate, the interleaved A/B or the warm start over
// each world, or a leg no world feeds (the programs: `toy`, `wide`, `copr`, `mmr`, `rptcc`) -- posting every line back
// (`{ say }`), then `{ done }`. The A/B runs in slices with a yield between them (the page stays live; a module compiled
// elsewhere arrives then).

import init, { Harness, copr_gate, entry, mmr_gate, rptcc_gate, toy_gate, wide_gate } from "./ngfxe_xlat_web.js";
import { ab, compiler, warm } from "./harness.mjs";

const say = (o) => self.postMessage({ say: o });
/// The legs no world feeds: each a program's cases over this engine's executor, held to a shadow interpreter.
const LEGS = { toy: toy_gate, wide: wide_gate, copr: copr_gate, mmr: mmr_gate, rptcc: rptcc_gate };
const yieldNow = () => new Promise((ok) => setTimeout(ok, 0));

/// The page's second thread for the compiler (harness.mjs's `compiler`): a module worker over compile-worker.mjs.
function compileWorker(got) {
  const w = new Worker(new URL("./compile-worker.mjs", import.meta.url), { type: "module" });
  w.onmessage = (e) => got(e.data.t, e.data.module);
  return (message, transfer) => w.postMessage(message, transfer);
}

self.onmessage = async (e) => {
  const job = e.data;
  try {
    await init();
    if (LEGS[job.cmd]) say(JSON.parse(LEGS[job.cmd]()));
    if (job.cmd === "entry") {
      // a block entry's cost here (no world): a loop of 1 and of 16 bundles, linked and anew
      for (const bundles of [1, 16]) {
        for (const line of entry(bundles, job.runs ?? 2000000)
          .trim()
          .split(/\n/))
          say(JSON.parse(line));
      }
    }
    for (const w of job.cmd === "entry" || LEGS[job.cmd] ? [] : job.worlds) {
      const bytes = w.file
        ? new Uint8Array(await w.file.arrayBuffer())
        : new Uint8Array(await (await fetch(w.url)).arrayBuffer());
      const h = new Harness(bytes);
      if (job.cfg) h.configure(job.cfg);
      if (job.compile && job.compile !== "sync") {
        const c = compiler(job.compile, compileWorker);
        h.set_compiler(c.submit, c.poll);
      }
      if (job.cmd === "gate") {
        say({ kind: "gate", file: w.name, ...JSON.parse(h.gate()) });
      } else if (job.cmd === "warm") {
        await warm(h, { say: (o) => say({ file: w.name, ...o }) });
      } else {
        await ab(h, {
          rounds: job.rounds,
          slice: 250000,
          yieldNow,
          say: (o) => say({ file: w.name, ...o }),
        });
      }
      h.free();
    }
  } catch (err) {
    self.postMessage({ error: String(err && err.stack ? err.stack : err) });
  }
  self.postMessage({ done: true });
};

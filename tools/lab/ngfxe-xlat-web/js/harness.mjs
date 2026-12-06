// SPDX-License-Identifier: MPL-2.0
// The harness's drivers' shared half: what Node, Bun and the page's worker run over a loaded `Harness` (src/web.rs) --
// the gate, the interleaved A/B, the warm start, a compiler elsewhere for its executor -- each result a JSON line
// handed to `say`. The module itself (ngfxe_xlat_web.js and its .wasm, `cargo xtask xlat-web build`) is loaded by the
// caller.

/// The call's DSP instructions a guest second (30.3 M) and the time a guest second outside the DSP on the reference
/// host natively (0.21 s), and the interpreter's own cost there on the call's mix (the lab's `dsp-speed`: 58.4 ns an
/// instruction) -- the projection's constants.
export const CALL_INSTR_PER_S = 30.3e6;
export const OUTSIDE_S_NATIVE = 0.21;
export const INTERP_NS_NATIVE = 58.4;

/// A call's real-time ratio with the DSP at `xlatNs` an instruction, the machine's outside scaled from this host's
/// native cost by the interpreter's ratio here (`interpNs` against INTERP_NS_NATIVE: the same engine and CPU run both).
export function project(xlatNs, interpNs) {
  const outside = OUTSIDE_S_NATIVE * (interpNs / INTERP_NS_NATIVE);
  return {
    dsp_alone: 1 / (CALL_INSTR_PER_S * xlatNs * 1e-9),
    call: 1 / (CALL_INSTR_PER_S * xlatNs * 1e-9 + outside),
    call_interp: 1 / (CALL_INSTR_PER_S * interpNs * 1e-9 + outside),
    outside_s: outside,
  };
}

// the bench's median (its js/stats.mjs; this folder is served on its own): the mean of the middle two for an even count
const median = (v) => {
  const s = v.slice().sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  if (s.length === 0) return NaN;
  return s.length % 2 === 1 ? s[m] : (s[m - 1] + s[m]) / 2;
};

/// A compiler elsewhere for the executor (`Harness::set_compiler`): `submit(bytes) -> ticket`, `poll() -> null |
/// [ticket, WebAssembly.Module]`. `async` compiles with WebAssembly.compile on this thread (its promises resolve between
/// a run's slices); any other kind on a second thread, which `makeWorker(got)` starts -- the host's Worker over
/// compile-worker.mjs, each module it posts back handed to `got(ticket, module)` -- returning how to post it a message.
export function compiler(kind, makeWorker) {
  const done = [];
  let next = 1;
  if (kind === "async") {
    return {
      submit(bytes) {
        const t = next++;
        WebAssembly.compile(bytes.slice()).then(
          (m) => done.push([t, m]),
          () => done.push([t, null]),
        );
        return t;
      },
      poll: () => done.shift() ?? null,
    };
  }
  const post = makeWorker((t, module) => done.push([t, module ?? null]));
  return {
    submit(bytes) {
      const t = next++;
      const copy = bytes.slice();
      post({ t, bytes: copy }, [copy.buffer]);
      return t;
    },
    poll: () => done.shift() ?? null,
  };
}

/// A run in slices of `slice` steps, yielding to the event loop between them (a module compiled elsewhere arrives
/// then); its report.
export async function runSliced(h, mode, spec, slice, yieldNow) {
  h.start(mode, spec);
  while (!h.step(slice)) {
    await yieldNow();
  }
  return JSON.parse(h.finish());
}

/// The interleaved A/B over one loaded world: a cold translated run, then `rounds` of the interpreter and the
/// translator (warm) alternated; every run's report, then the medians, the ratio and the projection.
export async function ab(h, { rounds = 5, slice = 0, yieldNow = null, say = () => {} } = {}) {
  const run = async (mode) => (slice ? runSliced(h, mode, "", slice, yieldNow) : JSON.parse(h.run(mode, "")));
  const cold = await run("xlat");
  say({ kind: "cold", ...cold });
  const ti = [];
  const tx = [];
  for (let i = 0; i < rounds; i++) {
    const ri = await run("interp");
    const rx = await run("xlat");
    if (ri.lead3 !== rx.lead3 || ri.mem !== rx.mem) {
      throw new Error(`round ${i}: the translated run ends elsewhere than the interpreter's`);
    }
    say({
      kind: "round",
      round: i,
      interp: ri.ns_per_instr,
      xlat: rx.ns_per_instr,
      coverage: rx.coverage,
      exec: rx.exec,
    });
    ti.push(ri.ns_per_instr);
    tx.push(rx.ns_per_instr);
  }
  const mi = median(ti);
  const mx = median(tx);
  const res = {
    kind: "ab",
    world: h.describe(),
    rounds,
    interp_ns: mi,
    xlat_ns: mx,
    ratio: mi / mx,
    cold_ns: cold.ns_per_instr,
    cold_s: cold.s,
    coverage: cold.coverage,
    blocks: cold.exec?.blocks,
    modules: cold.exec?.modules,
    wasm_bytes: cold.exec?.bytes,
    compile_s: cold.exec?.compile_s,
    lower_s: cold.exec?.lower_s,
    xlat_rounds: tx,
    interp_rounds: ti,
    projection: project(mx, mi),
  };
  say(res);
  return res;
}

/// The warm start over one loaded world: a translated run (its profile), then for each batch size the profile made
/// again ahead by a fresh translator and the run that follows it.
export async function warm(h, { batches = [1, 16, 64, 256], say = () => {} } = {}) {
  JSON.parse(h.run("xlat", ""));
  const out = [];
  for (const b of batches) {
    const w = JSON.parse(h.warm(b));
    const r = JSON.parse(h.run("xlat", ""));
    const res = {
      kind: "warm",
      batch: b,
      ...w,
      first_run_ns: r.ns_per_instr,
      first_run_s: r.s,
      translated_during: r.translated,
    };
    say(res);
    out.push(res);
  }
  return out;
}

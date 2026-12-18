// SPDX-License-Identifier: MPL-2.0
// LLE mode's blocks made on a second worker, as the web core's LLE worker has it
// (src/emulator/libs/app/ngfxe-core/src/worker-maker-lle.ts): the bench's wasm module instantiated again, its own
// memory, making the blocks the machine's worker hands it (`xlat_make`: the frontend over a making's copies, the block
// lowered once) and posting each answer back. Its first message names the module's glue (`glue`, a URL) and, where the
// module is not fetched beside it (Bun), the module's bytes (`wasm`); a `{ ring }` (shared memory, ./maker-ring.mjs)
// takes the answers where the machine's side made one; every later message is a job `{ id, job }`. The first message's
// `delay` (ms, a schedule's: an exactness sweep) holds each answer back a pseudo-random 0..delay ms (seeded by `seed`)
// — the machine's state must not depend on it. A making the module cannot finish (a trap) is answered as lost
// (`out: null`, `dead`), and so is every later one.
//
// A variant of the core's LLE maker worker, not a copy: it loads the bench's module by its glue's URL (Bun: its bytes),
// not the web core's, and holds answers back on the exactness sweep's schedule (`delay`, `seed`).
//
// It warms the modules the machine's side would compile, as the core's maker does (`{ warm, bytes }`, the core's
// src/emulator/libs/app/ngfxe-core/src/maker-warm.ts): each one compiled here, instantiated over stand-in imports and
// its functions called once with the warming entry (-1: back with 0 at once), the compiled module sent back (`{ warmed,
// module }`, null where it could not or the scope cannot post one), held back on the sweep's schedule too.

import { ringWriter } from "./maker-ring.mjs";

let mod = null;
let dead = false;
let write = null;
let delay = 0;
let rng = 1;
const early = [];

/** The next pseudo-random delay, 0..`delay` ms (xorshift32). */
function hold() {
  rng ^= rng << 13;
  rng ^= rng >>> 17;
  rng ^= rng << 5;
  return (rng >>> 0) % (delay + 1);
}

function send(id, out) {
  if (write && write(id, out)) return;
  self.postMessage({ id, out }, [out.buffer]);
}

/** The stand-in memory every warmed module imports (a generated module asks for one page at least). */
let standIn = null;

/** A function no warming call reaches. */
function unreached() {
  throw new Error("a warming call reached an import");
}

/** `bytes` compiled and each function called once with the warming entry: the compiled module, or null. */
function warmed(bytes) {
  try {
    const module = new WebAssembly.Module(bytes);
    const imports = {};
    for (const i of WebAssembly.Module.imports(module)) {
      const ns = (imports[i.module] ??= {});
      if (i.kind === "memory") ns[i.name] = standIn ??= new WebAssembly.Memory({ initial: 1 });
      else if (i.kind === "function") ns[i.name] = unreached;
      else return null;
    }
    const instance = new WebAssembly.Instance(module, imports);
    for (const e of WebAssembly.Module.exports(module)) {
      if (e.kind === "function" && instance.exports[e.name](0, 0, 0, 0, -1) !== 0n) return null;
    }
    return module;
  } catch {
    return null;
  }
}

function warm(n, bytes) {
  const module = warmed(bytes);
  const answer = () => {
    try {
      self.postMessage({ warmed: n, module });
    } catch {
      self.postMessage({ warmed: n, module: null });
    }
  };
  if (delay > 0) setTimeout(answer, hold());
  else answer();
}

function make(j) {
  if (!dead) {
    try {
      const out = mod.xlat_make(j.job);
      if (delay > 0) setTimeout(() => send(j.id, out), hold());
      else send(j.id, out);
      return;
    } catch {
      dead = true;
    }
  }
  self.postMessage({ id: j.id, out: null, dead: true });
}

self.onmessage = async (e) => {
  const m = e.data;
  if (m.ring !== undefined) {
    // the answers through shared memory (./maker-ring.mjs), the ring the machine's side made
    write = ringWriter(m.ring);
    return;
  }
  if (m.glue !== undefined) {
    delay = Math.max(0, Number(m.delay) || 0);
    rng = Number(m.seed) | 0 || 1;
    try {
      const g = await import(m.glue);
      if (m.wasm) g.initSync({ module: m.wasm });
      else await g.default();
      if (typeof g.xlat_make !== "function") throw new Error("no xlat_make in this module");
      mod = g;
    } catch {
      dead = true;
    }
    for (const j of early.splice(0)) make(j);
    return;
  }
  if (typeof m.warm === "number") warm(m.warm, m.bytes);
  else if (mod === null && !dead) early.push(m);
  else make(m);
};

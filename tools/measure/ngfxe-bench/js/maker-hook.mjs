// SPDX-License-Identifier: MPL-2.0
// The hook the module's executor finds on the global scope when blocks are made on workers beside the machine's (the
// web core's src/emulator/libs/app/ngfxe-core/src/maker.ts, the same contract): `ngfxeXlatMaker` — `open(tag)` gives an
// executor a channel of its own (its guest's tag in the low byte, never given twice) and `close(channel)` drops it as
// the executor goes, `post(id, job, channel)` hands a making's job to the maker worker holding the fewest (whether one
// took it), `take(channel)` gives an answer back (`[id, bytes]`, bytes null for a making a maker can no longer answer)
// or `undefined` — each executor's makings apart (the ids each executor's own; a `take()` with no channel takes any
// answer) —, `alive` whether a maker still works, `ring` whether the answers come through shared memory, `waiting` how
// many makings they hold, `busy()` how many wait on the loop (handed over since it was last asked, or held),
// `warmAhead` (when given) how many of a warm start's makings may be in flight ahead, `rounds` whether a making may ask
// for a further round (off: one round a making). Answers come in as the makers' messages — so the thread that runs the
// machine must yield now and then (between calls) to take them — or, where this scope may share memory (a cross-origin
// isolated page, Bun), through a ring each (./maker-ring.mjs), read within a call; a maker that fails answers every
// making it held as lost. `warm(ticket, bytes, channel)` hands a module the executor would compile to the maker holding
// the least, which compiles it and calls each function once (./maker.mjs), and `warmed(channel)` gives `[ticket,
// module]` (null where the maker could not, or stopped) or `undefined`, as the core's hook does.
//
// A variant of the core's `useMaker`, not a copy: its switches are positional (`rounds`, `ring`, `warmAhead`); it
// counts the jobs each guest posted (`jobs`, `jobsBy`), where the core counts the answers and the makers' busy and
// compile time; and it shares memory wherever the scope does not say it is not isolated (`crossOriginIsolated !==
// false`: Bun has no such property), where the core's `canShare` asks for `=== true` and would turn the ring off under
// Bun.

import { ringBuffer, ringReader } from "./maker-ring.mjs";

/** Leaves the hook for `workers` (./maker.mjs each, already sent its first message) on this scope; the hook. The
 *  answers come through rings where this scope may share memory, unless `ring` is false. */
export function useMaker(workers, rounds = false, ring = true, warmAhead = undefined) {
  // each channel's answers not yet taken (`[id, bytes]`), and the makings in flight by the hook's own number
  const answers = new Map();
  const makings = new Map();
  let seq = 0;
  let posted = 0;
  let opened = 0;
  // the modules being warmed by the hook's own number, and each channel's warmed modules not yet taken
  const warmings = new Map();
  const warmedOf = new Map();
  const deliverWarm = (n, module) => {
    const k = warmings.get(n);
    if (!k) return;
    warmings.delete(n);
    if (!warmedOf.has(k.channel)) warmedOf.set(k.channel, []);
    warmedOf.get(k.channel).push([k.id, module]);
  };
  const deliver = (n, out) => {
    const k = makings.get(n);
    if (!k) return;
    makings.delete(n);
    if (!answers.has(k.channel)) answers.set(k.channel, []);
    answers.get(k.channel).push([k.id, out]);
  };
  const shared = ring && typeof SharedArrayBuffer === "function" && globalThis.crossOriginIsolated !== false;
  const makers = workers.map((worker) => {
    let read = null;
    if (shared) {
      const sab = ringBuffer(8 << 20);
      worker.postMessage({ ring: sab });
      read = ringReader(sab);
    }
    return { worker, held: new Set(), warming: new Set(), read, alive: true };
  });
  const stop = (m) => {
    m.alive = false;
    for (const n of m.held) deliver(n, null);
    m.held.clear();
    for (const n of m.warming) deliverWarm(n, null);
    m.warming.clear();
    hook.alive = makers.some((x) => x.alive);
  };
  const hook = {
    alive: makers.length > 0,
    ring: makers.length > 0 && makers.every((m) => m.read !== null),
    rounds,
    ...(warmAhead === undefined ? {} : { warmAhead }),
    jobs: 0,
    // the jobs by their guest's tag, the channel's low byte (which translators made away)
    jobsBy: {},
    // answers through a ring are read within a call: nothing waits on the loop for those
    get waiting() {
      return makers.reduce((n, m) => n + (m.read ? 0 : m.held.size), 0);
    },
    busy() {
      // the makings that wait on the loop: handed over since the last ask (to a maker answering by message) or held
      const n = Math.max(makers.some((m) => !m.read) ? posted : 0, hook.waiting);
      posted = 0;
      return n;
    },
    open(tag = 0) {
      // above the low byte, a number no other channel had: never a bare tag, never one given before
      opened += 1;
      return opened * 0x100 + (tag & 0xff);
    },
    close(channel) {
      answers.delete(channel);
      for (const [n, k] of makings) if (k.channel === channel) makings.delete(n);
      warmedOf.delete(channel);
      for (const [n, k] of warmings) if (k.channel === channel) warmings.delete(n);
    },
    post(id, job, channel = -1) {
      let best = null;
      for (const m of makers) if (m.alive && (best === null || m.held.size < best.held.size)) best = m;
      if (best === null) return false;
      seq = (seq % 0xffffffff) + 1;
      makings.set(seq, { channel, id });
      best.held.add(seq);
      posted += 1;
      hook.jobs += 1;
      const tag = channel & 0xff;
      hook.jobsBy[tag] = (hook.jobsBy[tag] ?? 0) + 1;
      best.worker.postMessage({ id: seq, job }, [job.buffer]);
      return true;
    },
    take(channel) {
      // the rings first, as they come: an answer for another channel waits for its own take
      for (const m of makers) {
        for (let r = m.read ? m.read() : undefined; r; r = m.read()) {
          m.held.delete(r[0]);
          const k = makings.get(r[0]);
          if (!k) continue;
          if (channel === undefined || k.channel === channel) {
            makings.delete(r[0]);
            return [k.id, r[1]];
          }
          deliver(r[0], r[1]);
        }
      }
      for (const [c, q] of answers) {
        if (channel !== undefined && c !== channel) continue;
        const a = q.shift();
        if (a) return a;
      }
      return undefined;
    },
    warm(ticket, bytes, channel = -1) {
      let best = null;
      for (const m of makers) {
        if (m.alive && (best === null || m.held.size + m.warming.size < best.held.size + best.warming.size)) best = m;
      }
      if (best === null) return false;
      seq = (seq % 0xffffffff) + 1;
      warmings.set(seq, { channel, id: ticket });
      best.warming.add(seq);
      best.worker.postMessage({ warm: seq, bytes }, [bytes.buffer]);
      return true;
    },
    warmed(channel) {
      for (const [c, q] of warmedOf) {
        if (channel !== undefined && c !== channel) continue;
        const w = q.shift();
        if (w) return w;
      }
      return undefined;
    },
  };
  for (const m of makers) {
    m.worker.onmessage = (e) => {
      const a = e.data;
      if (typeof a.id === "number" && m.held.delete(a.id)) deliver(a.id, a.out ?? null);
      if (typeof a.warmed === "number" && m.warming.delete(a.warmed)) deliverWarm(a.warmed, a.module ?? null);
      if (a.dead) stop(m);
    };
    m.worker.onerror = (e) => {
      if (e && typeof e.preventDefault === "function") e.preventDefault();
      stop(m);
    };
  }
  globalThis.ngfxeXlatMaker = hook;
  return hook;
}

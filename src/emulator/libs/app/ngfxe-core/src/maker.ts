// SPDX-License-Identifier: MPL-2.0
// LLE mode's blocks made on a second worker: the core's worker hands each block's making to a worker beside it (the
// LLE module instantiated again, ./worker-maker-lle.ts, which runs the translator's frontend over the making's copies
// and lowers the block once) and takes the blocks back between its slices; with a pool, each making goes to the worker
// holding the fewest. The module's executor (`ngfxe-xlat-wasm`'s `JsHost`) finds the hook this file leaves on the
// worker's global scope, `ngfxeXlatMaker`:
//
// - `post(id, job, tag)` hands a job over (returns whether it was taken); `take(tag)` returns an answer (`[id, bytes]`,
//   bytes null for a making the maker can no longer answer) or `undefined`; `alive` says whether a maker still works
//   and `ring` whether answers come through shared memory (read within a slice). **Each guest's makings are kept
//   apart**: the DSP's and the MCU's executors share the makers, `tag` is the translator's guest tag, and ids are per
//   executor (one id may be in flight for two guests), so the hook numbers each making itself toward the workers and
//   hands an answer only to its guest's `take`; a `take()` with no tag takes any answer (a single-guest caller);
// - `waiting` is how many makings the makers hold, and `busy()` how many wait on the event loop (handed over since the
//   last ask, or held); while any do, the core's slices are short, since answers come between slices;
// - `rounds` (whether a making may ask for another round; off: one round, since the core takes answers only between
//   slices) and `warmAhead` (how many of a warm start's makings may run ahead of their first meeting; left out: the
//   translator's own) are measurement switches;
// - `answers` counts the answers taken through the ring and as messages (evidence of the path for a driver; the
//   executor does not read it).
//
// Without the hook (a scope with no `Worker`, the page's `?xlatmaker=off`) the core's worker makes its blocks itself.
// A maker that fails answers every making it held as lost, and the core makes those again elsewhere or itself. When an
// answer arrives never changes the machine's state: a block runs only where it is exactly the interpreter's run. On a
// cross-origin isolated page (the app's servers make it so) answers come through a ring in shared memory per maker
// (./maker-ring.ts), read within a slice; elsewhere as messages, taken between slices. `ring: false` (the app's
// `?xlatring=off`) keeps an isolated page's answers to messages, for measurement and diagnosis.

import { ringBuffer, ringReader } from "./maker-ring.ts";

/** The hook the module's executor reads (module head). */
export interface XlatMaker {
  alive: boolean;
  readonly ring: boolean;
  rounds: boolean;
  warmAhead?: number;
  readonly waiting: number;
  readonly answers: { ring: number; messages: number };
  /** The makers' time spent making so far, ms, as last reported (for the measurement page). */
  readonly busyMs: number;
  /** The engine's compile time for made modules on this worker so far, ms; the executors add to it (the core's
   *  timeline reads it). */
  compileMs: number;
  busy(): number;
  post(id: number, job: Uint8Array, tag?: number): boolean;
  take(tag?: number): [number, Uint8Array | null] | undefined;
}

/** A making's guest and its executor's id (module head), keyed by the hook's own number toward the workers. */
interface Making {
  tag: number;
  id: number;
}

/** An answer waiting for its guest's `take`: the executor's id, its bytes, and whether it came through the ring. */
type Waiting = [number, Uint8Array | null, boolean];

/** The guest of a making posted with no tag. */
const NO_TAG = -1;

/** What a maker posts back: a making's answer (`out` null when it could not make it), that it stopped, or its time
 *  spent making so far (`busy`, ms) and its count of makings (`made`). */
interface Answer {
  id?: number;
  out?: Uint8Array | null;
  dead?: boolean;
  busy?: number;
  made?: number;
}

/** The ring's bytes (./maker-ring.ts): a few hundred answers (a block is ~9 KB on average [C]). */
const RING_BYTES = 8 << 20;

/** A measurement's switches on the hook (module head); `ring: false` keeps answers to messages even where the page
 *  could share memory. */
export interface MakerSwitches {
  rounds?: boolean;
  warmAhead?: number;
  ring?: boolean;
}

/** Whether this scope may share memory with its workers: cross-origin isolated, where `SharedArrayBuffer` is. */
export function canShare(scope: unknown = globalThis): boolean {
  const g = scope as { crossOriginIsolated?: boolean; SharedArrayBuffer?: unknown };
  return typeof g.SharedArrayBuffer === "function" && g.crossOriginIsolated === true;
}

/** One maker of the pool: its worker, the makings it holds, and its ring's reader (cross-origin isolated). */
interface Maker {
  worker: Worker;
  busyMs: number;
  held: Set<number>;
  read: (() => [number, Uint8Array] | undefined) | null;
  alive: boolean;
}

/** Leaves the hook (module head) on this scope for `workers`, maker workers just started, with a measurement's
 *  `switches`. */
export function useMaker(workers: Worker[], switches: MakerSwitches = {}): XlatMaker {
  // each guest's answers not yet taken, in the order they came
  const answers = new Map<number, Waiting[]>();
  // the makings in flight by the hook's own number (the ring's id is 32 bits)
  const makings = new Map<number, Making>();
  let seq = 0;
  let posted = 0;
  /** The answer to the hook's making `n` (`out` null: lost), queued for its guest. */
  const deliver = (n: number, out: Uint8Array | null, ring: boolean): void => {
    const k = makings.get(n);
    if (!k) return;
    makings.delete(n);
    let q = answers.get(k.tag);
    if (!q) answers.set(k.tag, (q = []));
    q.push([k.id, out, ring]);
  };
  /** The next answer for `tag` (any guest's for none) waiting, counted by its path. */
  const queued = (tag: number | undefined): [number, Uint8Array | null] | undefined => {
    for (const [t, q] of answers) {
      if (tag !== undefined && t !== tag) continue;
      const a = q.shift();
      if (!a) continue;
      if (a[2]) hook.answers.ring += 1;
      else hook.answers.messages += 1;
      return [a[0], a[1]];
    }
    return undefined;
  };
  // the answers through shared memory where this scope may share it (cross-origin isolated), unless asked not to
  const shared = switches.ring !== false && canShare();
  const makers: Maker[] = workers.map((worker) => {
    let read: Maker["read"] = null;
    if (shared) {
      const ring = ringBuffer(RING_BYTES);
      worker.postMessage({ ring });
      read = ringReader(ring);
    }
    return { worker, busyMs: 0, held: new Set<number>(), read, alive: true };
  });
  const stop = (m: Maker) => {
    m.alive = false;
    for (const n of m.held) deliver(n, null, false);
    m.held.clear();
    hook.alive = makers.some((x) => x.alive);
  };
  const hook: XlatMaker = {
    alive: makers.length > 0,
    ring: makers.length > 0 && makers.every((m) => m.read !== null),
    rounds: switches.rounds ?? false,
    ...(switches.warmAhead === undefined ? {} : { warmAhead: switches.warmAhead }),
    answers: { ring: 0, messages: 0 },
    compileMs: 0,
    get busyMs() {
      return makers.reduce((t, m) => t + m.busyMs, 0);
    },
    // answers through a ring are read within a slice: nothing waits on the loop for those
    get waiting() {
      return makers.reduce((n, m) => n + (m.read ? 0 : m.held.size), 0);
    },
    busy() {
      // the makings that wait on the loop: handed over since the last ask (to a maker answering by message) or held
      const n = Math.max(makers.some((m) => !m.read) ? posted : 0, hook.waiting);
      posted = 0;
      return n;
    },
    post(id, job, tag = NO_TAG) {
      let best: Maker | null = null;
      for (const m of makers) if (m.alive && (best === null || m.held.size < best.held.size)) best = m;
      if (best === null) return false;
      seq = (seq % 0xffff_ffff) + 1;
      makings.set(seq, { tag, id });
      best.held.add(seq);
      posted += 1;
      best.worker.postMessage({ id: seq, job }, [job.buffer]);
      return true;
    },
    take(tag) {
      // the rings first, as they come: an answer for another guest waits for its own take
      for (const m of makers) {
        for (let r = m.read?.(); r; r = m.read?.()) {
          m.held.delete(r[0]);
          const k = makings.get(r[0]);
          if (!k) continue;
          if (tag === undefined || k.tag === tag) {
            makings.delete(r[0]);
            hook.answers.ring += 1;
            return [k.id, r[1]];
          }
          deliver(r[0], r[1], true);
        }
      }
      return queued(tag);
    },
  };
  for (const m of makers) {
    m.worker.onmessage = (ev: MessageEvent<Answer>) => {
      const a = ev.data;
      if (typeof a.busy === "number") m.busyMs = a.busy;
      if (typeof a.id === "number" && m.held.delete(a.id)) deliver(a.id, a.out ?? null, false);
      if (a.dead) stop(m);
    };
    m.worker.onerror = (ev) => {
      ev.preventDefault();
      stop(m);
    };
  }
  (globalThis as unknown as { ngfxeXlatMaker?: XlatMaker }).ngfxeXlatMaker = hook;
  return hook;
}

/** How many makers a pool has by default: one. A second translated no more instructions in a held call's first 1.5
 *  guest seconds or its first 12 [C] (blocks wait for the core's slice, not for a maker), and each costs a module
 *  instance and its memory. */
export const MAKERS = 1;

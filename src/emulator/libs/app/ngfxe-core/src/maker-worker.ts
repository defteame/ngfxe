// SPDX-License-Identifier: MPL-2.0
// A second worker of LLE mode's translator (./maker.ts): a module that runs LLE mode instantiated again, with its own
// memory, making the blocks the core's worker hands it and posting each job's answer back (`xlat_make`: the frontend
// over the making's copies, the block lowered once). It runs no phone and touches no storage. Jobs that arrive while
// the module loads wait, in order; a making the module cannot finish (a trap: the instance is not used again) is
// answered as lost, and so is every later one. Where the core's worker shares a ring with it (`{ ring }`, its first
// message, ./maker-ring.ts) an answer goes there, else (or when the ring has no room) as a message. Its making time and
// count (`{ busy, made }`) go as a message at most every 100 ms while it makes (the measurement page keeps them beside
// its stamps). Each module's maker entry runs it with its glue (./worker-maker-lle.ts, ./worker-maker-tiku.ts).
//
// It also warms the modules the core's worker would compile (`{ warm, bytes }`, ./maker-warm.ts): each one compiled
// here and its functions called once, the compiled module sent back (`{ warmed, module }`, null where it could not), so
// the engine compiles them on this thread rather than on the phone's. For a worker that reads no messages (`ringOnly`)
// an empty answer in the ring says so and the module is kept a while, for the engine to find it by its bytes, and an
// answer waits for room in the ring. Warming uses nothing of the LLE module's own: it does not wait for the module to
// load, and a maker whose module failed to load still warms.
//
// A second worker's maker (./second.ts) is handed the module compiled (`{ module }`, null where the browser cannot send
// one) and loads none itself: WebKit keeps a module's bytes, and what it read of them, once for each worker that loads it.

import { ringLongest, ringRoom, ringWriter } from "./maker-ring.ts";
import { warmModule } from "./maker-warm.ts";

interface Job {
  id: number;
  job: Uint8Array;
  ring?: SharedArrayBuffer;
  /** With `ring`: the worker reads no messages, so a warm module is told there too. */
  ringOnly?: boolean;
  /** A module to warm, by the hook's number for it, with its bytes. */
  warm?: number;
  bytes?: Uint8Array<ArrayBuffer>;
  /** This maker's own module, compiled (module head). */
  module?: WebAssembly.Module | null;
}

interface Scope {
  readonly name?: string;
  onmessage: ((ev: MessageEvent<Job>) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
}

/** The modules kept for the engine to find (`ringOnly`). */
const KEPT = 64;

/** The name of a second worker's maker, as each family's second worker gives it (./worker-second-tiku.ts). */
const SECOND = "ngfxe-xlat-maker-second";

/** A module that makes the translator's blocks: the LLE module's glue, or a family's machine module's. */
export interface MakerGlue {
  default: (given?: { module_or_path: WebAssembly.Module }) => Promise<unknown>;
  xlat_make: (job: Uint8Array) => Uint8Array;
}

/** The writer of `ring` for a worker that reads no messages: an answer waits for room, but for one that may never have
 *  any. */
function waiting(ring: SharedArrayBuffer): (id: number, out: Uint8Array) => boolean {
  const [write, room, longest] = [ringWriter(ring), ringRoom(ring), ringLongest(ring)];
  return (id, out) => {
    while (!write(id, out)) {
      if (out.length > longest) return false;
      room();
    }
    return true;
  };
}

/** Runs this worker as a maker over `glue` (module head). */
export async function runMakerWorker(glue: MakerGlue): Promise<void> {
  const scope = self as unknown as Scope;
  const early: Job[] = [];
  let ready = false;
  let dead = false;
  let write: ((id: number, out: Uint8Array) => boolean) | null = null;
  let hand: (module: WebAssembly.Module | null) => void = () => undefined;
  const handed =
    scope.name === SECOND ? new Promise<WebAssembly.Module | null>((done) => (hand = done)) : Promise.resolve(null);
  let ringOnly = false;
  const kept: (WebAssembly.Module | null)[] = [];
  let busyMs = 0;
  let made = 0;
  let told = 0;

  function make(j: Job): void {
    if (!dead) {
      try {
        const t0 = performance.now();
        const out = glue.xlat_make(j.job);
        const t1 = performance.now();
        busyMs += t1 - t0;
        made += 1;
        if (t1 - told >= 100) {
          told = t1;
          scope.postMessage({ busy: busyMs, made });
        }
        if (write?.(j.id, out)) return;
        scope.postMessage({ id: j.id, out }, [out.buffer]);
        return;
      } catch {
        dead = true;
      }
    }
    scope.postMessage({ id: j.id, out: null, dead: true });
  }

  /** A module warmed (./maker-warm.ts) and sent back, at once (it needs nothing of the glue's); its time counts as
   *  making's. */
  function warm(n: number, bytes: Uint8Array<ArrayBuffer>): void {
    const t0 = performance.now();
    const module = warmModule(bytes);
    busyMs += performance.now() - t0;
    if (ringOnly && write?.(n, new Uint8Array(0))) {
      kept.push(module);
      if (kept.length > KEPT) kept.shift();
      return;
    }
    scope.postMessage({ warmed: n, module });
  }

  scope.onmessage = (ev) => {
    if (ev.data.module !== undefined) hand(ev.data.module);
    else if (ev.data.ring) {
      ringOnly = ev.data.ringOnly === true;
      write = ringOnly ? waiting(ev.data.ring) : ringWriter(ev.data.ring);
    } else if (typeof ev.data.warm === "number" && ev.data.bytes) warm(ev.data.warm, ev.data.bytes);
    else if (ready) make(ev.data);
    else early.push(ev.data);
  };
  try {
    const module = await handed;
    await (module === null ? glue.default() : glue.default({ module_or_path: module }));
    ready = true;
    for (const j of early.splice(0)) make(j);
  } catch {
    dead = true;
    ready = true;
    for (const j of early.splice(0)) make(j);
  }
}

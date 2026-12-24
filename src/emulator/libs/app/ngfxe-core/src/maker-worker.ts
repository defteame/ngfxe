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
// an empty answer in the ring says so and the module is kept a while, for the engine to find it by its bytes. Warming uses nothing of the LLE module's own: it
// does not wait for the module to load, and a maker whose module failed to load still warms.

import { ringWriter } from "./maker-ring.ts";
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
}

interface Scope {
  onmessage: ((ev: MessageEvent<Job>) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
}

/** The modules kept for the engine to find (`ringOnly`). */
const KEPT = 64;

/** A module that makes the translator's blocks: the LLE module's glue, or a family's machine module's. */
export interface MakerGlue {
  default: () => Promise<unknown>;
  xlat_make: (job: Uint8Array) => Uint8Array;
}

/** Runs this worker as a maker over `glue` (module head). */
export async function runMakerWorker(glue: MakerGlue): Promise<void> {
  const scope = self as unknown as Scope;
  const early: Job[] = [];
  let ready = false;
  let dead = false;
  let write: ((id: number, out: Uint8Array) => boolean) | null = null;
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
    if (ev.data.ring) {
      write = ringWriter(ev.data.ring);
      ringOnly = ev.data.ringOnly === true;
    } else if (typeof ev.data.warm === "number" && ev.data.bytes) warm(ev.data.warm, ev.data.bytes);
    else if (ready) make(ev.data);
    else early.push(ev.data);
  };
  try {
    await glue.default();
    ready = true;
    for (const j of early.splice(0)) make(j);
  } catch {
    dead = true;
    ready = true;
    for (const j of early.splice(0)) make(j);
  }
}

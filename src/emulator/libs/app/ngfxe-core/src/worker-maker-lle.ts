// SPDX-License-Identifier: MPL-2.0
// The second worker of LLE mode's translator (./maker.ts): the LLE module instantiated again, with its own memory,
// making the blocks the core's worker hands it and posting each job's answer back (`xlat_make`: the frontend over the
// making's copies, the block lowered once). It runs no phone and touches no storage. Jobs that arrive while the module
// loads wait, in order; a making the module cannot finish (a trap: the instance is not used again) is answered as
// lost, and so is every later one. Where the core's worker shares a ring with it (`{ ring }`, its first message,
// ./maker-ring.ts) an answer goes there, else (or when the ring has no room) as a message. Its making time and count
// (`{ busy, made }`) go as a message at most every 100 ms while it makes (the measurement page keeps them beside its
// stamps).

import * as glue from "../wasm/ngfxe_web_core_lle.js";
import { ringWriter } from "./maker-ring.ts";

interface Job {
  id: number;
  job: Uint8Array;
  ring?: SharedArrayBuffer;
}

interface Scope {
  onmessage: ((ev: MessageEvent<Job>) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
}

const scope = self as unknown as Scope;
const early: Job[] = [];
let ready = false;
let dead = false;
let write: ((id: number, out: Uint8Array) => boolean) | null = null;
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

scope.onmessage = (ev) => {
  if (ev.data.ring) write = ringWriter(ev.data.ring);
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

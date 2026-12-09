// SPDX-License-Identifier: MPL-2.0
// The translator's makers started beside a core's worker that runs LLE mode (./worker-lle.ts, ./worker-tiku.ts): as
// the worker's name asks (./worker/config.ts: none with `nomaker`, their count, their rounds, their ring), each made by
// `spawn` (its own module's maker worker, a literal URL the bundler sees), then handed to the core's makings
// (./maker.ts). A scope that cannot start a worker makes its blocks itself.

import { MAKERS, useMaker } from "./maker.ts";
import { workerConfig } from "./worker/config.ts";

/** Starts the makers this worker's name asks for, each from `spawn(i)` (module head). */
export function startMakers(spawn: (i: number) => Worker): void {
  const maker = workerConfig((self as unknown as { name?: string }).name).maker;
  if (typeof Worker !== "function" || !maker.on) return;
  const n = maker.makers ?? MAKERS;
  try {
    const workers: Worker[] = [];
    for (let i = 0; i < n; i++) workers.push(spawn(i));
    useMaker(workers, {
      rounds: maker.rounds,
      ...(maker.warmAhead === undefined ? {} : { warmAhead: maker.warmAhead }),
      ...(maker.ring ? {} : { ring: false }),
    });
  } catch {
    // no worker beside this one here (a scope that cannot start one): the core makes its blocks itself
  }
}

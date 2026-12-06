// SPDX-License-Identifier: MPL-2.0
// A worker's first messages kept while its module loads: the page may speak before the module's `main` (or `start`) has
// set the worker's own handler, so a keeper takes them meanwhile and hands them, in order, to that handler once it is
// set. The emulator's core's worker (`@ngfxe/core`'s `worker-run.ts`) and the firmware studio's two start so.

/** A worker's scope, as far as its first messages go. */
export interface EarlyScope {
  onmessage: ((ev: MessageEvent) => void) | null;
}

/** Keeps `scope`'s messages from now; the returned function hands them, in the order they came, to the handler the
 *  module has set since (none set, or the keeper still in place: they stay kept). */
export function holdEarly(scope: EarlyScope): () => void {
  const early: MessageEvent[] = [];
  const keep = (ev: MessageEvent): void => {
    early.push(ev);
  };
  scope.onmessage = keep;
  return () => {
    // the module has set the scope's own handler meanwhile
    const handler = scope.onmessage;
    if (handler !== null && handler !== keep) {
      for (const ev of early.splice(0)) handler(ev);
    }
  };
}

// SPDX-License-Identifier: MPL-2.0
// The app's update as a component reads it: the shell's last state (null in a browser or before it answers),
// each change a render.

import { useSyncExternalStore } from "react";

import { updates, type UpdateAsk, type UpdateStatus } from "../../core/update";

const subscribe = (f: () => void) => (updates ? updates.subscribe(f) : () => undefined);
const read = () => (updates ? updates.get() : null);

/** The update's state now. */
export function useUpdates(): UpdateStatus | null {
  return useSyncExternalStore(subscribe, read);
}

/** How long GitHub has for its answer to a person who waits: longer than the shell's own patience with it. */
const ANSWER_MS = 40_000;

/** GitHub asked now: how the updates stand once it answered or was given up, null where that never comes. */
export async function checkNow(): Promise<UpdateStatus | null> {
  if ((await askUpdate({ do: "now" })) !== null) return null;
  return new Promise((ok) => {
    const look = (last: boolean) => {
      const s = read();
      const over = s !== null && s.phase.state !== "checking" && (s.answer !== null || s.phase.state !== "idle");
      if (!over && !last) return;
      off();
      clearTimeout(end);
      ok(over ? s : null);
    };
    const off = subscribe(() => {
      look(false);
    });
    const end = setTimeout(look, ANSWER_MS, true);
    look(false);
  });
}

/** Asks the shell: null, or why it could not (a browser has nothing to ask). */
export function askUpdate(a: UpdateAsk): Promise<string | null> {
  return updates ? updates.ask(a) : Promise.resolve(null);
}

// SPDX-License-Identifier: MPL-2.0
// The desktop app's update as a component reads it: the shell's last state (null in a browser or before it answers),
// each change a render.

import { useSyncExternalStore } from "react";

import { updates, type UpdateAsk, type UpdateStatus } from "../../core/update";

const subscribe = (f: () => void) => (updates ? updates.subscribe(f) : () => undefined);
const read = () => (updates ? updates.get() : null);

/** The update's state now. */
export function useUpdates(): UpdateStatus | null {
  return useSyncExternalStore(subscribe, read);
}

/** Asks the shell: null, or why it could not (a browser has nothing to ask). */
export function askUpdate(a: UpdateAsk): Promise<string | null> {
  return updates ? updates.ask(a) : Promise.resolve(null);
}

// SPDX-License-Identifier: MPL-2.0
// The desktop program's updates (`@ngfxe/host-web/update`, over the shell's `ngfxe-update`): the page's store (null in
// a browser, whose page is always the newest), the state for components, and the asks.

import { useSyncExternalStore } from "react";

import { createUpdates, type UpdateAsk, type UpdateStatus } from "@ngfxe/host-web/update";

/** The page's update store (null in a browser). */
const updates = createUpdates();

const subscribe = (f: () => void) => (updates ? updates.subscribe(f) : () => undefined);
const read = () => (updates ? updates.get() : null);

/** The update's state now: null in a browser, or before the shell has answered. */
export function useUpdates(): UpdateStatus | null {
  return useSyncExternalStore(subscribe, read);
}

/** Asks the shell; resolves to null, or why it could not. */
export function askUpdate(a: UpdateAsk): Promise<string | null> {
  return updates ? updates.ask(a) : Promise.resolve(null);
}

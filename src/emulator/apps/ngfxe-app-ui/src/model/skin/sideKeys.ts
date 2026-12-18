// SPDX-License-Identifier: MPL-2.0
// A photo's side keys: the keys a skin outlines on the phone's edges, and their tooltip — the name and the keyboard's
// shortcuts.

import { type KeyFace, keyTitle } from "./keys";

/** The keys at a phone's edges: on a photo, where nothing marks them, they get an affordance of their own. */
export const SIDE_KEYS: ReadonlySet<string> = new Set(["volup", "voldown", "power", "ptt"]);

/** A side key's tooltip: its name (on `face`, its guide's own words where it has them) and its keyboard shortcuts. */
export function sideTip(name: string, keys: readonly string[], face?: KeyFace): string {
  const what = keyTitle(name, face);
  return keys.length > 0 ? `${what} (${keys.join(", ")})` : what;
}

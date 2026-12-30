// SPDX-License-Identifier: MPL-2.0
// The running phone's changes that wait for a restart, in words: how many, and up to two of them with their new values
// ("Memory: not kept"), then how many more. In the Configuration section's card (`./RestartBar.tsx`) and in the strip
// at the stage's foot (`../stage/RestartNote.tsx`).

import { changeWords, formOrder } from "../../../model/options/summary";
import { useApp } from "../../../store/context";
import { itemOf } from "../../../store/phones";

/** How many changes are named; the rest are counted. */
const NAMED = 2;

export interface RestartWords {
  title: string;
  named: readonly string[];
}

/** Null where nothing waits. */
export function useRestartWords(): RestartWords | null {
  const pending = useApp((s) => s.pending);
  const options = useApp((s) => s.phone?.options ?? null);
  const dsp = useApp((s) => s.dsp);
  const ids = [...Object.keys(pending.options), ...(pending.dsp !== null ? ["dsp"] : [])].sort(formOrder);
  if (ids.length === 0) return null;
  const value = options === null ? null : { ...options, ...pending.options };
  const changes = [
    ...new Set(
      ids.map((i) => (value === null ? null : changeWords(i, value, pending.dsp ?? dsp)) ?? itemOf(i)?.label ?? i),
    ),
  ];
  const n = changes.length;
  const more = n - NAMED;
  return {
    title: `Restart to apply ${n === 1 ? "1 change" : `${String(n)} changes`}`,
    named: [...changes.slice(0, NAMED), ...(more > 0 ? [`and ${String(more)} more`] : [])],
  };
}

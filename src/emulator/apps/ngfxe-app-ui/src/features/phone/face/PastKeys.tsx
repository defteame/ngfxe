// SPDX-License-Identifier: MPL-2.0
// One step past the phone's keys for a screen reader, which reads the page in order: on a phone with a whole keyboard
// that is some 75 buttons between the page's first controls and its last. This button stands before the keys and leads
// to a mark behind them (`./KeysEnd.tsx`). Neither is in the Tab order (the keys are not) and nothing of them is seen.

import type { RefObject } from "react";

import { worthPassing } from "../../../model/skin/pastKeys";

export function PastKeys({ keys, end }: { keys: number; end: RefObject<HTMLSpanElement | null> }) {
  if (!worthPassing(keys)) return null;
  return (
    <button type="button" tabIndex={-1} className="sr-only" onClick={() => end.current?.focus()}>
      Go past the phone&apos;s keys
    </button>
  );
}

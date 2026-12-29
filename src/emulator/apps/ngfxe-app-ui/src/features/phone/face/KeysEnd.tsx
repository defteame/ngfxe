// SPDX-License-Identifier: MPL-2.0
// The mark behind a phone's whole keyboard, where the step past its keys leads (`./PastKeys.tsx`).

import type { RefObject } from "react";

import { worthPassing } from "../../../model/skin/pastKeys";

export function KeysEnd({ keys, end }: { keys: number; end: RefObject<HTMLSpanElement | null> }) {
  if (!worthPassing(keys)) return null;
  return (
    <span ref={end} tabIndex={-1} className="sr-only">
      End of the phone&apos;s keys
    </span>
  );
}

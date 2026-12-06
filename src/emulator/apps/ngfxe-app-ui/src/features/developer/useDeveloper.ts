// SPDX-License-Identifier: MPL-2.0
// Whether the developer options are shown (./DeveloperSwitch.tsx says what they are).

import { useApp } from "../../store/context";

/** Whether the developer options are shown. */
export function useDeveloper(): boolean {
  return useApp((s) => s.developer);
}

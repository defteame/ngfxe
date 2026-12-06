// SPDX-License-Identifier: MPL-2.0
// What the core's host has said it can do: the app offers a host's own service (its dialogs, its cameras, the DSP
// choice it keeps) because the host announced it (`ready`'s capabilities), never because of which host it is. A service
// not announced yet is not assumed (unlike `useCan`'s pickers, shown while the core starts).

import type { Capability, CoreInfo } from "../core/types";

/** Whether the core's host has said it can do `cap` (false until it has). */
export function hostCan(s: { info: CoreInfo | null }, cap: Capability): boolean {
  return s.info?.capabilities.includes(cap) === true;
}

// SPDX-License-Identifier: MPL-2.0
// How LLE mode's second worker hands its blocks back, for Help › About and `?measure`: through shared memory where the
// page is cross-origin isolated (a call's first seconds ×1.1–1.3 faster [C:run]), else as messages. The desktop app
// runs its machine natively and needs neither.

import { flagOn, pageFlags, type Flags } from "../../core/flags";

/** What the page knows of its isolation (the window's, or a test's). */
interface IsolationScope {
  crossOriginIsolated?: boolean;
}

/** How this page shares memory with its workers. */
interface Isolation {
  /** `crossOriginIsolated`. */
  isolated: boolean;
  /** Whether LLE mode's maker answers through shared memory (isolated, and `dsp.xlat_ring` on). */
  ring: boolean;
  line: string;
}

/** The page's isolation; `native`: over a host's own core (the desktop app's). */
export function isolationOf(scope: IsolationScope, native = false, flags: Flags = pageFlags()): Isolation {
  const isolated = scope.crossOriginIsolated === true;
  if (native) {
    return { isolated, ring: false, line: "not needed" };
  }
  if (isolated) {
    return flagOn(flags, "dsp.xlat_ring")
      ? { isolated, ring: true, line: "isolated" }
      : { isolated, ring: false, line: "isolated; shared memory off (dsp.xlat_ring)" };
  }
  return { isolated, ring: false, line: "not isolated: a call's first seconds are slower" };
}

// SPDX-License-Identifier: MPL-2.0
// What the options' short words depend on beyond the options (`SummaryHost`): the host's internet and relay for a new
// phone, the face's cover, Pop-Port line and sensors, and whether this is the desktop app's window.

import { useMemo } from "react";

import { inDesktop } from "../../core/env";
import type { Face } from "../../core/types";
import type { SummaryHost } from "../../model/options/summary";
import { useApp } from "../../store/context";
import { summaryHost } from "../../store/phones";

/** The summaries' host for `face` (null: not known yet). */
export function useSummaryHost(face: Face | null): SummaryHost {
  const internet = useApp((s) => summaryHost(s).internet);
  const relay = useApp((s) => summaryHost(s).relay);
  const cover = face?.connectors.some((c) => c.kind === "functional-cover") === true;
  const popPort = face?.connectors.some((c) => c.options.some((a) => a.identified)) === true;
  const sensors = face?.sensors;
  return useMemo(
    () => ({ internet, relay, cover, popPort, desktop: inDesktop(), ...(sensors?.length ? { sensors } : {}) }),
    [internet, relay, cover, popPort, sensors],
  );
}

// SPDX-License-Identifier: MPL-2.0
// The network in a bar: its bars and its name.

import { memo, useState } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { networkWords } from "../../../model/status/meterWords";
import type { SteadyStatus } from "../../../model/status/pulse";
import { netOf } from "../../../model/status/status";
import { MeterItem, TONE } from "./MeterItem";
import { NetSign } from "./NetSign";

/** The network a phone here comes to unless its configuration names another. */
const NETWORK = "ngfxe";

/** The network: its live bars and, where there is room (`words`), its name. The name stands there before the phone is on
 *  the network, dim, and when it has lost it, so nothing moves as it comes and goes; the bars say which it is, and the
 *  tooltip in words. Opens Status. */
export const NetworkMeter = memo(
  function NetworkMeter({ status, words: named = false }: { status: SteadyStatus; words?: boolean }) {
    const words = networkWords(status);
    const net = netOf(status);
    const on = net === "registered";
    const [name, setName] = useState(NETWORK);
    if (on && status.net_name !== "" && status.net_name !== name) setName(status.net_name);
    return (
      <MeterItem said={`Network: ${words}${on ? `, ${status.net_dbm} dBm` : ""}`} opens="status" data-net={net}>
        <NetSign status={status} />
        {named ? (
          <span className={cn("max-w-[9rem] truncate font-medium", on ? TONE.text : TONE.dim)}>{name}</span>
        ) : null}
      </MeterItem>
    );
  },
  (a, b) =>
    a.words === b.words &&
    a.status.net === b.status.net &&
    a.status.net_name === b.status.net_name &&
    a.status.net_dbm === b.status.net_dbm &&
    a.status.telephone === b.status.telephone &&
    a.status.powered === b.status.powered &&
    a.status.drawn === b.status.drawn,
);

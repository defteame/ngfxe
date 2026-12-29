// SPDX-License-Identifier: MPL-2.0
// The network in the status bar: its bars and the cell's name.

import { memo } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { networkWords } from "../../../model/status/meterWords";
import type { SteadyStatus } from "../../../model/status/pulse";
import { netOf } from "../../../model/status/status";
import { MeterItem, TONE } from "./MeterItem";
import { NetSign } from "./NetSign";

/** The network: its live bars and the cell's name (cut short where long, whole in the tooltip). Opens Status. `cell`:
 *  with the name (a narrow bar has the bars alone). */
export const NetworkMeter = memo(
  function NetworkMeter({ status, cell }: { status: SteadyStatus; cell: boolean }) {
    const words = networkWords(status);
    const net = netOf(status);
    const on = net === "registered";
    return (
      <MeterItem said={`Network: ${words}${on ? `, ${status.net_dbm} dBm` : ""}`} opens="status" data-net={net}>
        <NetSign status={status} />
        {cell ? (
          <span className={cn("max-w-[9rem] truncate font-medium", on ? TONE.text : TONE.dim)}>{words}</span>
        ) : null}
      </MeterItem>
    );
  },
  (a, b) =>
    a.cell === b.cell &&
    a.status.net === b.status.net &&
    a.status.net_name === b.status.net_name &&
    a.status.net_dbm === b.status.net_dbm &&
    a.status.telephone === b.status.telephone &&
    a.status.powered === b.status.powered &&
    a.status.drawn === b.status.drawn,
);

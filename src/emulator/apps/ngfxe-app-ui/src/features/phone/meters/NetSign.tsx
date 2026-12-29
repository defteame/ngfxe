// SPDX-License-Identifier: MPL-2.0
// The network's icon: its bars, or why there are none.

import type { PhoneStatus } from "../../../core/types";
import { barsOf, netOf } from "../../../model/status/status";
import { Bars } from "./Bars";

/** The network's icon: bars lit by the received signal while registered, unlit while searching or with the telephone
 *  off, struck through with no network at all. */
export function NetSign({ status }: { status: Pick<PhoneStatus, "net" | "net_dbm" | "telephone"> }) {
  const net = netOf(status);
  const on = net === "registered";
  return (
    <span className="relative inline-flex shrink-0" data-net-sign={net}>
      <Bars n={on ? barsOf(status.net_dbm) : 0} className={on ? "text-success" : ""} />
      {net === "off" ? (
        <span
          className="pointer-events-none absolute top-1/2 -right-px -left-px h-[1.5px] -translate-y-1/2 rotate-[38deg] rounded-full bg-muted-foreground"
          aria-hidden="true"
        />
      ) : null}
    </span>
  );
}

// SPDX-License-Identifier: MPL-2.0
// The phone's missed, received and dialled calls as one list, the last first. A long list has a field to find one by.

import { PhoneIncomingIcon, PhoneMissedIcon, PhoneOutgoingIcon, type LucideIcon } from "lucide-react";

import { Empty } from "@ngfxe/ui-kit/components/empty";
import { List } from "@ngfxe/ui-kit/components/list";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Call } from "../../core/types";
import { callsInOrder } from "../../model/files/personal";
import { phoneDate } from "../../model/files/words";
import { ListSearch } from "./ListSearch";
import { PersonRow } from "./PersonRow";
import { callsFound, type Files } from "./useFiles";

const LIST: Record<Call["list"], { icon: LucideIcon; name: string }> = {
  missed: { icon: PhoneMissedIcon, name: "Missed" },
  received: { icon: PhoneIncomingIcon, name: "Received" },
  dialled: { icon: PhoneOutgoingIcon, name: "Dialled" },
};

/** How many calls there are before there is a field to find one by. */
const FEW = 10;

export function CallList({ f }: { f: Files }) {
  const { nameOf } = f;
  const calls = callsFound(f);
  const many = (f.lists?.calls.found?.found.calls ?? []).length > FEW;
  return (
    <div className="flex flex-col gap-2">
      {many ? <ListSearch f={f} what="Name or number" name="Find a call" /> : null}
      {calls.length === 0 ? (
        <Empty variant="row">No call found.</Empty>
      ) : (
        <List asChild>
          <ul aria-label="Calls">
            {callsInOrder(calls).map((c) => {
              const { icon: Icon, name } = LIST[c.list];
              const who = c.name || nameOf(c.number);
              return (
                <PersonRow
                  key={`${c.list} ${c.location}`}
                  lead={
                    <span
                      aria-hidden="true"
                      className={cn(
                        "flex shrink-0",
                        c.list === "missed" ? "text-destructive" : "text-muted-foreground",
                      )}
                    >
                      <Icon className="size-icon-sm" />
                    </span>
                  }
                  name={who || c.number || "Number withheld"}
                  note={[name, ...(who !== "" && c.number !== "" ? [c.number] : [])].join(" · ")}
                  end={phoneDate(c.time)}
                  data-call={c.list}
                />
              );
            })}
          </ul>
        </List>
      )}
    </div>
  );
}

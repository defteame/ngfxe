// SPDX-License-Identifier: MPL-2.0
// An entry of the phone's to-do list.

import { SquareCheckIcon, SquareIcon } from "lucide-react";

import { Badge } from "@ngfxe/ui-kit/components/badge";

import type { Calendar } from "../../core/types";
import { alarmWords, phoneDate } from "../../model/files/words";
import { EntryRow } from "./EntryRow";

/** Something to do: ticked and quiet once done. */
export function TodoRow({ todo: t }: { todo: Calendar["todos"][number] }) {
  return (
    <EntryRow
      icon={t.done ? SquareCheckIcon : SquareIcon}
      text={t.text}
      quiet={t.done}
      facts={[
        t.done ? "Done" : null,
        t.due === null ? null : `Due ${phoneDate(t.due, true)}`,
        t.priority === "low" ? "Low priority" : null,
        alarmWords(t.alarm),
      ]}
      end={
        t.priority === "high" && !t.done ? (
          <Badge variant="warning" size="note">
            High priority
          </Badge>
        ) : undefined
      }
    />
  );
}

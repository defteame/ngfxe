// SPDX-License-Identifier: MPL-2.0
// A read of the phone's personal data as it goes: how far it is and how long it still takes, or what it waits for, that
// the phone runs slower meanwhile, and Cancel. Where it ended without its list: why, and the way to read it. It stands where
// the list will, or at the foot under what is shown already (`./FilesFoot.tsx`): nothing moves as it comes and goes.

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Progress } from "@ngfxe/ui-kit/components/form";

import type { PersonalList } from "../../core/types";
import { listName } from "../../model/files/listing";
import { PAUSED, readingWords, SLOWER } from "../../model/files/words";
import { useApp, useAppStore } from "../../store/context";
import type { ListRead } from "../../store/state";
import { readsFor, type Files } from "./useFiles";

/** `list`: the one shown, whose read may be of the names beside it. */
export function ListReading({
  f,
  list,
  read,
}: {
  f: Pick<Files, "inFiles" | "phone">;
  list: PersonalList;
  read: ListRead;
}) {
  const store = useAppStore();
  const paused = useApp((s) => s.phone?.status.paused === true);
  const { row } = read;
  if (row === null || row.state === "ready") return null;
  if (row.state === "failed" || row.state === "stopped")
    return (
      <Empty variant="row" role={row.state === "failed" ? "alert" : "status"} data-list-ended={row.state}>
        <span className="min-w-0 flex-1 wrap-break-word">
          {row.state === "failed" ? (row.why ?? "It could not be read.") : "Reading was cancelled."}
        </span>
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            const s = store.getState();
            if (f.inFiles) s.refreshFiles(f.phone);
            else void s.readPersonal(readsFor(list, s.personal));
          }}
        >
          {row.state === "failed" ? "Try again" : "Read"}
        </Button>
      </Empty>
    );
  const words = readingWords(row, read.pace);
  return (
    <div className="flex flex-col gap-1.5" data-list-reading={row.state}>
      <div className="flex items-center gap-3">
        <p className="min-w-0 flex-1 text-body tabular-nums" role="status">
          {words}
        </p>
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            store.getState().stopPersonal();
          }}
        >
          Cancel
        </Button>
      </div>
      {row.state === "waiting" ? null : (
        <Progress
          aria-label={`Reading ${listName(row.list).toLowerCase()}`}
          aria-valuetext={words}
          value={row.total === 0 ? 0 : (row.done / row.total) * 100}
        />
      )}
      {paused ? (
        <p className="text-note text-muted-foreground">{PAUSED}</p>
      ) : row.state === "waiting" ? null : (
        <p className="text-note text-muted-foreground">{SLOWER}</p>
      )}
    </div>
  );
}

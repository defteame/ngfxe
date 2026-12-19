// SPDX-License-Identifier: MPL-2.0
// *Export all content…* while the phone is read: its lists as a checklist, each ticked as it is done, the one being read
// with how far it is and how long it still takes; that the phone runs slower meanwhile, and Cancel. The files follow.

import { CheckIcon, CircleIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress, Spinner } from "@ngfxe/ui-kit/components/form";

import type { PersonalList } from "../../core/types";
import { countIn } from "../../model/files/listing";
import { heldOf, templatesOf } from "../../model/files/personal";
import { messagesWords, PAUSED, readingWords, SLOWER } from "../../model/files/words";
import { useApp, useAppStore } from "../../store/context";
import type { ListRead } from "../../store/state";

/** What a list that was read holds: of the messages, the templates apart. */
function heldWords(list: PersonalList, read: ListRead, prebuilt: boolean): string {
  const found = read.found?.found ?? null;
  const n = heldOf(list, found) ?? 0;
  if (list !== "messages") return countIn(list, n);
  const templates = templatesOf(found?.messages ?? []).filter((t) => prebuilt || !t.m.prebuilt);
  return messagesWords(n, templates.length) ?? countIn(list, 0);
}

/** A list's line: what it is, and how it stands. */
function Line({ name, read, prebuilt }: { name: string; read: ListRead; prebuilt: boolean }) {
  const { row } = read;
  const done = row?.state === "ready";
  const now = row?.state === "reading";
  const said =
    row === null
      ? ""
      : done
        ? heldWords(row.list, read, prebuilt)
        : now || row.why !== undefined
          ? readingWords(row, read.pace)
          : "";
  return (
    <li className="flex flex-col gap-1.5 py-1.5" data-export-read={row?.state ?? "waiting"}>
      <div className="flex min-w-0 items-start gap-2.5">
        <span className="flex h-(--text-body--line-height) shrink-0 items-center">
          {done ? (
            <CheckIcon aria-label="Read" className="size-icon-sm text-success" />
          ) : now ? (
            <Spinner size="note" />
          ) : (
            <CircleIcon aria-hidden="true" className="size-icon-sm text-muted-foreground" />
          )}
        </span>
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="text-body">{name}</span>
          {said === "" ? null : <span className="text-note text-muted-foreground tabular-nums">{said}</span>}
        </span>
      </div>
      {now && row.total > 0 ? (
        <Progress aria-label={name} aria-valuetext={said} value={(row.done / row.total) * 100} />
      ) : null}
    </li>
  );
}

export function ExportReading({
  lists,
  prebuilt,
  titleOf,
}: {
  lists: readonly PersonalList[];
  /** What came with the phone goes into the export too. */
  prebuilt: boolean;
  titleOf: (list: PersonalList) => string;
}) {
  const store = useAppStore();
  const personal = useApp((s) => s.personal);
  const paused = useApp((s) => s.phone?.status.paused === true);
  return (
    <div className="flex flex-col gap-3" data-export-reading="">
      <ul className="flex flex-col" aria-label="Reading the phone">
        {lists.map((l) => (
          <Line key={l} name={titleOf(l)} read={personal[l]} prebuilt={prebuilt} />
        ))}
        <li className="flex items-center gap-2.5 py-1.5 text-body text-muted-foreground">
          <CircleIcon aria-hidden="true" className="size-icon-sm shrink-0" /> Files
        </li>
      </ul>
      <div className="flex items-center gap-3">
        <p className="min-w-0 flex-1 text-note text-muted-foreground">{paused ? PAUSED : SLOWER}</p>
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
    </div>
  );
}

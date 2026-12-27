// SPDX-License-Identifier: MPL-2.0
// The browser's head. At the kinds: *Add files…* of a running phone, *Export all content…* and Refresh. In a kind, a
// folder, a list of personal data, a conversation or the templates: the way back, its name, *Add files…* where files go
// in, and Refresh; under them, in a folder of a memory card, *Add files…* and *New folder…*, then the list's tools
// (`./ListTools.tsx`). When what is shown was last read stands in Refresh's tooltip.

import { ChevronLeftIcon, FolderDownIcon, RefreshCwIcon } from "lucide-react";
import { useState } from "react";

import { MarkBadges } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { overAt } from "../../model/files/drives";
import { groupName, listOf, placeName, up, type Place } from "../../model/files/listing";
import { talkAt, talkName } from "../../model/files/personal";
import { EXPORT_ALL, lastReadWords, listedWords } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import { AddFiles } from "./AddFiles";
import { ListTools } from "./ListTools";
import { NewFolder } from "./NewFolder";
import { readsFor, type Files } from "./useFiles";
import { ViewMenu } from "./ViewMenu";

/** A place's name: a conversation's is whom it is with; a phone that does not run has its multimedia messages alone. */
function nameAt(f: Files, place: Place): string {
  const talk = place.at === "talk" ? talkAt(f.talks, place.id) : null;
  if (talk !== null) return talkName(talk, f.nameOf);
  return f.lists === null && listOf(place) === "messages" ? groupName("messages") : placeName(place);
}

/** The number beside a conversation's name. */
function numberAt(f: Files): string {
  const talk = f.place.at === "talk" ? talkAt(f.talks, f.place.id) : null;
  return talk === null || f.nameOf(talk.number) === "" ? "" : talk.number;
}

function Refresh({ f }: { f: Files }) {
  const store = useAppStore();
  // today, as the browser opened: what was read on another day shows its date
  const [now] = useState(() => Date.now());
  // what a phone keeps in its files is read with them
  const list = f.lists === null || f.inFiles ? null : listOf(f.place);
  const read = list === null ? null : (f.lists?.[list] ?? null);
  const reading = ["waiting", "reading"].includes(read?.row?.state ?? "");
  const listing = f.view === null || f.view.state === "reading";
  const note =
    read === null
      ? listedWords(f.view, Math.max(now, f.view?.at ?? 0), f.running)
      : read.at === null
        ? null
        : lastReadWords(read.at, Math.max(now, read.at), false);
  return (
    <Tip tip="Refresh" note={note ?? undefined}>
      <Button
        variant="ghost"
        size="icon-sm"
        pull="end"
        aria-label="Refresh"
        aria-description={note ?? undefined}
        // not while a list is read; files that are being read may be asked for again: a reader that says nothing is replaced
        disabled={reading || f.view === null}
        data-refresh=""
        onClick={() => {
          const s = store.getState();
          s.refreshFiles(f.phone);
          if (list !== null) void s.readPersonal(readsFor(list, s.personal));
        }}
      >
        {listing && list === null ? <Spinner size="note" /> : <RefreshCwIcon />}
      </Button>
    </Tip>
  );
}

/** Beside a phone the head is narrow: its buttons have their words alone there, so that they and a place's name are whole. */
const WORDS = "@max-sm:[&_svg]:hidden";
/** A place's name, smaller in the narrowest one (under a finger, where the buttons are large). */
const NAME = "min-w-0 font-heading text-section-title font-semibold @max-[19.5rem]:text-body";

/** A place's name in its heading, whole: a folder of the memory card's by its path (`Memory card › Music files`), the
 *  card's part on a line of its own where the two do not fit on one; any other on one line, cut where it must be. */
function Heading({ name }: { name: string }) {
  const at = name.lastIndexOf(" › ");
  if (at < 0)
    return (
      <h3 className={cn(NAME, "truncate")} title={name}>
        {name}
      </h3>
    );
  return (
    <h3 className={cn(NAME, "wrap-break-word")} title={name} data-files-path="">
      <span className="whitespace-nowrap">{name.slice(0, at + 2)}</span> <span>{name.slice(at + 3)}</span>
    </h3>
  );
}

export function FilesHead({ f }: { f: Files }) {
  const store = useAppStore();
  const back = up(f.place);
  const list = listOf(f.place);
  const number = numberAt(f);
  const over = overAt(f.place);
  if (back === null)
    return (
      <div className="flex items-start gap-1" data-files-head="">
        <div className={cn("flex min-w-0 flex-1 flex-wrap gap-2", WORDS)}>
          {f.adds ? <AddFiles f={f} /> : null}
          <Button
            variant="secondary"
            size="sm"
            data-export-files=""
            onClick={() => {
              store.getState().showExport(f.phone);
            }}
          >
            <FolderDownIcon /> {EXPORT_ALL}
          </Button>
        </div>
        <Refresh f={f} />
      </div>
    );
  // what came with the phone is said once where all of it did
  const came = f.place.at === "templates" && f.templates.length > 0 && f.templates.every((t) => t.m.prebuilt);
  return (
    <div
      className={cn(
        "flex flex-col gap-2",
        // a conversation opens at its end: the way back stays in sight over it, on the ground it lies on
        f.place.at === "talk" && "sticky top-0 z-(--z-raised) -my-2 bg-(--files-ground) py-2",
      )}
      data-files-head=""
      data-list-read={list !== null && (f.lists?.[list].at ?? null) !== null ? "" : undefined}
    >
      <div className="flex min-w-0 items-center gap-1 @max-[19.5rem]:gap-0">
        <Button
          variant="ghost"
          size="icon-sm"
          pull="start"
          aria-label={`Back to ${nameAt(f, back)}`}
          data-files-back=""
          onClick={() => {
            f.go(back);
          }}
        >
          <ChevronLeftIcon />
        </Button>
        <Heading name={nameAt(f, f.place)} />
        {came ? (
          <span className="shrink-0 pl-1">
            <MarkBadges marks={["prebuilt"]} />
          </span>
        ) : null}
        <span className="ml-auto flex shrink-0 items-center gap-1 pl-1 @max-[19.5rem]:gap-0">
          {f.adds && f.makes === null ? (
            <span className={cn("flex", WORDS)}>
              <AddFiles f={f} />
            </span>
          ) : null}
          {f.tools ? null : <ViewMenu f={f} />}
          <Refresh f={f} />
        </span>
      </div>
      {/* a drive's folders lie deep: the way to the one shown on a line of its own */}
      {over === "" ? null : (
        <p className="text-note wrap-break-word text-muted-foreground" data-files-over="">
          {over}
        </p>
      )}
      {f.makes === null ? null : (
        <div className="flex flex-wrap gap-2" data-card-folder-tools="">
          <AddFiles f={f} />
          <NewFolder f={f} into={f.makes} />
        </div>
      )}
      {number === "" ? null : <p className="text-note text-muted-foreground tabular-nums">{number}</p>}
      {f.tools ? <ListTools f={f} /> : null}
    </div>
  );
}

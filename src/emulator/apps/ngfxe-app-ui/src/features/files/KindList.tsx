// SPDX-License-Identifier: MPL-2.0
// What the browser opens on: the kinds of things the phone holds, each with how many and how much; its contacts, messages,
// calendar and calls, each with how many once they were read from the phone; then *All files* by the phone's own folders.
// A phone that does not run has its multimedia messages alone of those; one whose links take nothing has those in its files;
// one without a file system has those alone, and what else saves what is on it is said under them. A list the phone never
// gives a computer has no row, and is named under them. Under them too, the filter of what came with the phone, which
// every figure follows, and where the listing stands where that is to be known.

import {
  BlocksIcon,
  BookUserIcon,
  CalendarDaysIcon,
  CameraIcon,
  ChevronRightIcon,
  DiscIcon,
  FileIcon,
  FolderIcon,
  ImageIcon,
  MessageSquareIcon,
  MusicIcon,
  PaletteIcon,
  PhoneCallIcon,
  type LucideIcon,
} from "lucide-react";

import { Skeleton } from "@ngfxe/ui-kit/components/form";
import { List, ListButton } from "@ngfxe/ui-kit/components/list";

import type { FileGroup, PersonalList } from "../../core/types";
import {
  ALL_FILES,
  ALL_FILES_WORDS,
  groupName,
  listName,
  tally,
  type GroupRow,
  type Tally,
} from "../../model/files/listing";
import { filesSize } from "../../model/files/memoryCard";
import { heldOf } from "../../model/files/personal";
import { appsWords, listingWords, NO_FILE_SYSTEM, START_FOR_LISTS } from "../../model/files/words";
import { ShowPrebuilt } from "./ShowPrebuilt";
import type { Files } from "./useFiles";

export const GROUP_ICONS: Record<FileGroup, LucideIcon> = {
  photos: CameraIcon,
  pictures: ImageIcon,
  sounds: MusicIcon,
  music: DiscIcon,
  apps: BlocksIcon,
  themes: PaletteIcon,
  messages: MessageSquareIcon,
  other: FileIcon,
};

export const LIST_ICONS: Record<PersonalList, LucideIcon> = {
  contacts: BookUserIcon,
  messages: MessageSquareIcon,
  calendar: CalendarDaysIcon,
  calls: PhoneCallIcon,
};

/** What a kind holds, at its row's end, in words where some of the apps' are files; nothing where a memory that can't
 *  be read may hold some. */
function held(f: Files, t: Tally & Pick<GroupRow, "apps">): string {
  if (t.files === 0) return f.unread ? "" : "None";
  const { apps = t.files } = t;
  return `${apps === t.files ? t.files : appsWords(apps, t.files - apps)} · ${filesSize(t.bytes)}`;
}

/** `end`: what it holds (empty: not read); null: it is being read. */
function Row({
  icon: Icon,
  name,
  end,
  onOpen,
  id,
}: {
  icon: LucideIcon;
  name: string;
  end: string | null;
  onOpen: () => void;
  id: string;
}) {
  const words = (
    <>
      {end === null ? <Skeleton className="h-3 w-16" /> : <span className="tabular-nums">{end}</span>}
      <ChevronRightIcon aria-hidden="true" className="size-icon-xs" />
    </>
  );
  return (
    <ListButton icon={<Icon aria-hidden="true" />} title={name} data-files-kind={id} onClick={onOpen} end={words} />
  );
}

/** How many records a list was read with; empty before. */
function heldIn(f: Files, list: PersonalList): string {
  const n = heldOf(list, f.lists?.[list].found?.found ?? null);
  if (n === null) return "";
  const all = list === "messages" ? n + (f.view?.messages?.length ?? 0) : n;
  return all === 0 ? "None" : String(all);
}

export function KindList({ f }: { f: Files }) {
  // while it is read for the first time, and again, the kinds stand with no figures
  const known = f.ready;
  // that they are being read is said by the figures' places, and to a screen reader
  const said = listingWords(f.view);
  const plain = f.view === null || f.view.state === "reading";
  const messages = f.view?.messages ?? [];
  return (
    <div className="flex flex-col gap-3">
      <List role="group" aria-label="Kinds" aria-busy={!known}>
        {(f.keeps ? f.groups : []).map((r) => (
          <Row
            key={r.group}
            id={r.group}
            icon={GROUP_ICONS[r.group]}
            name={groupName(r.group)}
            end={known ? held(f, r) : null}
            onOpen={() => {
              f.go({ at: "group", group: r.group });
            }}
          />
        ))}
        {f.has.map((list) => (
          <Row
            key={list}
            id={list}
            icon={LIST_ICONS[list]}
            name={f.lists === null ? groupName("messages") : listName(list)}
            // what is in its files is known with them
            end={
              f.byCard && !known ? null : f.lists !== null ? heldIn(f, list) : known ? held(f, tally(messages)) : null
            }
            onOpen={() => {
              f.go({ at: "personal", list });
            }}
          />
        ))}
        {f.keeps ? (
          <Row
            id="all"
            icon={FolderIcon}
            name={ALL_FILES_WORDS}
            end={known ? (f.everything === null ? "" : held(f, f.everything)) : null}
            onOpen={() => {
              f.go(ALL_FILES);
            }}
          />
        ) : null}
      </List>
      <ShowPrebuilt f={f} />
      {f.lists === null ? <p className="text-note text-muted-foreground">{START_FOR_LISTS}</p> : null}
      {f.stays === null ? null : (
        <p className="text-note text-muted-foreground" data-lists-stay="">
          {f.stays}
        </p>
      )}
      {f.keeps ? null : (
        <p className="text-note text-muted-foreground" data-no-files="">
          {NO_FILE_SYSTEM}
        </p>
      )}
      {said === null ? null : (
        <p className={plain ? "sr-only" : "text-note text-muted-foreground"} role="status" data-files-said="">
          {said}
        </p>
      )}
    </div>
  );
}

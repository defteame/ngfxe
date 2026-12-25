// SPDX-License-Identifier: MPL-2.0
// The files of a place: its folders first (in *All files*; a memory card's with its Delete…), then a row a file: its
// check box, its thumbnail and its words, its name over its facts (a memory card's file in a kind with where it is
// between them; the row opens its preview), its Delete… where the phone deletes it, and its Save. The rows are one stop
// for the keyboard's Tab, as a list is: the arrows, Home and End move between them, Enter opens, Space chooses, Ctrl+A
// (⌘A) chooses them all. In *Apps and games* a row is an app, with its own icon, its maker and its version.

import { CheckIcon, ChevronRightIcon, FolderIcon, SaveIcon, Trash2Icon } from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";

import { badgesOf, kindWords, MarkBadges, rowFacts, Thumb } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Skeleton } from "@ngfxe/ui-kit/components/form";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { List, LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { count, formatSize } from "@ngfxe/ui-kit/format";
import { cn } from "@ngfxe/ui-kit/utils";

import type { PhoneFile, Space } from "../../core/types";
import { idsOf, installerWords, type Listed } from "../../model/files/apps";
import { bare, byLetter, DRIVES } from "../../model/files/drives";
import { appsAt, fileMark, folderFact, noneAt, type FolderRow } from "../../model/files/listing";
import { CARD_FOLDER, cardUsed, filesSize, onCard } from "../../model/files/memoryCard";
import { searches } from "../../model/files/order";
import { appFacts, listingWords, NOTHING_FOUND, saveWords } from "../../model/files/words";
import { MemoryCardIcon } from "../../shared/picture/cardIcon";
import { useAppStore } from "../../store/context";
import { AppTile } from "./AppTile";
import { OnlyPrebuilt } from "./OnlyPrebuilt";
import { savesNow, type Files } from "./useFiles";

/** A row that opens what it names: its focus ring inside, a quiet step under the pointer, its words its height; beside a
 *  phone its room goes to the name. */
const OPENS = cn(
  interactive({ focus: "inside", fill: "quiet", icon: "none" }),
  "flex min-w-0 flex-1 items-center gap-3 rounded-md px-2 py-1.5 text-left transition-colors duration-(--dur-fast)",
  "@max-sm:gap-2 @max-sm:px-1",
);

/** A row brought into view (the keyboard's focus, a finger's) stands clear of the bar over the section's foot: its own
 *  room and its controls', as tall as the bar is at its tallest. */
const CLEAR = "scroll-mb-32 [&_button]:scroll-mb-32";

const nameOf = (f: PhoneFile) => f.name ?? "File";
const folderKey = (name: string) => `folder ${name}`;
/** The files drawn at first, and with each press on *Show more*. */
const MOST = 200;

/** A row's words: its name; where it is, on a line of its own where given (`place`); then its badges and facts, each
 *  whole: where they do not fit on one line they wrap onto a second, nothing left out (a single fact longer than the
 *  row is cut, its words in its tooltip). A dot parts each fact from the one before it on its line: the line drawn a
 *  dot's width to the left of the row's clipped edge, so the dot before a line's first fact is out of sight. */
function Words({
  name,
  marks = [],
  place = null,
  facts,
}: {
  name: string;
  marks?: PhoneFile["marks"];
  place?: string | null;
  facts: readonly string[];
}) {
  const badges = badgesOf(marks).length > 0;
  const last = place?.lastIndexOf(" › ") ?? 0;
  return (
    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
      <span className="truncate text-body font-strong text-foreground" title={name} dir="auto">
        {name}
      </span>
      {place === null ? null : (
        // the folder it lies in whole, the way to it cut where there is no room
        <span className="flex min-w-0 text-note whitespace-pre text-muted-foreground" title={place}>
          <span className="overflow-hidden text-ellipsis">{place.slice(0, Math.max(0, last))}</span>
          <span className={cn("overflow-hidden text-ellipsis", last > 0 && "max-w-2/3 shrink-0")}>
            {place.slice(Math.max(0, last))}
          </span>
        </span>
      )}
      <span className="flex min-h-badge min-w-0 overflow-hidden text-note text-muted-foreground tabular-nums">
        <span className="-ml-3 flex min-w-0 flex-1 flex-wrap items-center">
          {badges ? (
            <span className="ml-3 flex shrink-0 gap-1">
              <MarkBadges marks={marks} />
            </span>
          ) : null}
          {facts.map((x, i) => (
            <span key={x} className="flex min-h-badge max-w-full min-w-0 items-center whitespace-pre">
              {/* the first fact's place for a dot is empty: a gap after the badges, out of sight at the line's start */}
              <span aria-hidden="true" className="w-3 shrink-0 text-center">
                {i === 0 ? null : " · "}
              </span>
              <span className="truncate" title={x}>
                {x}
              </span>
            </span>
          ))}
        </span>
      </span>
    </span>
  );
}

function Folder({
  folder,
  card,
  tabbable,
  busy,
  onOpen,
  onDelete,
  beside,
}: {
  folder: FolderRow;
  /** How full the memory card is, where this is its folder. */
  card?: Space | undefined;
  tabbable: boolean;
  /** Something is under way that nothing is deleted beside. */
  busy: boolean;
  onOpen: () => void;
  /** Asks about its delete; none where it can't be deleted. */
  onDelete: (() => void) | undefined;
  /** Another folder here can be: the arrows stand one under the other. */
  beside: boolean;
}) {
  return (
    <li className={cn("flex items-center gap-1 py-1 pr-1.5 pl-1", CLEAR, LIST_ROW_LINE)} data-folder={folder.name}>
      <button type="button" className={OPENS} data-row="" tabIndex={tabbable ? 0 : -1} onClick={onOpen}>
        <span
          aria-hidden="true"
          className="flex size-finger shrink-0 items-center justify-center rounded-md bg-tint text-muted-foreground"
        >
          {/* the memory card's folder its own icon, as the card is offered everywhere */}
          {card === undefined ? <FolderIcon className="size-icon" /> : <MemoryCardIcon className="size-icon" />}
        </span>
        <Words
          name={folder.name}
          facts={[count(folder.files, "file"), card === undefined ? filesSize(folder.bytes) : cardUsed(card)]}
        />
        <ChevronRightIcon aria-hidden="true" className="size-icon-xs shrink-0 text-muted-foreground" />
      </button>
      {onDelete === undefined ? (
        beside && <span aria-hidden="true" className="size-control-sm shrink-0" />
      ) : (
        <Tip tip="Delete…">
          <Button
            variant="ghost"
            size="icon-sm"
            tabIndex={tabbable ? 0 : -1}
            aria-label={`Delete…: ${folder.name}`}
            disabled={busy}
            data-delete-folder=""
            onClick={onDelete}
          >
            <Trash2Icon />
          </Button>
        </Tip>
      )}
    </li>
  );
}

function FileRow({
  f,
  file,
  tabbable,
  onOpen,
  onChoose,
}: {
  f: Files;
  file: Listed;
  tabbable: boolean;
  onOpen: () => void;
  onChoose: (on: boolean) => void;
}) {
  const store = useAppStore();
  const mark = fileMark(file);
  const chosen = f.chosen.has(mark);
  const saved = f.saved.has(mark);
  const saving = savesNow(f, file);
  const name = nameOf(file);
  const save = saveWords(saved, f.asks);
  // in a kind, the folder is a fact of the row; in a folder it is where one stands, and a search says it first
  const folder = f.place.at === "group" ? folderFact(file) : null;
  const below = f.place.at === "folder" ? byLetter(file.folder.slice(f.place.path.length)) : "";
  // a file on the memory card, in a kind, and one found on a phone's drives, which lies deep: where it is on a line of its
  // own, over its facts
  const deep = f.view?.drives !== undefined && below !== "" ? below : null;
  const place = file.app === undefined && folder !== null && onCard(file) ? folder : deep;
  // most of a phone's own files are of no kind that has a name: their rows don't each say so
  const own = (more?: readonly string[]) =>
    rowFacts(file, filesSize, more)
      .filter((x) => file.kind !== "unknown" || !bare(file) || x !== kindWords("unknown"))
      // beside the apps, that it is none
      .map((x) => (appsAt(f.place) && x === kindWords(file.kind) ? (installerWords(file) ?? x) : x));
  const facts =
    file.app === undefined
      ? place !== null
        ? own()
        : [...(below === "" ? [] : [below]), ...own(folder === null ? [] : [folder])]
      : appFacts(file.app, formatSize);
  const stop = tabbable ? 0 : -1;
  return (
    <li
      className={cn("flex items-center gap-1 py-1 pr-1.5 pl-row-x", CLEAR, LIST_ROW_LINE, chosen && "bg-selected")}
      aria-label={name}
      data-file={file.id}
      data-app={file.app === undefined ? undefined : ""}
      data-chosen={chosen ? "" : undefined}
    >
      <Checkbox
        checked={chosen}
        tabIndex={stop}
        // nothing chosen or saved while the memory card is changed (its phone off for it)
        disabled={f.cardBusy}
        aria-label={`Choose ${name}`}
        onCheckedChange={(on) => {
          onChoose(on === true);
        }}
      />
      <button
        type="button"
        className={OPENS}
        data-row=""
        tabIndex={stop}
        onClick={onOpen}
        onKeyDown={(e) => {
          if (e.key !== " ") return;
          e.preventDefault();
          onChoose(!chosen);
        }}
        // a space's click comes with its key's end
        onKeyUp={(e) => {
          if (e.key === " ") e.preventDefault();
        }}
      >
        {file.app === undefined ? (
          <Thumb file={file} thumbs={f.thumbs} version={file.crc} kinds={f.pictures?.kinds ?? []} />
        ) : (
          <AppTile row={file} icons={f.icons} />
        )}
        <Words name={name} marks={file.marks} place={place} facts={facts} />
      </button>
      {f.deletable(file) ? (
        <Tip tip="Delete…">
          <Button
            variant="ghost"
            size="icon-sm"
            tabIndex={stop}
            aria-label={`Delete…: ${name}`}
            disabled={f.busy !== null || f.cardBusy}
            data-delete-file=""
            onClick={() => {
              f.askDelete([file]);
            }}
          >
            <Trash2Icon />
          </Button>
        </Tip>
      ) : null}
      <Tip tip={save}>
        <Button
          variant="ghost"
          size="icon-sm"
          tabIndex={stop}
          aria-label={`${save}: ${name}`}
          loading={saving}
          disabled={(f.busy !== null && !saving) || f.cardBusy}
          data-save-file=""
          data-saved={saved ? "" : undefined}
          onClick={() => {
            if (!saving) void store.getState().saveFiles(f.phone, idsOf([file]));
          }}
        >
          {saved ? <CheckIcon /> : <SaveIcon />}
        </Button>
      </Tip>
    </li>
  );
}

/** A search without a result, and the way out of it. */
function NothingFound({ f }: { f: Files }) {
  return (
    <Empty variant="row" data-files-none="search">
      <span className="min-w-0 flex-1">{NOTHING_FOUND}</span>
      <Button
        variant="outline"
        size="sm"
        onClick={() => {
          f.find("");
        }}
      >
        Clear the search
      </Button>
    </Empty>
  );
}

/** The rows' room while the files are read; why they are read again, where the phone is no longer as it was. */
function Waiting({ f }: { f: Files }) {
  const said = f.view?.state === "after_snapshot" || f.view?.state === "after_restart" ? listingWords(f.view) : null;
  return (
    <div className="flex flex-col gap-3">
      <List aria-busy="true">
        {[0, 1, 2].map((i) => (
          <div key={i} className={cn("flex items-center gap-3 px-row-x py-2.5", LIST_ROW_LINE)}>
            <Skeleton className="size-finger shrink-0" />
            <div className="flex flex-1 flex-col gap-1.5">
              <Skeleton className="h-3.5 w-32" />
              <Skeleton className="h-3 w-48 max-w-full" />
            </div>
          </div>
        ))}
      </List>
      {said === null ? null : (
        <p className="text-note text-muted-foreground" role="status">
          {said}
        </p>
      )}
    </div>
  );
}

export function FileList({
  f,
  onOpen,
  onDeleteFolder,
}: {
  f: Files;
  onOpen: (file: PhoneFile) => void;
  onDeleteFolder: (folder: FolderRow) => void;
}) {
  const box = useRef<HTMLUListElement>(null);
  // the row the keyboard stops at: the last it was on, wherever that is now
  const [stop, setStop] = useState<string | null>(null);
  // a drive's folder can hold hundreds, and a search through the drives finds thousands: as many are drawn as were asked for
  const [most, setMost] = useState(MOST);
  const folders = f.ready ? f.listing.folders : f.drives;
  const found = f.ready ? f.listing.files : [];
  const files = found.slice(0, most);
  const more = found.length - files.length;
  const rows = folders.length + files.length;
  if (!f.ready && rows === 0) return <Waiting f={f} />;
  if (rows === 0)
    return searches(f.words) ? (
      <NothingFound f={f} />
    ) : f.marked && !f.prebuilt ? (
      <OnlyPrebuilt f={f} />
    ) : f.unread ? null : (
      <Empty variant="row" data-files-none="">
        {noneAt(f.place)}
      </Empty>
    );
  const keys = [...folders.map((x) => folderKey(x.name)), ...files.map((x) => x.id)];
  const at = Math.max(0, stop === null ? 0 : keys.indexOf(stop));
  const chooseAll = () => {
    f.choose(new Set(found.map(fileMark)));
  };
  const move = (e: KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && files.length > 0) {
      e.preventDefault();
      chooseAll();
      return;
    }
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows - 1 }[e.key];
    if (to === undefined || to < 0 || to >= rows) return;
    e.preventDefault();
    box.current?.querySelectorAll<HTMLElement>("[data-row]")[to]?.focus();
  };
  const list = (
    <List asChild>
      <ul
        ref={box}
        aria-label={appsAt(f.place) ? "Apps" : "Files"}
        onKeyDown={move}
        onFocus={(e) => {
          const row = (e.target as HTMLElement).closest("li");
          const n = row === null ? -1 : [...(box.current?.children ?? [])].indexOf(row);
          if (n >= 0) setStop(keys[n] ?? null);
        }}
      >
        {folders.map((x, i) => (
          <Folder
            key={folderKey(x.name)}
            folder={x}
            card={
              x.path.length === 1 && (x.path[0] === CARD_FOLDER || x.path[0] === DRIVES.card) ? f.view?.card : undefined
            }
            tabbable={i === at}
            busy={f.busy !== null || f.cardBusy}
            onOpen={() => {
              f.go({ at: "folder", path: x.path });
            }}
            onDelete={
              f.folderHeld(x) === null
                ? undefined
                : () => {
                    onDeleteFolder(x);
                  }
            }
            beside={folders.some((y) => f.folderHeld(y) !== null)}
          />
        ))}
        {files.map((x, i) => (
          <FileRow
            key={x.id}
            f={f}
            file={x}
            tabbable={folders.length + i === at}
            onOpen={() => {
              onOpen(x);
            }}
            onChoose={(on) => {
              const next = new Set(f.chosen);
              if (on) next.add(fileMark(x));
              else next.delete(fileMark(x));
              f.choose(next);
            }}
          />
        ))}
      </ul>
    </List>
  );
  if (more <= 0) return list;
  return (
    <>
      {list}
      <div className="flex flex-wrap items-center gap-2" data-files-more="">
        <span className="min-w-0 flex-1 text-note text-muted-foreground tabular-nums">
          {files.length} of {count(found.length, "file")} shown
        </span>
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            setMost(most + MOST);
          }}
        >
          Show more
        </Button>
      </div>
    </>
  );
}

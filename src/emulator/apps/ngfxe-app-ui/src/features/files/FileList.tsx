// SPDX-License-Identifier: MPL-2.0
// The files of a place: its folders first (in *All files*), then a row a file: its check box, its thumbnail and two lines of
// words (the row opens its preview), its Delete… where the phone deletes it, and its Save. The rows are one stop for the
// keyboard's Tab, as a list is: the arrows, Home and End move between them, Enter opens, Space chooses, Ctrl+A (⌘A)
// chooses them all. In *Apps and games* a row is an app, with its own icon, its maker and its version.

import { CheckIcon, ChevronRightIcon, FolderIcon, SaveIcon, Trash2Icon } from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";

import { badgesOf, MarkBadges, rowFacts, Thumb } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Checkbox } from "@ngfxe/ui-kit/components/checkbox";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Skeleton } from "@ngfxe/ui-kit/components/form";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { List, LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { count, formatSize } from "@ngfxe/ui-kit/format";
import { cn } from "@ngfxe/ui-kit/utils";

import type { PhoneFile } from "../../core/types";
import { idsOf, type Listed } from "../../model/files/apps";
import { appsAt, fileMark, folderFact, noneAt, type FolderRow } from "../../model/files/listing";
import { searches } from "../../model/files/order";
import { appFacts, listingWords, NOTHING_FOUND, saveWords } from "../../model/files/words";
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

/** A row's words in two lines: its name, and under it its badges and facts, each whole: one that has no room is left out (it
 *  wraps to a line out of sight). The opened file has them all. */
function Words({ name, marks = [], facts }: { name: string; marks?: PhoneFile["marks"]; facts: readonly string[] }) {
  const badges = badgesOf(marks).length > 0;
  return (
    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
      <span className="truncate text-body font-strong text-foreground" title={name} dir="auto">
        {name}
      </span>
      <span className="flex h-badge min-w-0 flex-wrap items-center gap-y-2 overflow-hidden text-note text-muted-foreground tabular-nums">
        {badges ? (
          <span className="flex shrink-0 gap-1 pr-2">
            <MarkBadges marks={marks} />
          </span>
        ) : null}
        {facts.map((x, i) => (
          <span key={x} className="flex h-badge max-w-full min-w-0 items-center whitespace-pre">
            {i === 0 ? null : <span aria-hidden="true"> · </span>}
            <span className="truncate">{x}</span>
          </span>
        ))}
      </span>
    </span>
  );
}

function Folder({ folder, tabbable, onOpen }: { folder: FolderRow; tabbable: boolean; onOpen: () => void }) {
  return (
    <li className={cn("flex items-center gap-1 py-1 pr-1.5 pl-1", CLEAR, LIST_ROW_LINE)} data-folder={folder.name}>
      <button type="button" className={OPENS} data-row="" tabIndex={tabbable ? 0 : -1} onClick={onOpen}>
        <span
          aria-hidden="true"
          className="flex size-finger shrink-0 items-center justify-center rounded-md bg-tint text-muted-foreground"
        >
          <FolderIcon className="size-icon" />
        </span>
        <Words name={folder.name} facts={[count(folder.files, "file"), formatSize(folder.bytes)]} />
        <ChevronRightIcon aria-hidden="true" className="size-icon-xs shrink-0 text-muted-foreground" />
      </button>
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
  const below = f.place.at === "folder" ? file.folder.slice(f.place.path.length).join(" › ") : "";
  const facts =
    file.app === undefined
      ? [...(below === "" ? [] : [below]), ...rowFacts(file, formatSize, folder === null ? [] : [folder])]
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
        <Words name={name} marks={file.marks} facts={facts} />
      </button>
      {f.deletes && file.held !== undefined ? (
        <Tip tip="Delete…">
          <Button
            variant="ghost"
            size="icon-sm"
            tabIndex={stop}
            aria-label={`Delete…: ${name}`}
            disabled={f.busy !== null}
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
          disabled={f.busy !== null && !saving}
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

export function FileList({ f, onOpen }: { f: Files; onOpen: (file: PhoneFile) => void }) {
  const box = useRef<HTMLUListElement>(null);
  // the row the keyboard stops at: the last it was on, wherever that is now
  const [stop, setStop] = useState<string | null>(null);
  const { folders, files } = f.listing;
  const rows = folders.length + files.length;
  if (!f.ready) return <Waiting f={f} />;
  if (rows === 0)
    return searches(f.words) ? (
      <NothingFound f={f} />
    ) : f.marked && !f.prebuilt ? (
      <OnlyPrebuilt f={f} />
    ) : (
      <Empty variant="row" data-files-none="">
        {noneAt(f.place)}
      </Empty>
    );
  const keys = [...folders.map((x) => folderKey(x.name)), ...files.map((x) => x.id)];
  const at = Math.max(0, stop === null ? 0 : keys.indexOf(stop));
  const chooseAll = () => {
    f.choose(new Set(files.map(fileMark)));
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
  return (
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
            tabbable={i === at}
            onOpen={() => {
              f.go({ at: "folder", path: x.path });
            }}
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
}

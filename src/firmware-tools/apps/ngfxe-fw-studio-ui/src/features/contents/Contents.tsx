// SPDX-License-Identifier: MPL-2.0
// What a phone's flash image holds: its files (by folder, with the chosen one's preview beside them where the view has
// the room), the deleted ones struck through among them, and its permanent memory's records.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useStore } from "zustand";

import type { PhoneFile, PhoneFiles, SelectionView } from "@ngfxe/fw-studio-client";
import { KindIcon, kindWords, MarkBadges, phoneTime } from "@ngfxe/preview";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { SearchField } from "@ngfxe/ui-kit/components/search-field";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { cn } from "@ngfxe/ui-kit/utils";

import { human } from "../../model/format";
import { fileItems, fileOf, holdsWords, memoriesOf, scopeOf, type FileItem, type Shown } from "../../model/phone";
import type { StudioStore } from "../../store/store";
import { Waiting } from "../views";
import { Chip } from "./Chip";
import { FilePane } from "./FilePane";
import { Records } from "./Records";
import { FEW_ROWS, Rows } from "./Rows";
import { SaveAll } from "./SaveAll";

/** The view has room for the chosen file beside the list from this width, CSS pixels. */
const BESIDE = 600;
/** A list narrower than this is two lines a row, its name, then what it is: with the kind in a column of its own, and
 *  without it (beside the chosen file). */
const TWO_LINES = { alone: 620, beside: 480 };

/** The files' columns: the name's width what the others leave. */
const COLUMNS = "grid w-full grid-cols-[minmax(0,1fr)_8.5rem_5rem_9rem] items-center gap-3";

function FileRow({ file, lines, beside, chosen }: { file: PhoneFile; lines: 1 | 2; beside: boolean; chosen: boolean }) {
  const date = phoneTime(file.time) ?? "";
  // on the chosen row's fill every word is in the text's colour, as in the explorer
  const quiet = chosen ? "text-foreground" : "text-muted-foreground";
  const name = (
    <span className={cn("min-w-0 truncate", file.marks.includes("deleted") && "line-through")} title={file.name}>
      {file.name}
    </span>
  );
  if (lines === 2)
    return (
      <span role="gridcell" className="flex min-w-0 flex-1 items-center gap-3">
        <KindIcon kind={file.kind} className={cn("size-icon shrink-0", quiet)} />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-2">
            {name}
            <MarkBadges marks={file.marks} filled={chosen} />
          </span>
          <span className={cn("truncate text-note tabular-nums", quiet)}>
            {[kindWords(file.kind), human(file.size), date].filter((x) => x !== "").join(" · ")}
          </span>
        </span>
      </span>
    );
  return (
    <span className={cn(COLUMNS, beside && "grid-cols-[minmax(0,1fr)_5rem_9rem]")}>
      <span role="gridcell" className="flex min-w-0 items-center gap-2">
        <KindIcon kind={file.kind} className={cn("size-icon-sm shrink-0", quiet)} />
        {name}
        <MarkBadges marks={file.marks} filled={chosen} />
      </span>
      {beside ? null : (
        <span role="gridcell" className={cn("truncate", quiet)}>
          {file.kind === "unknown" ? "Unknown" : kindWords(file.kind)}
        </span>
      )}
      <span role="gridcell" className="text-right tabular-nums">
        {human(file.size)}
      </span>
      <span role="gridcell" className={cn("truncate tabular-nums", quiet)}>
        {date}
      </span>
    </span>
  );
}

/** The list's and the pane's widths, from the box they share (0 until it is laid out). */
function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const look = () => {
      setWidth(el.clientWidth);
    };
    look();
    const sized = typeof ResizeObserver === "function" ? new ResizeObserver(look) : null;
    sized?.observe(el);
    return () => sized?.disconnect();
  }, []);
  return { ref, width };
}

function Files({ store, s, files }: { store: StudioStore; s: SelectionView; files: PhoneFiles }) {
  const [filter, setFilter] = useState("");
  const [shown, setShown] = useState<Shown>({ deleted: true, older: false });
  const [saving, setSaving] = useState(false);
  const [scope, setScope] = useState<string | null>(null);
  const { ref, width } = useWidth();
  const now = scopeOf(scope, s, files);
  if (now !== scope) setScope(now);
  const file = fileOf(files, s.path);
  const items = fileItems(files.files, now, filter, shown, file?.path ?? null, memoriesOf(files));
  const chosen = items.findIndex((i) => "file" in i && i.file.path === file?.path);
  const beside = width >= BESIDE && file !== null;
  // the list's own width, the pane's room taken
  const list = beside ? width * 0.6 : width;
  const lines = list > 0 && list < (beside ? TWO_LINES.beside : TWO_LINES.alone) ? 2 : 1;
  const open = (i: FileItem) => {
    if ("file" in i) store.getState().setTab("preview");
  };
  return (
    <div className="flex flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <SearchField
          size="sm"
          className="min-w-40 flex-1 @xl:max-w-72"
          aria-label="Filter the files"
          placeholder="Filter"
          clearLabel="Clear the filter"
          value={filter}
          onValueChange={setFilter}
        />
        <Chip
          words="Deleted"
          count={files.deleted}
          on={shown.deleted}
          onChange={(deleted) => {
            setShown({ ...shown, deleted });
          }}
        />
        <Chip
          words="Older copies"
          count={files.older}
          on={shown.older}
          onChange={(older) => {
            setShown({ ...shown, older });
          }}
        />
        <Button
          size="sm"
          variant="outline"
          className="ml-auto"
          disabled={files.files.length === 0}
          onClick={() => {
            setSaving(true);
          }}
        >
          Save all…
        </Button>
      </div>
      {/* the room the view has left, whatever the list holds; a few rows at least, the view scrolling round them */}
      <div ref={ref} className="flex flex-1 gap-4 contain-size" style={{ minHeight: FEW_ROWS }}>
        {items.length === 0 ? (
          <div className="flex-1">
            <Empty variant="row">{filter.trim() === "" ? "No files here." : "No file matches the filter."}</Empty>
          </div>
        ) : (
          <Rows
            label="Files"
            items={items}
            height={lines === 2 ? 48 : 32}
            chosen={chosen}
            keyOf={(i) => ("file" in i ? i.file.path : i.key)}
            choosable={(i) => "file" in i}
            onChoose={(i) => {
              if (!("file" in i)) return;
              store.getState().send({ type: "select", path: i.file.path, region: null });
              // with no room beside the list, the file has the view to itself
              if (width > 0 && width < BESIDE) open(i);
            }}
            onOpen={open}
          >
            {(i, on) =>
              "file" in i ? (
                <FileRow file={i.file} lines={lines} beside={beside} chosen={on} />
              ) : (
                <span role="gridcell" className="flex min-w-0 flex-1 items-baseline gap-2">
                  <span className="truncate text-note font-strong text-muted-foreground">{i.folder}</span>
                  <span className="text-note text-muted-foreground tabular-nums">{i.files}</span>
                </span>
              )
            }
          </Rows>
        )}
        {beside ? (
          <div className="w-2/5 shrink-0 overflow-y-auto pr-1">
            <FilePane store={store} file={file} />
          </div>
        ) : null}
      </div>
      <SaveAll
        files={files}
        open={saving}
        onClose={() => {
          setSaving(false);
        }}
        onSave={(prebuilt) => {
          store.getState().send({ type: "save_all", prebuilt });
        }}
      />
    </div>
  );
}

/** *Compare with…*: the other phones' flash images open, one of them held against this one; nothing where this is the only
 *  phone. */
function CompareWith({ store, image, files }: { store: StudioStore; image: string; files: PhoneFiles }) {
  const images = useStore(store, (s) => s.images);
  const own = [image, ...memoriesOf(files)];
  const others = images.filter((i) => !own.includes(i.path));
  if (others.length === 0) return null;
  return (
    <div className="ml-auto">
      <Menu>
        <MenuTrigger>
          <Button size="sm" variant="outline">
            Compare with…
          </Button>
        </MenuTrigger>
        <MenuContent title="Compare with">
          {others.map((i) => (
            <MenuItem
              key={i.path}
              onSelect={() => {
                store.getState().startCompare(i.path, image);
              }}
            >
              {i.name}
            </MenuItem>
          ))}
        </MenuContent>
      </Menu>
    </div>
  );
}

export function Contents({ store }: { store: StudioStore }) {
  const s = useStore(store, (st) => st.selection);
  const files = useStore(store, (st) => st.files);
  const shown = useStore(store, (st) => st.contents);
  const image = s?.image ?? null;
  const inRecords = image !== null && s?.path.startsWith(`${image}!/@pmm`) === true;
  const inFiles =
    image !== null && (s?.path.startsWith(`${image}!/@fm`) === true || s?.path.startsWith(`${image}!/@cnt`) === true);
  // the tree's choice decides where it is in one of the two
  useEffect(() => {
    if (inRecords) store.getState().setContents("records");
    else if (inFiles) store.getState().setContents("files");
  }, [store, inRecords, inFiles, s?.path]);
  if (s === null || image === null)
    return <p className="text-body text-muted-foreground">Select a phone's flash image or something in it.</p>;
  const f = files.value;
  return (
    <div className="flex flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Segmented
          width="fit"
          aria-label="Contents"
          value={shown}
          onValueChange={(v) => {
            store.getState().setContents(v === "records" ? "records" : "files");
          }}
        >
          <SegmentedItem value="files">Files</SegmentedItem>
          <SegmentedItem value="records">Records</SegmentedItem>
        </Segmented>
        {f ? (
          <>
            {shown === "files" ? (
              <span className="text-body text-muted-foreground tabular-nums">{holdsWords(f)}</span>
            ) : null}
            {f.at_rest ? (
              <Badge size="note" variant="success">
                {f.verdict}
              </Badge>
            ) : (
              // a sentence: it takes the lines it needs
              <span className="text-body text-warning">{f.verdict}</span>
            )}
            <CompareWith store={store} image={image} files={f} />
          </>
        ) : null}
      </div>
      {f?.missing === undefined ? null : <Callout variant="info">{f.missing}</Callout>}
      {shown === "records" ? (
        <Records store={store} s={s} />
      ) : files.state === "failed" ? (
        <p className="text-body text-destructive">{`The files could not be read: ${files.error?.message ?? ""}`}</p>
      ) : !f ? (
        <Waiting text="Reading the files…" />
      ) : (
        <Files key={image} store={store} s={s} files={f} />
      )}
    </div>
  );
}

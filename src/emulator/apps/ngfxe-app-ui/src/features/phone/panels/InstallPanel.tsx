// SPDX-License-Identifier: MPL-2.0
// The card beside the running phone: the files that go to it, dropped on it or picked with *Phone › Install content…*,
// each installed the way it would install by cable, and those it sent to the PC (`Received.tsx`). Never over its keys or
// screens (`../stage/StageArea.tsx` lays the phone out in the room it leaves): the person presses the phone's keys
// meanwhile.
//
// The file at work, or the one that waits for its person, stands over the list and doesn't scroll away. In the list are
// the others in groups by where they stand (`../../../model/content/queue.ts`), each with its count and the one button
// for all of it; a group without a file isn't there. One file alone has no list. Every row is alike, whichever way its
// file goes (`QueueRow.tsx`).
//
// `at`: where the card stands. `column`, at the stage's right, as tall as it needs. `band`, at the foot of an upright
// phone's window: as tall in every state, so the phone above it keeps one size while the card is open. `low`, beside the
// phone on a turned phone's window, which has room for a row or two: all under its head scrolls as one.

import { FileUpIcon, XIcon } from "lucide-react";
import { useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

import { Thumbs } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { List } from "@ngfxe/ui-kit/components/list";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";

import type { ItemView, ReceivedFile } from "../../../core/types";
import { howItComes, queueWords } from "../../../model/content/came";
import { cancelCmds, DONE, hintsAbove, NOT_SENT, sorted, WAITING } from "../../../model/content/queue";
import { says } from "../../../model/content/says";
import { filesDrop } from "../../../model/library/words";
import { choosesWay, sendVia } from "../../../store/content";
import { useApp, useAppStore, useCore } from "../../../store/context";
import { ItemRow } from "./ItemRow";
import { QueueHead } from "./QueueHead";
import { useGutter, useKeptFocus, useQueueSaid, useSight } from "./queueSight";
import { Received } from "./Received";
import { SendBy } from "./SendBy";

const ADD = "Add files…";

/** The band's height, one for every state: a phone with ways to choose from has the chooser's more. */
const BAND_HEIGHT = { ways: 408, plain: 340 } as const;

/** A group of the queue: its heading, its rows. */
function Group({
  words,
  items,
  opened,
  button,
  row,
}: {
  words: string;
  items: readonly ItemView[];
  opened: string | number | null;
  button: ReactNode;
  row: (item: ItemView) => ReactNode;
}) {
  if (items.length === 0) return null;
  return (
    <section className="flex shrink-0 flex-col gap-1" aria-label={words} data-group={words}>
      <QueueHead words={words} count={items.length} button={button} open={items.some((i) => i.id === opened)} />
      <List asChild>
        <ol>{items.map(row)}</ol>
      </List>
    </section>
  );
}

const NO_ITEMS: readonly ItemView[] = [];
const NO_FILES: readonly ReceivedFile[] = [];

/** Escape on a row takes back what a press on it began: a row that asks keeps its file, an open one closes. */
function onRowEscape(e: KeyboardEvent) {
  const row = (e.target as Element).closest("[data-queue-row]");
  if (e.key !== "Escape" || row === null) return;
  const opener = row.querySelector<HTMLElement>('[data-open-row][aria-expanded="true"]');
  const back = row.querySelector<HTMLElement>("[data-keep-came]") ?? opener;
  if (back === null) return;
  e.preventDefault();
  e.stopPropagation();
  if (back === opener) opener.focus();
  back.click();
}

export function InstallPanel({ at = "column" }: { at?: "column" | "band" | "low" }) {
  const store = useAppStore();
  const content = useApp((s) => s.content);
  const phone = useApp((s) => s.phone);
  const saving = useApp((s) => s.phoneFiles[""]?.busy != null);
  const { pictures } = useCore();
  const thumbs = useMemo(
    () => new Thumbs({ bytes: (f) => store.getState().fileBytes("", f.id), decoder: pictures?.decode ?? null }),
    [store, pictures],
  );
  // one row open, one that asks: each by its item's number or its file's id
  const [opened, setOpened] = useState<string | number | null>(null);
  const [asked, setAsked] = useState<string | null>(null);
  const items = content.view?.items ?? NO_ITEMS;
  const files = content.came?.files ?? NO_FILES;
  const { now, notSent, waiting, done } = useMemo(() => sorted(items), [items]);
  const above = useMemo(() => hintsAbove(done, now), [done, now]);
  const low = at === "low";
  const box = useRef<HTMLElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const theirs = now !== null && says(now).tone === "step" ? now.id : null;
  const { added, arrived } = content;
  const { lit, litCame, hands } = useSight({ list, items, files, added, arrived, theirs, opened, asked, low });
  const said = useQueueSaid(items, added);
  const onClickCapture = useKeptFocus(box, content, saving, asked);
  useGutter(list, content);
  if (!content.open) return null;

  const act = store.getState;
  const ways = phone?.face.send_ways ?? [];
  const chosen = phone ? sendVia(phone.options.send_by, ways) : null;
  const title = queueWords(content.came);
  const row = (item: ItemView, atWork = false) => (
    <ItemRow
      key={item.id}
      item={item}
      ways={ways}
      chosen={chosen}
      thumbs={thumbs}
      now={atWork}
      above={!atWork && above.has(item.id)}
      open={opened === item.id}
      onOpen={setOpened}
      lit={!atWork && lit.has(item.id)}
    />
  );
  const listRow = (item: ItemView) => row(item);
  // off the list one by one: the core's own clear takes every group's
  const clear = (words: string, which: readonly ItemView[]) => (
    <Button
      variant="ghost"
      size="xs"
      aria-label={`Clear: ${words}`}
      data-clear-group=""
      onClick={() => {
        for (const i of which) act().contentCommand({ op: "remove", item: i.id });
      }}
    >
      Clear
    </Button>
  );
  const atWork =
    now === null ? null : (
      <List asChild className="shrink-0">
        <ol data-queue-now="">{row(now, true)}</ol>
      </List>
    );
  const others = files.length > 0 || notSent.length + waiting.length + done.length > 0;
  // on an upright phone's window a row that opens in the list has its room
  const rowOpen = files.some((f) => f.id === opened) || items.some((i) => i !== now && i.id === opened);
  const sendBy =
    choosesWay(ways) && !(at === "band" && rowOpen) ? <SendBy ways={ways} chosen={chosen} view={content.view} /> : null;
  const foot =
    content.reading !== null ? (
      <span className="flex shrink-0 items-center gap-2 text-body" role="status" data-reading="">
        <Spinner size="body" className="shrink-0" />
        <span className="min-w-0 truncate">Reading {content.reading}…</span>
      </span>
    ) : items.length === 0 && files.length === 0 ? (
      <>
        <Empty variant="row">
          {at === "column" && filesDrop()
            ? "Drop files on the phone, or add them here."
            : "Add files to send them to the phone."}
        </Empty>
        {content.came === null ? null : (
          <span className="text-note text-muted-foreground" data-how-it-comes="">
            {howItComes(content.came.pc)}
          </span>
        )}
      </>
    ) : null;
  // the list reaches the card's foot, so a row cut there says that there is more
  const toFoot = low || foot === null;
  return (
    <aside
      ref={box}
      className={cn(
        FLOATING,
        "pointer-events-auto relative flex min-h-0 w-full shrink flex-col gap-3 p-3 phone:gap-2 phone:p-2",
        at !== "band" && "max-h-[min(100%,560px)]",
        // on a turned phone each line counts
        low && "phone:gap-1",
      )}
      style={at === "band" ? { height: `${String(BAND_HEIGHT[choosesWay(ways) ? "ways" : "plain"])}px` } : undefined}
      aria-label={title}
      data-install-panel=""
      data-toast-clear=""
      onClickCapture={onClickCapture}
      onKeyDown={onRowEscape}
    >
      <header className="flex shrink-0 items-center gap-2 phone:gap-1">
        <h2 className="mr-auto min-w-0 truncate font-heading text-section-title font-semibold">{title}</h2>
        <Button
          variant="outline"
          size="xs"
          aria-label={ADD}
          onClick={() => {
            act().pick("content");
          }}
        >
          {/* the heading is whole on a phone's window, down to 360 px across */}
          {at === "column" ? <FileUpIcon /> : null}
          {low ? "Add…" : ADD}
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Close"
          title="Close"
          onClick={() => {
            act().showContent(false);
          }}
        >
          <XIcon />
        </Button>
      </header>
      {low ? null : sendBy}
      {low ? null : atWork}
      {others || low ? (
        <div
          ref={list}
          className={cn(
            "-mx-3 min-h-0 flex-1 scroll-gutter scroll-down phone:-mx-2",
            // the keyboard's focus comes into sight clear of the heading that stays, its ring whole
            "scroll-pt-12 scroll-pb-2",
            toFoot && "-mb-3 phone:-mb-2",
          )}
          data-install-list=""
          {...hands}
        >
          <div
            // clipped at its sides: the room a finger has round a button at a row's end would let the list move sideways
            className={cn(
              "flex flex-col gap-3 overflow-x-clip pl-3 phone:gap-2 phone:pl-2",
              low ? "pb-1 phone:gap-1.5" : toFoot && "pb-3 phone:pb-2",
            )}
            // a scrollbar stands in the card's own room at its side, so the rows end where the head does
            style={{ paddingRight: `max(0px, ${at === "column" ? "0.75rem" : "0.5rem"} - var(--gutter, 0px))` }}
          >
            {low ? sendBy : null}
            {low ? atWork : null}
            <Received thumbs={thumbs} lit={litCame} opened={opened} onOpen={setOpened} asked={asked} onAsk={setAsked} />
            <Group words={NOT_SENT} items={notSent} opened={opened} button={clear(NOT_SENT, notSent)} row={listRow} />
            <Group
              words={WAITING}
              items={waiting}
              opened={opened}
              button={
                // those under this heading: the file over the list has its own ×
                <Button
                  variant="ghost"
                  size="xs"
                  data-cancel-all=""
                  onClick={() => {
                    for (const cmd of waiting.flatMap(cancelCmds)) act().contentCommand(cmd);
                  }}
                >
                  Cancel all
                </Button>
              }
              row={listRow}
            />
            <Group words={DONE} items={done} opened={opened} button={clear(DONE, done)} row={listRow} />
            {low ? foot : null}
          </div>
        </div>
      ) : null}
      {low ? null : foot}
      <span className="sr-only" aria-live="polite" data-queue-said="">
        {said}
      </span>
    </aside>
  );
}

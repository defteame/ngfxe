// SPDX-License-Identifier: MPL-2.0
// The phone's install queue: the files dropped on the phone or picked with *Phone › Install content…*, each installed
// the way it would install by cable: its route (the build's first for its kind, or the person's choice where there are
// more), its state, progress and the phone's words, with Cancel (and Cancel all) while it waits or is sent, Install
// again, Clear and Clear finished once it ended. A card beside the phone, never over its keys or screens
// (`../stage/StageArea.tsx` lays the phone out in the room it leaves): the person presses the phone's keys meanwhile, so
// the file that waits for them stands first, their step set apart, and after it those that did not go.
//
// On an upright phone's window (`band`) the card is as tall in every state, empty or with any number of files either
// way, so the phone above it keeps one size while the card is open: one file is open, the others a line each.

import {
  BanIcon,
  CheckCircle2Icon,
  FileUpIcon,
  PackageIcon,
  RefreshCwIcon,
  SmartphoneIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { LIST_ROW_LINE, List, ListButton } from "@ngfxe/ui-kit/components/list";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Callout, Label, Progress, Spinner } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import type { ItemView, QueueCmd, Via } from "../../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { brief, inTurn, isApp, kindOf, percent, says, type Says } from "../../../model/content/says";
import { FROM_THE_PHONE, howItComes, isHere, queueWords } from "../../../model/content/came";
import {
  cancellable,
  choosesWay,
  EACH_OWN,
  ended,
  firstWords,
  otherWayWords,
  sendVia,
  stepStands,
  VIA_WORDS,
} from "../../../store/content";
import { useApp, useAppStore } from "../../../store/context";
import { Received } from "./Received";
import { SaveAllCame } from "./SaveAllCame";

/** Each tone's colour of the line that says where the item stands. */
const TONES = {
  quiet: "text-foreground",
  step: "font-medium text-foreground",
  good: "font-medium text-success",
  warn: "font-medium text-warning",
  bad: "font-medium text-destructive",
} as const;

/** Where the item stands: the line, the person's step on the phone set apart, a bar while it is sent. */
function Standing({ item, says: s }: { item: ItemView; says: Says }) {
  const p = percent(item);
  if (s.step !== undefined)
    return (
      <Callout variant="primary" icon={<SmartphoneIcon aria-hidden="true" />} data-phone-step="">
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="text-note text-muted-foreground">{s.line}</span>
          <span className="font-medium">
            {s.step}
            {s.code === undefined ? null : (
              <>
                {" "}
                <span className="font-mono select-text" data-phone-code="">
                  {s.code}
                </span>
              </>
            )}
          </span>
        </span>
      </Callout>
    );
  const busy = BUSY.has(item.stage.stage) || item.stage.stage === "waiting_phone";
  return (
    <>
      <span className={cn("flex items-start gap-2 text-body", TONES[s.tone])}>
        {busy ? <Spinner size="body" className="mt-0.5 shrink-0" /> : null}
        {s.line}
      </span>
      {item.stage.stage === "sending" && p !== null ? <Progress value={p} aria-label={`${item.title}: sent`} /> : null}
    </>
  );
}

/** The stages the PC works in, a ring turning beside their words (a bar shows what is being sent). */
const BUSY: ReadonlySet<ItemView["stage"]["stage"]> = new Set(["connecting", "cancelling"]);

/** How an open item stands in the card: by itself with its facts (`whole`); the card's one file on a phone's window,
 *  its buttons at the card's foot (`only`); the open one of several there, its name alone over its state (`first`). */
type Place = "whole" | "only" | "first";
/** The file's facts give way to the person's step where the card is low: beside the phone on a turned phone's window. */
const FACTS: Readonly<Record<Place, string>> = { whole: "phone:hidden", only: "", first: "hidden" };

function Item({ item, chosen, place }: { item: ItemView; chosen: Via | null; place: Place }) {
  const store = useAppStore();
  const act = store.getState;
  const done = ended(item);
  const stage = item.stage.stage;
  const running = !done && stage !== "checked";
  const route = item.route === null ? undefined : item.routes[item.route];
  // the file's own name where the item is called otherwise (a program by its own name)
  const file = item.files.length === 1 && item.files[0] !== item.title ? `${item.files[0] ?? ""} · ` : "";
  const said = says(item);
  // a line with nothing under it shares its row with the buttons
  const alone = place === "whole" && said.step === undefined && said.note === undefined;
  const command = (cmd: QueueCmd) => () => {
    act().contentCommand(cmd);
  };
  return (
    <li
      className={cn("flex flex-col gap-2 px-row-x py-2.5", LIST_ROW_LINE, place === "only" && "min-h-0 flex-1")}
      data-item={item.id}
      data-stage={stage}
      data-says={said.tone}
    >
      <div className="flex shrink-0 items-start gap-2.5">
        <span
          className={cn(
            "mt-0.5 grid size-control-sm shrink-0 place-items-center rounded-md bg-muted text-muted-foreground",
            FACTS[place],
          )}
        >
          {said.tone === "good" ? (
            <CheckCircle2Icon className="size-icon-sm text-success" aria-hidden="true" />
          ) : (
            <PackageIcon className="size-icon-sm" aria-hidden="true" />
          )}
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="truncate text-body font-medium" title={item.title}>
            {item.title}
          </span>
          <span className={cn("text-note text-muted-foreground tabular-nums", FACTS[place])}>
            {file}
            {kindOf(item.kind)}
            {/* a card written into Contacts sends no file */}
            {item.bytes === 0 ? null : (
              <>
                {" · "}
                <span title={formatBytes(item.bytes)}>{formatSize(item.bytes)}</span>
              </>
            )}
          </span>
        </div>
      </div>
      <div
        className={cn("flex flex-col gap-2 empty:hidden", place === "only" && "min-h-0 flex-1 overflow-auto")}
        {...(alone ? {} : { "data-standing": "" })}
      >
        {item.routes.length > 1 && !running ? (
          <NativeSelect
            size="sm"
            wrapperClassName="w-full"
            aria-label={`How ${item.title} goes to the phone`}
            value={item.route ?? 0}
            onChange={(e) => {
              act().contentCommand({ op: "route", item: item.id, route: Number(e.target.value) });
            }}
          >
            {item.routes.map((r, k) => (
              <NativeSelectOption key={r.words} value={k}>
                {r.words}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        ) : route && route.words !== "" ? (
          <span className="text-note text-muted-foreground">{route.words}</span>
        ) : null}
        {/* the way chosen does not take its kind: the one it goes by, said */}
        {otherWayWords(item, chosen) === null ? null : (
          <span className="text-note text-muted-foreground" data-other-way="">
            {otherWayWords(item, chosen)}
          </span>
        )}
        {item.warnings.map((w) => (
          <span key={w} className="text-note text-warning">
            {w}
          </span>
        ))}
        {alone ? null : (
          <div className="flex flex-col gap-2" role="status">
            <Standing item={item} says={said} />
          </div>
        )}
      </div>
      <div className="flex shrink-0 flex-wrap items-center justify-end gap-x-2 gap-y-1">
        {alone ? (
          <div className="min-w-40 flex-1" role="status">
            <Standing item={item} says={said} />
          </div>
        ) : (
          <span
            className="min-w-40 flex-1 text-note text-muted-foreground tabular-nums"
            // read out after the line it belongs to; the bytes going out are not
            aria-live={stage === "sending" ? "off" : "polite"}
          >
            {said.note}
          </span>
        )}
        <div className="-mr-2 flex flex-wrap justify-end gap-1">
          {/* waiting or being sent: cancelled, what the phone took of it taken back; the queue goes on */}
          {cancellable(item) ? (
            <Button variant="ghost" size="xs" data-cancel-item="" onClick={command({ op: "cancel", item: item.id })}>
              <BanIcon /> Cancel
            </Button>
          ) : null}
          {/* a name the phone has: nothing is written until one of the two is chosen */}
          {stage === "name_taken" ? (
            <>
              <Button variant="outline" size="xs" onClick={command({ op: "name", item: item.id, replace: true })}>
                Replace
              </Button>
              <Button variant="outline" size="xs" onClick={command({ op: "name", item: item.id, replace: false })}>
                Keep both
              </Button>
            </>
          ) : null}
          {done ? (
            <Button variant="ghost" size="xs" onClick={command({ op: "remove", item: item.id })}>
              <Trash2Icon /> Clear
            </Button>
          ) : null}
          {done ? (
            <Button
              variant={said.tone === "good" ? "ghost" : "outline"}
              size="xs"
              onClick={command({ op: "retry", item: item.id })}
            >
              <RefreshCwIcon /> {stage === "installed" && isApp(item) ? "Install again" : "Send again"}
            </Button>
          ) : null}
        </div>
      </div>
    </li>
  );
}

/** An item that is not open: its name and its state, which opens it. */
function Line({ item, onOpen }: { item: ItemView; onOpen: () => void }) {
  return (
    <li className={LIST_ROW_LINE} data-item={item.id} data-stage={item.stage.stage}>
      <ListButton
        title={<span className="block truncate">{item.title}</span>}
        end={<span className="tabular-nums">{brief(item)}</span>}
        aria-expanded={false}
        onClick={onOpen}
      />
    </li>
  );
}

/** The band's height, one for every state: a phone with ways to choose from has the chooser's more. */
const BAND_HEIGHT = { ways: 396, plain: 332 } as const;

/** The install queue's panel while open (`content.open`): as wide as its place beside the phone (a column at the
 *  stage's right, or a band at its foot on an upright phone's window, `band`) and never taller; toasts keep clear of
 *  it. */
export function InstallPanel({ band = false }: { band?: boolean }) {
  const store = useAppStore();
  const content = useApp((s) => s.content);
  const phone = useApp((s) => s.phone);
  const id = useId();
  const items = content.view?.items ?? [];
  // the file at work or waiting for the person; one opened by hand stays open until another's turn comes
  const turn = inTurn(items);
  const [picked, setPicked] = useState<{ item: number; turn: number | null } | null>(null);
  const byHand = picked !== null && picked.turn === turn ? items.find((i) => i.id === picked.item) : undefined;
  const open = byHand ?? items.find((i) => i.id === turn);
  // the person's turn stands first, and the list goes back to its top for it
  const theirs = open !== undefined && says(open).tone === "step" ? open.id : null;
  const came = content.came?.files.length ?? 0;
  // those that can be saved: not one still coming, broken off or not kept
  const here = content.came?.files.filter(isHere).length ?? 0;
  const first = band ? open : items.find((i) => i.id === theirs);
  // then those that did not go, so that none ends out of view
  const rest = items.filter((i) => i !== first);
  const bad = rest.filter((i) => i.stage.stage === "refused");
  const ordered = [...(first ? [first] : []), ...bad, ...rest.filter((i) => !bad.includes(i))];
  const refused = items.filter((i) => i.stage.stage === "refused").length;
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (theirs !== null && list.current) list.current.scrollTop = 0;
  }, [theirs]);
  // so does one more that did not go
  const known = useRef(0);
  useEffect(() => {
    if (refused > known.current && list.current) list.current.scrollTop = 0;
    known.current = refused;
  }, [refused]);
  // so does what the phone sends, unless the person is at a step
  useEffect(() => {
    if (came > 0 && list.current) list.current.scrollTop = 0;
  }, [came]);
  if (!content.open) return null;
  const act = store.getState;
  // Send by: the ways the phone takes content by, chosen before anything is sent, kept with the phone
  const ways = phone?.face.send_ways ?? [];
  const chosen = phone ? sendVia(phone.options.send_by, ways) : null;
  const way = ways.find((w) => w.via === chosen);
  const before = stepStands(items, chosen, content.view?.on) ? (way?.before ?? []) : [];
  // what it doesn't take, before a file is there: from then on each file's own row says it
  const others = items.length === 0 ? (way?.others ?? []) : [];
  // nothing but files from the phone: the card is theirs
  const fromPhone = items.length === 0 && came > 0;
  const title = fromPhone ? FROM_THE_PHONE : queueWords(content.came);
  const only = band && items.length === 1 && came === 0;
  return (
    <aside
      className={cn(
        FLOATING,
        "pointer-events-auto flex min-h-0 w-full shrink flex-col gap-3 p-3",
        !band && "max-h-[min(100%,560px)]",
      )}
      style={band ? { height: `${String(BAND_HEIGHT[choosesWay(ways) ? "ways" : "plain"])}px` } : undefined}
      aria-label={title}
      data-install-panel=""
      data-toast-clear=""
    >
      <header className="flex shrink-0 items-center gap-2">
        <h2 className="font-heading text-section-title font-semibold">{title}</h2>
        <span className="mr-auto text-note whitespace-nowrap text-muted-foreground tabular-nums">
          {fromPhone
            ? here > 1
              ? `${String(here)} files`
              : null
            : items.length > 1
              ? `${String(items.length)} files`
              : null}
        </span>
        {fromPhone ? (
          <SaveAllCame />
        ) : (
          <Button
            variant="outline"
            size="xs"
            onClick={() => {
              act().pick("content");
            }}
          >
            <FileUpIcon /> Add files…
          </Button>
        )}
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
      {choosesWay(ways) && !fromPhone ? (
        <div className="flex shrink-0 flex-col gap-1.5" data-send-by="">
          <Label size="note" htmlFor={id}>
            Send by
          </Label>
          <NativeSelect
            id={id}
            size="sm"
            wrapperClassName="w-full"
            value={chosen ?? ""}
            onChange={(e) => {
              act().sendBy(e.target.value === "" ? null : (e.target.value as Via));
            }}
          >
            <NativeSelectOption value="">{EACH_OWN}</NativeSelectOption>
            {ways.map((w) => (
              <NativeSelectOption key={w.via} value={w.via}>
                {VIA_WORDS[w.via]}
              </NativeSelectOption>
            ))}
          </NativeSelect>
          {/* the person's step before anything goes by it (turning infrared on) */}
          {before.length > 0 ? (
            <span className="text-note text-warning" data-send-first="">
              {firstWords(before)}
            </span>
          ) : null}
          {others.map((o) => (
            <span key={o} className="text-note text-muted-foreground" data-send-others="">
              {o}
            </span>
          ))}
        </div>
      ) : null}
      {fromPhone ? (
        <div ref={list} className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto" data-install-list="">
          <Received headed />
        </div>
      ) : items.length === 0 ? (
        <>
          {content.reading === null ? (
            <Empty variant="row">Drop files on the phone, or add them here.</Empty>
          ) : (
            <span className="flex items-center gap-2 text-body" role="status" data-reading="">
              <Spinner size="body" className="shrink-0" />
              <span className="min-w-0 truncate">Reading {content.reading}…</span>
            </span>
          )}
          {content.came === null ? null : (
            <span className="text-note text-muted-foreground" data-how-it-comes="">
              {howItComes(content.came.pc)}
            </span>
          )}
        </>
      ) : (
        <div
          ref={list}
          className="flex min-h-0 flex-1 flex-col gap-2 overflow-x-hidden overflow-y-auto"
          data-install-list=""
        >
          {/* what came stands over the queue, but not over the person's turn */}
          {theirs === null ? <Received headed={false} /> : null}
          <List asChild className={only ? "flex-1" : "shrink-0"}>
            <ol>
              {ordered.map((i) =>
                band && i !== open ? (
                  <Line
                    key={i.id}
                    item={i}
                    onOpen={() => {
                      setPicked({ item: i.id, turn });
                    }}
                  />
                ) : (
                  <Item key={i.id} item={i} chosen={chosen} place={!band ? "whole" : only ? "only" : "first"} />
                ),
              )}
            </ol>
          </List>
          {/* one file has its own buttons: these are for several */}
          {items.length > 1 ? (
            <div className="flex flex-wrap justify-end gap-2">
              <Button
                variant="ghost"
                size="sm"
                disabled={!items.some(ended)}
                onClick={() => {
                  act().contentCommand({ op: "clear" });
                }}
              >
                Clear finished
              </Button>
              {/* everything waiting or being sent: the queue stops */}
              <Button
                variant="ghost"
                size="sm"
                data-cancel-all=""
                disabled={!items.some(cancellable)}
                onClick={() => {
                  act().contentCommand({ op: "cancel_all" });
                }}
              >
                Cancel all
              </Button>
            </div>
          ) : null}
          {theirs === null ? null : <Received headed={false} />}
        </div>
      )}
    </aside>
  );
}

// SPDX-License-Identifier: MPL-2.0
// *Synchronisation…* of a running phone: what the emulated operator's Sync service keeps, which the phone's own Sync
// program makes the same as its contacts and calendar: how the last synchronisation went, the contacts, the calendar,
// the to-dos and the notes, files added to them, and all of them saved. A long list shows its first rows until all are
// asked for; only the dialog's body scrolls. The phone stays in sight beside it: its own menu starts the synchronising, or,
// for a phone that synchronises with a computer, the button here.

import { CircleCheckIcon, CircleHelpIcon, FilePlusIcon, RefreshCwIcon, TriangleAlertIcon } from "lucide-react";
import { useId, useMemo, useRef, useState, type ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { List } from "@ngfxe/ui-kit/components/list";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { Contact } from "../../core/types";
import { contactsInOrder, eventsInOrder, NO_NAME, todosInOrder, wallTime } from "../../model/files/personal";
import { ADD_FILES } from "../../model/files/words";
import {
  keepsNothing,
  lastSync,
  pcGoes,
  SYNC_ACCEPT,
  SYNC_EMPTY,
  SYNC_FEW,
  SYNC_FIRST,
  SYNC_HOLDS,
  SYNC_REFUSED,
  SYNC_SHORT,
  SYNC_SETTINGS_IF,
  SYNC_SETTINGS_SEND,
  SYNC_START,
  SYNC_TITLE,
  syncFirst,
  synchroniseOver,
  syncGoes,
  syncOver,
  syncDeletions,
  syncDeletionsWhy,
  syncRefusedWhy,
  syncUnsure,
  syncUnsureSend,
  syncUnsureWhy,
  type SyncLine,
} from "../../model/messages/sync";
import { focusBack, NetworkNeeded } from "../phone";
import { useApp, useAppStore } from "../../store/context";
import { Avatar } from "./Avatar";
import { ContactCard } from "./ContactCard";
import { EntryRow } from "./EntryRow";
import { EventRow } from "./EventRow";
import { NoteRow } from "./NoteRow";
import { PersonRow } from "./PersonRow";
import { TodoRow } from "./TodoRow";

/** One of the lists under its name and how many it holds: its first rows, or all of them once asked for. */
function Part<T>({ name, all, row }: { name: string; all: readonly T[]; row: (one: T) => ReactNode }) {
  const [whole, setWhole] = useState(false);
  const id = useId();
  if (all.length === 0) return null;
  const long = all.length > SYNC_FEW;
  return (
    <section className="flex flex-col gap-1" aria-labelledby={id} data-sync-part={name}>
      <SectionHead
        titleId={id}
        actions={
          long ? (
            <Button
              variant="ghost"
              size="sm"
              pull="end"
              aria-expanded={whole}
              onClick={() => {
                setWhole(!whole);
              }}
            >
              {whole ? "Show fewer" : `Show all (${all.length})`}
            </Button>
          ) : undefined
        }
      >
        {name} ({all.length})
      </SectionHead>
      <List asChild>
        <ul aria-labelledby={id}>{(long && !whole ? all.slice(0, SYNC_FIRST) : all).map(row)}</ul>
      </List>
    </section>
  );
}

const MARK: Record<SyncLine["tone"], ReactNode> = {
  running: <Spinner size="note" />,
  done: <CircleCheckIcon aria-hidden="true" className="size-icon-sm text-success" />,
  stopped: <TriangleAlertIcon aria-hidden="true" className="size-icon-sm text-warning" />,
};

export function SyncDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "sync");
  const network = useApp((s) => s.phone?.options.network === true);
  const program = useApp((s) => s.phone?.face.abilities.sync);
  const face = useApp((s) => s.phone?.face);
  const way = face?.sync_way;
  const off = face?.sync_off;
  // no way to synchronise it: the dialog says why, and gives back what an earlier version kept
  const leftOut = off !== undefined && way === undefined;
  const powered = useApp((s) => s.phone?.status.powered !== false);
  const sync = useApp((s) => s.sync);
  const { kept, at } = sync;
  const [shown, setShown] = useState<Contact | null>(null);
  // what had the keyboard as it opened: this dialog is there only while it is open
  const [opener] = useState(() => document.activeElement);
  const input = useRef<HTMLInputElement>(null);
  const add = useRef<HTMLButtonElement>(null);
  const contacts = useMemo(() => contactsInOrder(kept.contacts), [kept]);
  const events = useMemo(() => eventsInOrder(kept.calendar.events), [kept]);
  const todos = useMemo(() => todosInOrder(kept.calendar.todos), [kept]);
  const line = leftOut ? null : lastSync(sync, face, at === null ? null : wallTime(at).slice(11, 16), powered);
  const goes = pcGoes(sync.pc);
  // the phone is made ready for its own Sync program, or has to restart for that
  const air = sync.pc.air === true && (goes || sync.pc.stage === "needs_restart");
  const nothing = keepsNothing(kept);
  const { over } = sync.pc;
  // its further links, while it is at none
  const also = air || sync.pc.stage === "needs_restart" || syncGoes(sync) ? [] : (face?.sync_also ?? []);
  return (
    <Dialog
      open={open}
      onClose={() => {
        store.getState().closeDialog();
      }}
      onCloseFocus={() => {
        focusBack(opener);
      }}
      beside
      grows={leftOut && nothing ? "form" : true}
      initialFocus={() => (network ? add.current : null)}
      title={SYNC_TITLE}
      {...(network || leftOut
        ? {
            description: (
              <>
                {leftOut ? off : SYNC_HOLDS}
                {off === undefined || leftOut ? null : ` ${off}`}
                {program === undefined || program === "no" ? null : ` ${SYNC_START}`}
                {program === "sent" || program === "sent_alone" ? (
                  <>
                    {" "}
                    {SYNC_SETTINGS_IF}{" "}
                    <TextLink asChild tone="action">
                      <button
                        type="button"
                        onClick={() => {
                          if (program === "sent_alone") store.getState().synchronise({ air: true });
                          else store.getState().phoneCommand({ cmd: "settings", what: "sync" });
                        }}
                      >
                        {SYNC_SETTINGS_SEND}
                      </button>
                    </TextLink>
                    .
                  </>
                ) : null}
              </>
            ),
          }
        : {})}
      {...(leftOut && nothing
        ? {}
        : {
            footer: (
              <>
                {leftOut ? null : (
                  <Button
                    ref={add}
                    variant="outline"
                    disabled={!network}
                    onClick={() => {
                      input.current?.click();
                    }}
                  >
                    <FilePlusIcon /> {ADD_FILES}
                  </Button>
                )}
                <Button
                  variant="outline"
                  disabled={nothing}
                  onClick={() => {
                    store.getState().saveSync();
                  }}
                >
                  Save all
                </Button>
              </>
            ),
          })}
    >
      {leftOut && nothing ? null : (
        <>
          <div className="flex flex-col gap-4">
            {leftOut ? null : <NetworkNeeded />}
            {way === undefined && !air ? null : (
              <div className="flex flex-col items-start gap-1.5">
                <Button
                  variant={goes ? "outline" : "default"}
                  disabled={!network || (sync.stage === "running" && !goes)}
                  onClick={() => {
                    if (goes) store.getState().stopSynchronise();
                    else {
                      const restart = sync.pc.stage === "needs_restart";
                      store.getState().synchronise({ restart, air, ...(restart && over ? { over } : {}) });
                    }
                  }}
                >
                  {goes ? (
                    "Cancel"
                  ) : (
                    <>
                      <RefreshCwIcon /> {syncOver(way?.via, sync.pc)}
                    </>
                  )}
                </Button>
                {way === undefined || air || syncGoes(sync) ? null : (
                  <p className="text-note text-muted-foreground">{syncFirst(way.before)}</p>
                )}
              </div>
            )}
            {also.map(({ via, before }) => (
              <div key={via} className="flex flex-col items-start gap-1.5">
                <Button
                  variant="outline"
                  disabled={!network}
                  onClick={() => {
                    store.getState().synchronise({ over: via });
                  }}
                >
                  <RefreshCwIcon /> {synchroniseOver(via)}
                </Button>
                <p className="text-note text-muted-foreground">{syncFirst(before)}</p>
              </div>
            ))}
            {/* always there, so what comes into it is said */}
            <p role="status" className="flex items-start gap-2 text-body empty:hidden" data-sync-line={line?.tone}>
              {line === null ? null : (
                <>
                  <span className="flex h-(--text-body--line-height) w-icon-sm shrink-0 items-center justify-center">
                    {line.tone === "done" && kept.refused.length + kept.deletions.length > 0
                      ? MARK.stopped
                      : MARK[line.tone]}
                  </span>
                  <span className="min-w-0 wrap-anywhere tabular-nums">{line.text}</span>
                </>
              )}
            </p>
            {kept.unsure.length === 0 || leftOut ? null : (
              <div className="flex flex-col items-start gap-1.5 *:data-sync-part:w-full" data-sync-unsure="">
                <Part
                  name={syncUnsure(kept.unsure.length)}
                  all={kept.unsure.map((name, k) => ({ name, k }))}
                  row={({ name, k }) => <EntryRow key={k} icon={CircleHelpIcon} text={name || NO_NAME} />}
                />
                <p className="text-note text-muted-foreground">{syncUnsureWhy(kept.unsure.length)}</p>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={!network || syncGoes(sync)}
                  onClick={() => {
                    store.getState().sendUnsure();
                  }}
                >
                  {syncUnsureSend(kept.unsure.length)}
                </Button>
              </div>
            )}
            {kept.refused.length === 0 || leftOut ? null : (
              <div className="flex flex-col gap-1.5" data-sync-refused="">
                <Part
                  name={SYNC_REFUSED}
                  all={kept.refused.map((name, k) => ({ name, k }))}
                  row={({ name, k }) => <EntryRow key={k} icon={TriangleAlertIcon} text={name || NO_NAME} />}
                />
                <p className="text-note text-muted-foreground">{syncRefusedWhy(kept.refused.length)}</p>
              </div>
            )}
            {kept.deletions.length === 0 || leftOut ? null : (
              <div className="flex flex-col gap-1.5" data-sync-deletions="">
                <Part
                  name={syncDeletions(kept.deletions.length)}
                  all={kept.deletions.map((name, k) => ({ name, k }))}
                  row={({ name, k }) => <EntryRow key={k} icon={CircleHelpIcon} text={name || NO_NAME} />}
                />
                <p className="text-note text-muted-foreground">{syncDeletionsWhy(kept.deletions.length)}</p>
              </div>
            )}
            {kept.short && !leftOut ? (
              <p className="text-note text-muted-foreground" data-sync-short="">
                {SYNC_SHORT}
              </p>
            ) : null}
            {nothing && !leftOut ? <Empty variant="row">{SYNC_EMPTY}</Empty> : null}
            <Part
              name="Contacts"
              all={contacts}
              row={(c) => (
                <PersonRow
                  key={c.location}
                  lead={<Avatar id={`sync ${c.location}`} name={c.name} picture={c.picture} />}
                  name={c.name || NO_NAME}
                  note={c.numbers[0]?.number ?? c.emails[0]}
                  data-contact={c.location}
                  onOpen={() => {
                    setShown(c);
                  }}
                />
              )}
            />
            <Part name="Calendar" all={events} row={(e) => <EventRow key={e.location} event={e} />} />
            <Part name="To-do" all={todos} row={(t) => <TodoRow key={t.location} todo={t} />} />
            <Part name="Notes" all={kept.calendar.notes} row={(n) => <NoteRow key={n.location} note={n} />} />
            <input
              ref={input}
              type="file"
              multiple
              hidden
              tabIndex={-1}
              name="sync"
              accept={SYNC_ACCEPT}
              aria-label="Contacts and calendar files"
              onChange={(e) => {
                const files = Array.from(e.target.files ?? []);
                e.target.value = "";
                void store.getState().addToSync(files);
              }}
            />
          </div>
          <ContactCard
            contact={shown}
            beside
            keeper={false}
            onClose={() => {
              setShown(null);
            }}
          />
        </>
      )}
    </Dialog>
  );
}

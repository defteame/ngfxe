// SPDX-License-Identifier: MPL-2.0
// *Synchronisation…* of a running phone: what the emulated operator's Sync service keeps, which the phone's own Sync
// program makes the same as its contacts and calendar: how the last synchronisation went, the contacts, the calendar,
// the to-dos and the notes, files added to them, and all of them saved. A long list shows its first rows until all are
// asked for; only the dialog's body scrolls. The phone stays in sight beside it: its own menu starts the synchronising.

import { CircleCheckIcon, CircleHelpIcon, FilePlusIcon, TriangleAlertIcon } from "lucide-react";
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
  SYNC_ACCEPT,
  SYNC_EMPTY,
  SYNC_FEW,
  SYNC_FIRST,
  SYNC_HOLDS,
  SYNC_REFUSED,
  SYNC_SHORT,
  SYNC_SETTINGS_IF,
  SYNC_SETTINGS_SEND,
  SYNC_TITLE,
  syncLine,
  syncRefusedWhy,
  syncUnsure,
  syncUnsureSend,
  syncUnsureWhy,
  type SyncLine,
} from "../../model/messages/sync";
import { NetworkNeeded } from "../phone";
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
  const sent = useApp((s) => s.phone?.face.abilities.sync === "sent");
  const { stage, counts, kept, at } = useApp((s) => s.sync);
  const [shown, setShown] = useState<Contact | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const add = useRef<HTMLButtonElement>(null);
  const contacts = useMemo(() => contactsInOrder(kept.contacts), [kept]);
  const events = useMemo(() => eventsInOrder(kept.calendar.events), [kept]);
  const todos = useMemo(() => todosInOrder(kept.calendar.todos), [kept]);
  const line = syncLine(stage, counts, at === null ? null : wallTime(at).slice(11, 16));
  const nothing = keepsNothing(kept);
  return (
    <Dialog
      open={open}
      onClose={() => {
        store.getState().closeDialog();
      }}
      beside
      grows
      initialFocus={() => (network ? add.current : null)}
      title={SYNC_TITLE}
      {...(network
        ? {
            description: (
              <>
                {SYNC_HOLDS}
                {sent ? (
                  <>
                    {" "}
                    {SYNC_SETTINGS_IF}{" "}
                    <TextLink asChild tone="action">
                      <button
                        type="button"
                        onClick={() => {
                          store.getState().phoneCommand({ cmd: "settings", what: "sync" });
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
      footer={
        <>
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
          <Button
            disabled={nothing}
            onClick={() => {
              store.getState().saveSync();
            }}
          >
            Save all
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <NetworkNeeded />
        {/* always there, so what comes into it is said */}
        <p role="status" className="flex items-start gap-2 text-body empty:hidden" data-sync-line={line?.tone}>
          {line === null ? null : (
            <>
              <span className="flex h-(--text-body--line-height) shrink-0 items-center">{MARK[line.tone]}</span>
              <span className="min-w-0 wrap-anywhere tabular-nums">{line.text}</span>
            </>
          )}
        </p>
        {kept.unsure.length === 0 ? null : (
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
              disabled={!network || stage === "running"}
              onClick={() => {
                store.getState().sendUnsure();
              }}
            >
              {syncUnsureSend(kept.unsure.length)}
            </Button>
          </div>
        )}
        {kept.refused.length === 0 ? null : (
          <div className="flex flex-col gap-1.5" data-sync-refused="">
            <Part
              name={SYNC_REFUSED}
              all={kept.refused.map((name, k) => ({ name, k }))}
              row={({ name, k }) => <EntryRow key={k} icon={TriangleAlertIcon} text={name || NO_NAME} />}
            />
            <p className="text-note text-muted-foreground">{syncRefusedWhy(kept.refused.length)}</p>
          </div>
        )}
        {kept.short ? (
          <p className="text-note text-muted-foreground" data-sync-short="">
            {SYNC_SHORT}
          </p>
        ) : null}
        {nothing ? <Empty variant="row">{SYNC_EMPTY}</Empty> : null}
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
    </Dialog>
  );
}

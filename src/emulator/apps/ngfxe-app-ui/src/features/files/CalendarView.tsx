// SPDX-License-Identifier: MPL-2.0
// The phone's calendar, to-do list and notes, which it keeps as one: each under its own name, in order.

import { StickyNoteIcon } from "lucide-react";
import type { ReactNode } from "react";

import { List } from "@ngfxe/ui-kit/components/list";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";

import type { Calendar } from "../../core/types";
import { eventsInOrder, todosInOrder } from "../../model/files/personal";
import { EntryRow } from "./EntryRow";
import { EventRow } from "./EventRow";
import { TodoRow } from "./TodoRow";

function Part({ name, children }: { name: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1.5" aria-label={name}>
      <SectionLabel>{name}</SectionLabel>
      <List asChild>
        <ul>{children}</ul>
      </List>
    </section>
  );
}

export function CalendarView({ calendar }: { calendar: Calendar }) {
  const { events, todos, notes } = calendar;
  return (
    <div className="flex flex-col gap-4" data-calendar="">
      {events.length === 0 ? null : (
        <Part name="Calendar">
          {eventsInOrder(events).map((e) => (
            <EventRow key={e.location} event={e} />
          ))}
        </Part>
      )}
      {todos.length === 0 ? null : (
        <Part name="To-do">
          {todosInOrder(todos).map((t) => (
            <TodoRow key={t.location} todo={t} />
          ))}
        </Part>
      )}
      {notes.length === 0 ? null : (
        <Part name="Notes">
          {notes.map((n) => (
            <EntryRow key={n.location} icon={StickyNoteIcon} text={n.text} />
          ))}
        </Part>
      )}
    </div>
  );
}

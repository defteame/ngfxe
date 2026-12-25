// SPDX-License-Identifier: MPL-2.0
// The phone's calendar, to-do list and notes, which it keeps as one: each under its own name, in order.

import {
  BellIcon,
  CakeIcon,
  GiftIcon,
  PhoneIcon,
  SquareCheckIcon,
  SquareIcon,
  StickyNoteIcon,
  UsersIcon,
  type LucideIcon,
} from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { List, LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Calendar, CalendarEvent } from "../../core/types";
import { eventsInOrder, todosInOrder } from "../../model/files/personal";
import { alarmWords, eventWhen, phoneDate, repeatWords } from "../../model/files/words";

const KIND: Record<CalendarEvent["kind"], { icon: LucideIcon; name: string }> = {
  meeting: { icon: UsersIcon, name: "Meeting" },
  call: { icon: PhoneIcon, name: "Call" },
  birthday: { icon: CakeIcon, name: "Birthday" },
  anniversary: { icon: GiftIcon, name: "Anniversary" },
  memo: { icon: StickyNoteIcon, name: "Memo" },
  reminder: { icon: BellIcon, name: "Reminder" },
};

function Entry({
  icon: Icon,
  text,
  facts = [],
  end,
  quiet = false,
}: {
  icon: LucideIcon;
  text: string;
  facts?: readonly (string | null)[];
  end?: ReactNode;
  quiet?: boolean;
}) {
  const said = facts.filter((x) => x !== null && x !== "");
  return (
    <li className={cn("flex min-w-0 items-start gap-3 px-row-x py-2.5", LIST_ROW_LINE)}>
      <span className="flex h-(--text-body--line-height) shrink-0 items-center text-muted-foreground">
        <Icon aria-hidden="true" className="size-icon-sm" />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span
          className={cn("text-body wrap-anywhere whitespace-pre-wrap select-text", quiet && "text-muted-foreground")}
          dir="auto"
        >
          {text === "" ? "No text" : text}
        </span>
        {said.length === 0 ? null : (
          <span className="text-note wrap-anywhere text-muted-foreground tabular-nums">{said.join(" · ")}</span>
        )}
      </span>
      {end}
    </li>
  );
}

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
            <Entry
              key={e.location}
              icon={KIND[e.kind].icon}
              text={e.text}
              facts={[
                KIND[e.kind].name,
                eventWhen(e),
                e.detail,
                e.born === null ? null : `Born ${e.born}`,
                repeatWords(e),
                alarmWords(e.alarm, e.kind === "anniversary"),
              ]}
            />
          ))}
        </Part>
      )}
      {todos.length === 0 ? null : (
        <Part name="To-do">
          {todosInOrder(todos).map((t) => (
            <Entry
              key={t.location}
              icon={t.done ? SquareCheckIcon : SquareIcon}
              text={t.text}
              quiet={t.done}
              facts={[
                t.done ? "Done" : null,
                t.due === null ? null : `Due ${phoneDate(t.due, true)}`,
                t.priority === "low" ? "Low priority" : null,
                alarmWords(t.alarm),
              ]}
              end={
                t.priority === "high" && !t.done ? (
                  <Badge variant="warning" size="note">
                    High priority
                  </Badge>
                ) : undefined
              }
            />
          ))}
        </Part>
      )}
      {notes.length === 0 ? null : (
        <Part name="Notes">
          {notes.map((n) => (
            <Entry key={n.location} icon={StickyNoteIcon} text={n.text} />
          ))}
        </Part>
      )}
    </div>
  );
}

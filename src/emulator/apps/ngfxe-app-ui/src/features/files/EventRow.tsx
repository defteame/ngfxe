// SPDX-License-Identifier: MPL-2.0
// A meeting, a call, a birthday, a memo or a reminder of the phone's calendar.

import { BellIcon, CakeIcon, GiftIcon, PhoneIcon, StickyNoteIcon, UsersIcon, type LucideIcon } from "lucide-react";

import type { CalendarEvent } from "../../core/types";
import { alarmWords, eventWhen, repeatWords } from "../../model/files/words";
import { EntryRow } from "./EntryRow";

const KIND: Record<CalendarEvent["kind"], { icon: LucideIcon; name: string }> = {
  meeting: { icon: UsersIcon, name: "Meeting" },
  call: { icon: PhoneIcon, name: "Call" },
  birthday: { icon: CakeIcon, name: "Birthday" },
  anniversary: { icon: GiftIcon, name: "Anniversary" },
  memo: { icon: StickyNoteIcon, name: "Memo" },
  reminder: { icon: BellIcon, name: "Reminder" },
};

/** An entry of the calendar: its words, and what is known of it. */
export function EventRow({ event: e }: { event: CalendarEvent }) {
  return (
    <EntryRow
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
  );
}

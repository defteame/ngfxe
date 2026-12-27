// SPDX-License-Identifier: MPL-2.0
// A list of the phone's personal data in the browser: contacts, messages, the calendar, calls; of the messages, the
// templates too. It is read from the phone as the list is opened the first time, and shown as it was read until it is asked
// for again. A phone that restarted or went back to a snapshot meanwhile is another: a list still open is read from it
// anew. The multimedia messages are there at once: they come from the phone's memory, whether it runs or not; so do the
// lists a phone keeps in its files.

import { useEffect } from "react";

import { Empty } from "@ngfxe/ui-kit/components/empty";

import type { PersonalList } from "../../core/types";
import { noneIn } from "../../model/files/listing";
import { heldOf } from "../../model/files/personal";
import { shortOf, START_FOR_LISTS } from "../../model/files/words";
import { useApp, useAppStore } from "../../store/context";
import { CalendarView } from "./CalendarView";
import { CallList } from "./CallList";
import { ContactList } from "./ContactList";
import { ListReading } from "./ListReading";
import { TalkList } from "./TalkList";
import { TemplateList } from "./TemplateList";
import { holdsAt, readAt, readsFor, type Files } from "./useFiles";

/** What is there of `list`. */
function Held({ f, list }: { f: Files; list: PersonalList }) {
  const found = f.lists?.[list].found?.found ?? null;
  if (list === "messages" && f.lists === null && f.talks.length === 0)
    return f.unread ? null : <Empty variant="row">No multimedia messages yet.</Empty>;
  if (list === "messages" && (found !== null || f.talks.length > 0))
    return f.place.at === "templates" ? <TemplateList f={f} /> : <TalkList f={f} />;
  if (found === null) return null;
  if (heldOf(list, found) === 0)
    return (
      <Empty variant="row" data-files-none="">
        {noneIn(list)}
      </Empty>
    );
  if (list === "contacts") return <ContactList f={f} />;
  if (list === "calls") return <CallList f={f} />;
  return found.calendar === null ? null : <CalendarView calendar={found.calendar} />;
}

export function PersonalView({ f, list }: { f: Files; list: PersonalList }) {
  const store = useAppStore();
  const reads = f.lists !== null;
  const runs = useApp((s) => s.phone?.state === "running" && !s.closing);
  // never asked for since the phone started, or went back
  const unread = f.lists?.[list].row === null;
  useEffect(() => {
    const s = store.getState();
    if (reads && runs && unread && !f.inFiles) void s.readPersonal(readsFor(list, s.personal));
  }, [store, reads, runs, unread, list, f.inFiles]);
  const found = f.lists?.[list].found ?? null;
  // under what is shown already, it stands at the foot
  const read = holdsAt(f) ? null : readAt(f);
  return (
    <div className="flex flex-col gap-3" data-personal={list}>
      {read === null ? null : <ListReading f={f} list={list} read={read} />}
      {found === null
        ? null
        : shortOf(found).map((w) => (
            <p key={w} className="text-note text-muted-foreground" role="note">
              {w}
            </p>
          ))}
      <Held f={f} list={list} />
      {reads ? null : <p className="text-note text-muted-foreground">{START_FOR_LISTS}</p>}
    </div>
  );
}

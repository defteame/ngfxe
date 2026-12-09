// SPDX-License-Identifier: MPL-2.0
// The phone's contacts, by name: a row opens one's card (`./ContactCard.tsx`). A long list has a field to find one by.

import { ChevronRightIcon } from "lucide-react";
import { useMemo, useState } from "react";

import { Empty } from "@ngfxe/ui-kit/components/empty";
import { List } from "@ngfxe/ui-kit/components/list";

import type { Contact } from "../../core/types";
import { contactsInOrder, NO_NAME } from "../../model/files/personal";
import { Avatar } from "./Avatar";
import { ContactCard } from "./ContactCard";
import { ListSearch } from "./ListSearch";
import { PersonRow } from "./PersonRow";
import { contactsFound, type Files } from "./useFiles";

/** How many rows a list has before it has a field to find one by. */
const FEW = 10;

export function ContactList({ f }: { f: Files }) {
  const [shown, setShown] = useState<Contact | null>(null);
  const many = (f.lists?.contacts.found?.found.contacts ?? []).length > FEW;
  const { lists, words } = f;
  const found = useMemo(() => contactsInOrder(contactsFound({ lists, words })), [lists, words]);
  return (
    <div className="flex flex-col gap-2">
      {many ? <ListSearch f={f} what="Name or number" name="Find a contact" /> : null}
      {found.length === 0 ? (
        <Empty variant="row">No contact found.</Empty>
      ) : (
        <List asChild>
          <ul aria-label="Contacts">
            {found.map((c) => (
              <PersonRow
                key={`${c.keeper} ${c.location}`}
                lead={<Avatar id={`${c.keeper} ${c.location}`} name={c.name} picture={c.picture} />}
                name={c.name || NO_NAME}
                note={c.numbers[0]?.number ?? c.emails[0]}
                end={<ChevronRightIcon aria-hidden="true" className="size-icon-xs" />}
                data-contact={c.location}
                onOpen={() => {
                  setShown(c);
                }}
              />
            ))}
          </ul>
        </List>
      )}
      <ContactCard
        contact={shown}
        beside={f.running}
        onClose={() => {
          setShown(null);
        }}
      />
    </div>
  );
}

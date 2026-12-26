// SPDX-License-Identifier: MPL-2.0
// A contact whole: every number by what it is, addresses, notes, its group, and whether the phone or the SIM card keeps
// it.

import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { Contact, ContactNumberKind } from "../../core/types";
import { NO_NAME } from "../../model/files/personal";
import { Avatar } from "./Avatar";

const NUMBER: Record<ContactNumberKind, string> = {
  general: "Number",
  mobile: "Mobile",
  home: "Home",
  work: "Work",
  fax: "Fax",
};

function factsOf(c: Contact, keeper: boolean): { name: string; value: string }[] {
  const of = (name: string, values: readonly string[]) => values.map((value) => ({ name, value }));
  return [
    ...c.numbers.map((n) => ({ name: NUMBER[n.kind], value: n.number })),
    ...of("E-mail", c.emails),
    ...of("Address", c.addresses),
    ...of("Web address", c.urls),
    ...of("Chat", c.chats),
    ...of("Note", c.notes),
    ...of("Group", c.group === "" ? [] : [c.group]),
    ...of("Kept in", keeper ? [c.keeper === "sim" ? "SIM card" : "Phone"] : []),
  ];
}

export function ContactCard({
  contact,
  beside,
  keeper = true,
  onClose,
}: {
  contact: Contact | null;
  /** A running phone stays in sight beside it. */
  beside: boolean;
  /** Whether it says where the contact is kept: a phone's own does. */
  keeper?: boolean;
  onClose: () => void;
}) {
  // the contact as it was, while the dialog closes
  const [last, setLast] = useState<Contact | null>(null);
  if (contact !== null && contact !== last) setLast(contact);
  const c = contact ?? last;
  if (c === null) return null;
  return (
    <Dialog
      open={contact !== null}
      onClose={onClose}
      beside={beside}
      title={c.name || NO_NAME}
      footer={
        <Button variant="outline" onClick={onClose}>
          Close
        </Button>
      }
    >
      <div className="@container flex flex-col gap-4" data-contact-card="">
        <Avatar id={`${c.keeper} ${c.location}`} name={c.name} picture={c.picture} />
        <KeyValueList>
          {factsOf(c, keeper).map((f, i) => (
            <KeyValue key={`${i} ${f.name}`} label={f.name}>
              <span className="wrap-anywhere whitespace-pre-wrap select-text" dir="auto">
                {f.value}
              </span>
            </KeyValue>
          ))}
        </KeyValueList>
      </div>
    </Dialog>
  );
}

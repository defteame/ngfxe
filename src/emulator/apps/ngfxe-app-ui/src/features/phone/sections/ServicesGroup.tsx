// SPDX-License-Identifier: MPL-2.0
// The Actions section's *From the phone*: where the phone can call, send messages and e-mails, upload pictures, play a
// stream and push to talk on the emulated operator network, and what answers (`../../../model/messages/services.ts`), as
// the kit's bordered list: a row each, its kind's icon, what to do and the number or address to use (text to select and
// copy), what happens, and under it what to do first where there is something.
// Without the network, the list's place says how to turn it on.

import { ImageUpIcon, MailIcon, MessageSquareIcon, MusicIcon, PhoneIcon, RadioIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Empty } from "@ngfxe/ui-kit/components/empty";
import { List, ListRow } from "@ngfxe/ui-kit/components/list";
import { NO_NETWORK, SERVICES_TITLE, serviceRows, type ServiceRow } from "../../../model/messages/services";
import { type PhoneSession } from "../../../store/store";
import { Group } from "./Group";

/** Each kind's icon, as the Network group's actions show it. */
const ICONS: Readonly<Record<ServiceRow["kind"], ReactNode>> = {
  call: <PhoneIcon aria-hidden="true" />,
  message: <MessageSquareIcon aria-hidden="true" />,
  mail: <MailIcon aria-hidden="true" />,
  upload: <ImageUpIcon aria-hidden="true" />,
  stream: <MusicIcon aria-hidden="true" />,
  ptt: <RadioIcon aria-hidden="true" />,
};

export function ServicesGroup({ phone }: { phone: PhoneSession }) {
  const rows = serviceRows(phone.options, phone.face);
  return (
    <Group title={SERVICES_TITLE} name="services">
      {rows.length === 0 ? (
        <Empty variant="row" data-services="none">
          {NO_NETWORK}
        </Empty>
      ) : (
        <List role="list" data-services="">
          {rows.map((r) => (
            <ListRow
              key={`${r.verb} ${r.to}`}
              role="listitem"
              data-service={r.kind}
              icon={ICONS[r.kind]}
              title={
                <>
                  {r.verb} {r.literal ? <span className="tabular-nums">{r.to}</span> : r.to}
                </>
              }
              note={
                r.first ? (
                  <>
                    {r.what}
                    <span className="block">{r.first}</span>
                  </>
                ) : (
                  r.what
                )
              }
            />
          ))}
        </List>
      )}
    </Group>
  );
}

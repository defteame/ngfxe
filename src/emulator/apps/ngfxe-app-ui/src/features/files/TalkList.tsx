// SPDX-License-Identifier: MPL-2.0
// The phone's messages by whom they are with: the last to write first, each with its last words and when. A row opens the
// conversation (`./TalkView.tsx`). A long list has a field to find one by. The templates are no messages: they stand apart,
// under the conversations, as one row (`./TemplateList.tsx`).

import { ChevronRightIcon, NotepadTextIcon } from "lucide-react";
import { useMemo } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { List, ListButton } from "@ngfxe/ui-kit/components/list";

import { noneIn, placeName } from "../../model/files/listing";
import { saidWords, talkName, templatesFound } from "../../model/files/personal";
import { phoneDate } from "../../model/files/words";
import { Avatar } from "./Avatar";
import { ListSearch } from "./ListSearch";
import { PersonRow } from "./PersonRow";
import { talksFound, type Files } from "./useFiles";

/** How many conversations there are before there is a field to find one by. */
const FEW = 10;

export function TalkList({ f }: { f: Files }) {
  const contacts = f.lists?.contacts.found?.found.contacts ?? null;
  const pictures = useMemo(() => new Map((contacts ?? []).map((c) => [c.name, c.picture])), [contacts]);
  const found = talksFound(f);
  const templates = templatesFound(f.templates, f.words);
  return (
    <div className="flex flex-col gap-2">
      {f.talks.length > FEW ? <ListSearch f={f} what="Name, number or words" name="Find a conversation" /> : null}
      {found.length === 0 ? (
        <Empty variant="row" data-files-none="">
          {f.talks.length === 0 ? noneIn("messages") : "No conversation found."}
        </Empty>
      ) : (
        <List asChild>
          <ul aria-label="Conversations">
            {found.map((t) => {
              const name = f.nameOf(t.number);
              const last = t.said.at(-1);
              return (
                <PersonRow
                  key={t.id}
                  lead={<Avatar id={t.id} name={name} picture={name === "" ? undefined : pictures.get(name)} />}
                  name={talkName(t, f.nameOf)}
                  note={last === undefined ? undefined : saidWords(last)}
                  cut
                  strong={t.unread > 0}
                  end={
                    <span className="flex flex-col items-end gap-1">
                      {phoneDate(last?.time ?? null, true)}
                      {t.unread > 0 ? (
                        <Badge variant="solid" size="count" aria-label={`${t.unread} unread`}>
                          {t.unread}
                        </Badge>
                      ) : null}
                    </span>
                  }
                  data-talk={t.id}
                  onOpen={() => {
                    f.go({ at: "talk", id: t.id });
                  }}
                />
              );
            })}
          </ul>
        </List>
      )}
      {templates.length === 0 ? null : (
        <List className="mt-2">
          <ListButton
            className="scroll-mb-32"
            icon={<NotepadTextIcon aria-hidden="true" />}
            title={placeName({ at: "templates" })}
            end={
              <>
                <span className="tabular-nums">{templates.length}</span>
                <ChevronRightIcon aria-hidden="true" className="size-icon-xs" />
              </>
            }
            data-templates={templates.length}
            onClick={() => {
              f.go({ at: "templates" });
            }}
          />
        </List>
      )}
    </div>
  );
}

// SPDX-License-Identifier: MPL-2.0
// Phone content: one browser in two places, the running phone's menu (`./FilesSection.tsx`) and a window over Home for a
// stopped one (`./FilesDialog.tsx`), each with its bar (`./FilesFoot.tsx`) where its own foot is. It opens on the kinds
// of things the phone holds: its files', and its contacts, messages, calendar and calls.

import { useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";

import { listOf } from "../../model/files/listing";
import { partsOf, talkAt } from "../../model/files/personal";
import { ADD_RUNNING } from "../../model/files/words";
import { sentence } from "../../shared/lib/text";
import { useAppStore } from "../../store/context";
import { DeleteAsk } from "./DeleteAsk";
import { FileList } from "./FileList";
import { FilePreview } from "./FilePreview";
import { FilesHead } from "./FilesHead";
import { KindList } from "./KindList";
import { PersonalView } from "./PersonalView";
import { TalkView } from "./TalkView";
import { useOwnScroll } from "./useOwnScroll";
import type { Files } from "./useFiles";

/** The listing could not be read: why, and the way to try again. */
function Failed({ f }: { f: Files }) {
  const store = useAppStore();
  return (
    <Empty variant="row" role="alert" data-files-failed="">
      <span className="min-w-0 flex-1 wrap-break-word">{sentence(f.view?.error ?? "Nothing more is known")}</span>
      <Button
        variant="outline"
        size="sm"
        onClick={() => {
          store.getState().refreshFiles(f.phone);
        }}
      >
        Try again
      </Button>
    </Empty>
  );
}

export function FilesBrowser({ f }: { f: Files }) {
  const [shown, setShown] = useState<string | null>(null);
  const { place } = f;
  const box = useRef<HTMLDivElement>(null);
  useOwnScroll(box, place);
  const talk = place.at === "talk" ? talkAt(f.talks, place.id) : null;
  const list = listOf(place);
  // what the arrows go through in a preview: the files listed, or the parts of the conversation's messages
  const previewed =
    talk === null
      ? f.listing.files
      : talk.said.flatMap((s) => (s.mms === undefined ? [] : partsOf(s.mms).filter((p) => p.text === undefined)));
  return (
    <div
      ref={box}
      className="@container flex min-w-0 flex-col gap-3"
      data-files={place.at}
      data-files-read={f.view?.state ?? "none"}
    >
      <FilesHead f={f} />
      {talk !== null ? (
        <TalkView key={talk.id} f={f} talk={talk} onOpen={setShown} />
      ) : list !== null ? (
        // a conversation no longer there: the messages
        <PersonalView f={f} list={list} />
      ) : f.view?.state === "failed" ? (
        <Failed f={f} />
      ) : place.at === "kinds" ? (
        <KindList f={f} />
      ) : (
        // drawn anew for each place: the keyboard at its first row
        <FileList
          key={JSON.stringify(place)}
          f={f}
          onOpen={(x) => {
            setShown(x.id);
          }}
        />
      )}
      {!f.running && place.at === "folder" && place.path.length === 0 ? (
        <p className="text-note text-muted-foreground">{ADD_RUNNING}</p>
      ) : null}
      <DeleteAsk
        f={f}
        files={f.asked}
        onClose={() => {
          f.askDelete(null);
        }}
        after={(id) => {
          const row = box.current?.querySelector<HTMLElement>(`li[data-file="${CSS.escape(id)}"] [data-row]`);
          row?.focus({ preventScroll: true });
          return row != null;
        }}
      />
      <FilePreview f={f} files={previewed} shown={shown} onShow={setShown} />
    </div>
  );
}

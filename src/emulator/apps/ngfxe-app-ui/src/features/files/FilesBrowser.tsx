// SPDX-License-Identifier: MPL-2.0
// Phone content: one browser in two places, the running phone's menu (`./FilesSection.tsx`) and a window over Home for a
// stopped one (`./FilesDialog.tsx`), each with its bar (`./FilesFoot.tsx`) where its own foot is. It opens on the kinds
// of things the phone holds: its files', and its contacts, messages, calendar and calls.

import { PackagePlusIcon, RefreshCwIcon, XIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Callout, Spinner } from "@ngfxe/ui-kit/components/form";

import { bare, driveAt } from "../../model/files/drives";
import { listOf, type FolderRow } from "../../model/files/listing";
import { memoryFree, onCard } from "../../model/files/memoryCard";
import { partsOf, talkAt } from "../../model/files/personal";
import {
  ADD_CARD,
  ADD_CARD_ALONE,
  ADD_RUNNING,
  APPS_BY_BLUETOOTH,
  APPS_NUMBERED,
  BUILT_IN,
  DELETED_ON_PHONE,
  DELETED_RUNNING,
  listingWords,
  putApps,
  putWords,
} from "../../model/files/words";
import { sentence } from "../../shared/lib/text";
import { faceOf, runningInstalls } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { DeleteAsk } from "./DeleteAsk";
import { DeleteFolder } from "./DeleteFolder";
import { FileList } from "./FileList";
import { FilePreview } from "./FilePreview";
import { FilesHead } from "./FilesHead";
import { KindList } from "./KindList";
import { PersonalView } from "./PersonalView";
import { TalkView } from "./TalkView";
import { useOwnFocus } from "./useOwnFocus";
import { useOwnScroll } from "./useOwnScroll";
import type { Files } from "./useFiles";

/** How long a press on *Try again* shows at least, ms: a read that fails at once would show nothing of it. */
const TRYING_MS = 600;

/** The listing, or the phone's own memory beside its card's files, could not be read: why, and the way to try again. */
function Failed({ f }: { f: Files }) {
  const store = useAppStore();
  // the listing it was pressed at: being read again until another comes
  const [asked, setAsked] = useState<{ view: Files["view"]; held: boolean } | null>(null);
  useEffect(() => {
    if (asked?.held !== true) return;
    const t = setTimeout(() => {
      setAsked({ view: asked.view, held: false });
    }, TRYING_MS);
    return () => {
      clearTimeout(t);
    };
  }, [asked]);
  const trying = asked !== null && (asked.held || asked.view === f.view);
  return (
    <Empty variant="row" role="alert" data-files-failed="">
      <span className="min-w-0 flex-1 wrap-break-word">{sentence(f.view?.error ?? "Nothing more is known")}</span>
      <Button
        variant="outline"
        size="sm"
        loading={trying}
        onClick={() => {
          setAsked({ view: f.view, held: true });
          store.getState().refreshFiles(f.phone);
        }}
      >
        <RefreshCwIcon aria-hidden="true" />
        Try again
      </Button>
      <span className="sr-only" role="status">
        {trying ? listingWords(null) : ""}
      </span>
    </Empty>
  );
}

/** What was last put on the phone's memory card, and the way to it on the phone; it stays, over the phone's restart, until it
 *  is closed or the card is changed again. Of an app on a phone that installs it better over Bluetooth, that too, with the
 *  button for it while the phone runs. */
function CardPut({ f }: { f: Files }) {
  const store = useAppStore();
  const put = useApp((s) => (s.cardPut?.key === (f.running ? s.phone?.key : f.phone) ? s.cardPut?.put : undefined));
  const menu = useApp((s) => faceOf(s, f.phone)?.card_menu);
  const numbered = useApp((s) => faceOf(s, f.phone)?.card_apps_numbered === true);
  const installs = useApp((s) => f.running && runningInstalls(s));
  if (put === undefined || menu === undefined) return null;
  return (
    <Callout role="status" data-card-put="">
      <div className="flex min-w-0 flex-1 flex-col items-start gap-2 wrap-anywhere">
        {/* the way breaks after a ›, never before it */}
        <p>{putWords(put, menu, f.running, f.view?.folders).replaceAll(" ›", "\u00a0›")}</p>
        {numbered && putApps(put) ? (
          <>
            <p>{APPS_BY_BLUETOOTH}</p>
            {installs ? (
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  store.getState().pick("content");
                }}
              >
                <PackagePlusIcon aria-hidden="true" />
                Install content…
              </Button>
            ) : null}
            <p>{APPS_NUMBERED}</p>
          </>
        ) : null}
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        pull="end"
        flush
        aria-label="Close"
        onClick={() => {
          store.getState().closeCardPut();
        }}
      >
        <XIcon />
      </Button>
    </Callout>
  );
}

/** What stands under a list of the phone's files: of one whose card alone takes files, why those of its memory have no
 *  *Delete…*; of one that does not run, where files can be added. */
function Notes({ f }: { f: Files }) {
  const { place } = f;
  if (f.view?.state !== "ready") return null;
  const top = place.at === "folder" && place.path.length === 0;
  const drive = driveAt(place);
  const kept = f.byCard && (drive === null || drive === "phone") && f.listing.files.some((x) => !onCard(x) && !bare(x));
  const adds =
    !top || (!f.byCard && (f.running || f.unread))
      ? null
      : f.byCard
        ? f.reachable
          ? f.view.card === undefined
            ? ADD_RUNNING
            : ADD_CARD
          : ADD_CARD_ALONE
        : f.view.card === undefined
          ? ADD_RUNNING
          : ADD_CARD;
  return (
    <>
      {adds === null ? null : <p className="text-note text-muted-foreground">{adds}</p>}
      {drive === "built_in" && place.at === "folder" && place.path.length === 1 ? (
        <p className="text-note text-muted-foreground" data-built-in="">
          {BUILT_IN}
        </p>
      ) : null}
      {kept ? (
        <p className="text-note text-muted-foreground" data-deleted-on-phone="">
          {f.reachable ? DELETED_RUNNING : DELETED_ON_PHONE}
        </p>
      ) : null}
    </>
  );
}

export function FilesBrowser({ f }: { f: Files }) {
  const [shown, setShown] = useState<string | null>(null);
  const [folder, setFolder] = useState<FolderRow | null>(null);
  const doing = useApp((s) => s.cardDoing);
  const { place } = f;
  const box = useRef<HTMLDivElement>(null);
  useOwnScroll(box, place);
  useOwnFocus(box, place);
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
      {doing === null ? null : (
        // the memory card being changed (a running phone off for it meanwhile): what is being done, said plainly, turning
        <Callout variant="primary" icon={<Spinner />} role="status" data-card-doing="">
          {doing}
        </Callout>
      )}
      <CardPut f={f} />
      {f.unread && place.at === "kinds" ? <Failed f={f} /> : null}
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
          onDeleteFolder={setFolder}
        />
      )}
      {/* under a list, where the phone's own files would follow: a card's stay in sight on a small screen */}
      {f.unread && place.at !== "kinds" && (list === null || f.lists === null) ? <Failed f={f} /> : null}
      {place.at === "folder" && place.path.length === 0 && f.view?.memory !== undefined ? (
        <p className="text-note text-muted-foreground tabular-nums" data-memory-free="">
          Phone memory: {memoryFree(f.view.memory)}
        </p>
      ) : null}
      <Notes f={f} />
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
      <DeleteFolder
        f={f}
        folder={folder}
        onClose={() => {
          setFolder(null);
        }}
      />
      <FilePreview f={f} files={previewed} shown={shown} onShow={setShown} />
    </div>
  );
}

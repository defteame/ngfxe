// SPDX-License-Identifier: MPL-2.0
// Home: the top bar; the privacy notice (`./PrivacyNotice.tsx`) and the vote's card (`./VoteCard.tsx`); *Start new*,
// the models this ngfxe runs, a card each (picture, name, a chip of what there is for it) opening the model's page
// (`./ModelPage.tsx`); *Phone instances*, the last used first, a row each with Start and its menu, and *Import…* (an
// exported instance's zip) in its head; the files no phone can run, if any; the status bar's line; the sheets and
// questions. On a phone's window a person's phones come first, *Start new* under them. An exported instance also comes
// in by a drop anywhere and by the palette's Import. While the install offer covers the page's foot, the scroller
// leaves it room (`./offerRoom.ts`).

import { ChevronRightIcon, FolderOpenIcon, XIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { cardButton } from "@ngfxe/ui-kit/components/card";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Callout, Skeleton } from "@ngfxe/ui-kit/components/form";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { pageStorage } from "@ngfxe/ui-kit/storage";
import type { ImageCard, PhoneCard } from "../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { HOME_BEFORE } from "../../model/privacy/seen";
import { STATUS_ROOM } from "../../shared/layout/barHeights";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { HomeBar, StorageSilent, usePageColumn } from "../chrome";
import { useApp, useAppStore, usePicks } from "../../store/context";
import { ClosedLine } from "./ClosedLine";
import { GoneNote } from "./GoneNote";
import { ImageRows } from "./ImageRows";
import { ModelPicture } from "./ModelPicture";
import { privacyPlace } from "../../model/privacy/place";
import { PrivacyNotice } from "./PrivacyNotice";
import { VoteCard } from "./VoteCard";
import { modelChip, modelLine, modelsOf, modelSummary, recentFirst, type ModelOffer } from "../../model/library/models";
import { PhoneList } from "./PhoneList";
import { HomeOverlays } from "./HomeOverlays";
import { HomeStatusLine } from "./HomeStatusLine";
import { HeldAsk } from "./HeldAsk";
import { KeptAsk } from "./KeptAsk";
import { useOfferRoom } from "./offerRoom";

const NO_PHONES: PhoneCard[] = [];
const NO_IMAGES: ImageCard[] = [];

/** A model card's picture height, CSS pixels: smaller on a phone's window, so a returning person's phones are near. */
function usePictureSize(): number {
  return useShellLayout().phoneShaped ? 108 : 148;
}

/** A model card under *Start new*: its picture on the stage, name, type designator with its phone instances in words,
 *  and one chip (where its firmware comes from; every fact in its description); it opens the model's page. Its hover is
 *  the kit's card hover; the chevron stays still, only its colour rising. */
function ModelCard({ o }: { o: ModelOffer }) {
  const store = useAppStore();
  const chip = modelChip(o);
  const size = usePictureSize();
  return (
    <button
      type="button"
      data-product={o.product}
      data-page-card=""
      aria-label={`${o.model} (${o.product})`}
      aria-describedby={`ngfxe-chips-${o.product}`}
      className={cn(
        // relative, so its sr-only description is positioned inside the card: positioned against the page instead, one
        // below the window made the whole page scroll, its scrollbar taking 10 px of Home's width
        interactive({ focus: "outside", icon: "none", dim: false }),
        cardButton,
        "group relative flex w-full items-center gap-(--spacing-card-gap) p-3 pr-4 text-left",
      )}
      onClick={() => {
        store.getState().openModel(o.product);
      }}
    >
      <ModelPicture skin={o.skin} product={o.product} size={size} />
      <span className="flex min-w-0 flex-1 flex-col gap-2">
        <span className="flex flex-col gap-0.5">
          <span className="truncate font-heading text-card-title font-semibold tracking-tight" title={o.model}>
            {o.model}
          </span>
          <span className="text-note text-muted-foreground">{modelLine(o)}</span>
        </span>
        <span id={`ngfxe-chips-${o.product}`} className="sr-only">
          {modelSummary(o)}
        </span>
        <span className="flex flex-wrap gap-1.5" aria-hidden="true" data-summary={modelSummary(o)}>
          {chip ? (
            // a neutral tag whatever it says (the accent is for actions; a status colour for a state)
            <Badge variant="outline" title={chip.tip} data-chip={chip.tone}>
              {chip.text}
            </Badge>
          ) : null}
        </span>
      </span>
      <ChevronRightIcon
        className="size-icon-sm shrink-0 text-muted-foreground transition-colors duration-(--dur-fast) group-hover:text-foreground @max-[30rem]/page:hidden"
        aria-hidden="true"
      />
    </button>
  );
}

/** The models' grid: cards at least 20 rem wide, as many per row as fit (one on a phone). */
const GALLERY = "grid grid-cols-[repeat(auto-fill,minmax(min(20rem,100%),1fr))] gap-3";

/** How many models the gallery showed last (this browser's note): that many placeholders, as tall as the cards, so
 *  nothing below moves when the models arrive (seven the first time). They stand until the core's firmware table comes:
 *  cards drawn from the library or registry first and the rest later moved the phone rows down while the page opened.
 */
function modelsSeen(): number {
  const n = Number(pageStorage.get(HOME_BEFORE));
  return Number.isInteger(n) && n > 0 && n <= 24 ? n : 7;
}

/** *Start new*'s models. */
function Gallery() {
  const store = useAppStore();
  const size = usePictureSize();
  useEffect(() => {
    // the table (the models), and the registry's offer once
    const act = store.getState;
    void act().loadSupport();
    if (act().images.catalog === null && !act().images.loading) void act().listImages();
  }, [store]);
  const support = useApp((s) => s.support);
  const images = useApp((s) => s.images);
  const library = useApp((s) => s.library);
  const families = useApp((s) => s.families);
  const family = useApp((s) => s.family);
  const models = useMemo(
    () => modelsOf({ support, images, library, families, family }),
    [support, images, library, families, family],
  );
  // noted once the table has come: a count from the library alone is not the models'
  const shown = support === null ? 0 : models.length;
  useEffect(() => {
    if (shown === 0) return;
    pageStorage.set(HOME_BEFORE, String(shown));
  }, [shown]);
  if (support === null)
    return (
      <div className={GALLERY} aria-busy="true">
        {Array.from({ length: modelsSeen() }, (_, i) => (
          // a card's height: its picture, 12 px round it, its edge
          <div key={i} style={{ height: size + 26 }}>
            <Skeleton corner="card" className="h-full" />
          </div>
        ))}
      </div>
    );
  if (models.length === 0) return <Callout>No phone models yet.</Callout>;
  return (
    <div role="list" aria-labelledby="ngfxe-models-h" className={GALLERY}>
      {models.map((o) => (
        <div role="listitem" key={o.product} className="contents">
          <ModelCard o={o} />
        </div>
      ))}
    </div>
  );
}

/** How many phone instances Home lists before *Show all*. */
const SAVED_SHOWN = 8;

/** *Phone instances*: every instance, the last used first, a row each; with none, a line on how to get one, the head's
 *  tools kept. */
function Saved() {
  const phones = useApp((s) => s.library?.phones ?? NO_PHONES);
  const scanning = useApp((s) => s.library === null);
  const picks = usePicks();
  const [all, setAll] = useState(false);
  const sorted = useMemo(() => recentFirst(phones), [phones]);
  const shown = all ? sorted : sorted.slice(0, SAVED_SHOWN);
  return (
    <section className="flex flex-col gap-2" aria-labelledby="ngfxe-saved-h">
      <SectionHead
        level="h2"
        titleId="ngfxe-saved-h"
        // its tools under its name where both do not fit on one line (a phone's), its name never broken
        className="flex-wrap"
        actions={
          <>
            {phones.length > SAVED_SHOWN ? (
              <Button
                variant="ghost"
                size="sm"
                // the head's last action where no import is offered: drawn back to the list's edge
                {...(picks ? {} : { pull: "end" as const })}
                aria-expanded={all}
                onClick={() => {
                  setAll(!all);
                }}
              >
                {all ? "Show fewer" : `Show all (${phones.length})`}
              </Button>
            ) : null}
            {picks ? <ImportButton /> : null}
          </>
        }
      >
        <span className="whitespace-nowrap">Phone instances</span>
      </SectionHead>
      {scanning ? null : (
        <PhoneList
          phones={shown}
          label="Phone instances"
          empty={
            <Empty variant="row" data-empty="saved">
              {picks
                ? "No phone instances yet. Choose a model under Start new, or import one."
                : "No phone instances yet. Choose a model under Start new."}
            </Empty>
          }
        />
      )}
    </section>
  );
}

/** The phone instances' own action, the head's last: *Import phone instance…* (an exported instance's zip), its short
 *  word *Import…* under 27rem (432 px), so it stays on the head's line beside the label rather than alone on a line of
 *  its own; its whole name its accessible name always. The list needs no Refresh: it is read again as the page comes
 *  back and as another tab changes it (`../../store/store.ts`). */
function ImportButton() {
  const act = useAppStore().getState;
  return (
    <Button
      variant="ghost"
      size="sm"
      pull="end"
      aria-label="Import phone instance…"
      data-import=""
      onClick={() => {
        act().pick("instance");
      }}
    >
      <FolderOpenIcon /> <span className="@max-[27rem]/page:hidden">Import phone instance…</span>
      <span aria-hidden="true" className="hidden @max-[27rem]/page:inline">
        Import…
      </span>
    </Button>
  );
}

/** Listed files no model page takes: what no phone can run, each with why and Delete…. An import never takes such a
 *  file (the core's `intake` judges each first), and a listing clears those kept from before; what still comes here is
 *  what the app reads in place: a die in a cache shared with the command line's factory that no phone runs (desktop),
 *  and a recent file that can no longer be read (gone, moved, its drive away; in a browser, one another tab holds a
 *  moment). */
function Unrunnable() {
  const images = useApp((s) => s.library?.images ?? NO_IMAGES);
  const support = useApp((s) => s.support);
  const odd = useMemo(() => {
    const known = new Set((support?.models ?? []).map((m) => m.product));
    return images.filter((i) => i.product === "" || (support !== null && !known.has(i.product)));
  }, [images, support]);
  if (odd.length === 0) return null;
  return (
    <section className="flex flex-col gap-2" aria-labelledby="ngfxe-odd-h">
      <SectionHead level="h2" titleId="ngfxe-odd-h">
        Files no phone can run
      </SectionHead>
      <ImageRows images={odd} label="Files no phone can run" short={false} />
    </section>
  );
}

/** Home's notes at its head, one group of quiet cards close together: the phones whose files the browser deleted
 *  (`./GoneNote.tsx`) and the line of a page the browser closed while a phone ran (`./ClosedLine.tsx`), both in a browser
 *  alone, a browser's privacy notice, then the vote's card (`./VoteCard.tsx`); nothing where none shows (the desktop app,
 *  its card closed). */
function Notes() {
  const closed = useApp((s) => s.voteCardClosed);
  if (closed && privacyPlace() === "desktop") return null;
  return (
    <div className="flex flex-col gap-3">
      <GoneNote />
      <ClosedLine />
      <PrivacyNotice />
      <VoteCard />
    </div>
  );
}

export function Home() {
  const store = useAppStore();
  const banner = useApp((s) => s.banner);
  const silent = useApp((s) => s.storageSilent);
  const act = store.getState;
  const scroller = useRef<HTMLElement>(null);
  // how much of the scroller the install offer covers at its foot while shown (0: none)
  const room = useOfferRoom(scroller);
  // on a phone's window a person's own phones come first, the models below
  const phoneShaped = useShellLayout().phoneShaped;
  const pageColumn = usePageColumn();
  const anyPhone = useApp((s) => (s.library?.phones.length ?? 0) > 0);
  const phonesFirst = phoneShaped && anyPhone;
  const models = (
    <section className="flex flex-col gap-2" aria-labelledby="ngfxe-models-h">
      <SectionHead level="h2" titleId="ngfxe-models-h">
        Start new
      </SectionHead>
      <Gallery />
    </section>
  );
  return (
    <div className="@container/page relative flex h-full flex-col bg-background">
      {/* Privacy among the bar's links here too, with the website and the source, as on every page's bar */}
      <HomeBar />
      <main
        ref={scroller}
        {...focusRoom}
        className={cn("min-h-0 flex-1 [scrollbar-gutter:stable] overflow-auto overscroll-contain", STATUS_ROOM.into)}
        // a scroll into view (keyboard focus) stops clear of the offer
        style={room > 0 ? { scrollPaddingBottom: room } : undefined}
      >
        <div className={pageColumn}>
          {silent ? <StorageSilent /> : null}
          {banner !== null ? (
            <Callout className="flex items-start gap-3" role="status">
              <span className="flex-1">{banner}</span>
              {/* the × centred on the first line, not making it taller, as the privacy notice's toggle is */}
              <span className="flex h-(--text-body--line-height) shrink-0 items-center">
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label="Close"
                  onClick={() => {
                    act().setBanner(null);
                  }}
                >
                  <XIcon />
                </Button>
              </span>
            </Callout>
          ) : null}
          <Notes />
          {phonesFirst ? null : models}
          <Saved />
          {phonesFirst ? models : null}
          <Unrunnable />
        </div>
        {/* the offer's room at the scroller's foot: Home's last item scrolls clear of it */}
        {room > 0 ? <div aria-hidden="true" data-offer-room="" style={{ height: room }} /> : null}
      </main>
      <HomeStatusLine />
      <HomeOverlays />
      <KeptAsk />
      <HeldAsk />
    </div>
  );
}

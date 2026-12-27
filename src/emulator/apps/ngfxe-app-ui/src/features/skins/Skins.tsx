// SPDX-License-Identifier: MPL-2.0

// The Skins page, in Home's frame and layout: **Drafts** (`./DraftList.tsx`), **My skins** (its head holds *New
// skin…* (`./NewSkin.tsx`, behind the editor's flag), *Import…* and *Import folder…*; empty, a row saying how to start)
// and **Built in** (those of the phones Home offers), as galleries of cards (`./SkinCard.tsx`) in
// Home's order of phones. Every action is a command to the core (the store's `skins` slice): the page never reads,
// checks or writes a skin. One scroller, nothing wider than the window; a gallery's cards share their rows' heights
// (subgrid). Delete… is `../skin-delete`'s, which a phone's Configuration asks too.

import { FolderOpenIcon, PlusIcon, UploadIcon } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import type { SkinPackage } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Empty } from "@ngfxe/ui-kit/components/empty";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";
import { cn } from "@ngfxe/ui-kit/utils";

import { HomeBar, HomeWay, usePageColumn, useWordsShown } from "../chrome";
import { HomeStatusLine } from "../home";
import { flagOn, pageFlags } from "../../core/flags";
import { STATUS_ROOM } from "../../shared/layout/barHeights";
import { hostCan } from "../../store/can";
import { useApp, useAppStore, usePicks } from "../../store/context";
import { modelNames, offers } from "../../model/library/models";
import { byPhone, fitsOffered, phoneName } from "../../model/skin/library";
import type { SkinAsk } from "./ask";
import { DeleteSkin } from "../skin-delete";
import { DiscardDraft } from "./DiscardDraft";
import { DraftList } from "./DraftList";
import { DuplicateSkin } from "./DuplicateSkin";
import { NewSkin, type NewSkinPhone } from "./NewSkin";
import { PreviewSkin } from "./PreviewSkin";
import { RenameSkin } from "./RenameSkin";
import { SkinCard } from "./SkinCard";
import { useNarrow } from "./useNarrow";

/** My skins' ways in, on a phone's page their words alone: a section head's actions stand in one row. */
const NARROW_ICON = "@max-[27rem]/page:hidden";

/** My skins' ways in: *New skin…* where the editor can open it (`onNew`), and like Home's *Import phone instance…*, a
 *  skin's file (`.ngfxe-skin`) or folder by the host's picker (`picks`). */
function MineButtons({ onNew, picks }: { onNew?: (() => void) | undefined; picks: boolean }) {
  // New skin…, a ghost as a section head's actions are: its short word, New, under 27rem (432 px), where the three
  // ways in with their whole words need 422 px of window (measured in Chrome: 32 px past a 390-px window, 62 past a
  // 360-px one, the page scrolling sideways); its whole name its tooltip then, and its accessible name always; at least
  // an icon's button wide (a finger's 44 px with its hit area); on a line of their own under the head's title or beside
  // it. Under 27rem the three keep their words without their icons (`NARROW_ICON`): with their icons they were still 4
  // px past a 360-px window, the head's actions never wrapping
  const word = useRef<HTMLSpanElement>(null);
  const shown = useWordsShown(word);
  return (
    <div className="flex flex-wrap items-center justify-end gap-1.5">
      {onNew === undefined ? null : (
        <Tip tip="New skin…" off={shown}>
          <Button
            variant="ghost"
            size="sm"
            className="min-w-control-sm"
            aria-label="New skin…"
            data-skin-new=""
            onClick={onNew}
          >
            <PlusIcon className={NARROW_ICON} />{" "}
            <span ref={word} className="@max-[27rem]/page:hidden">
              New skin…
            </span>
            <span aria-hidden="true" className="hidden @max-[27rem]/page:inline">
              New
            </span>
          </Button>
        </Tip>
      )}
      {picks ? <ImportButtons /> : null}
    </div>
  );
}

/** The host's picker's ways in: a skin's file (`.ngfxe-skin`) or its folder. */
function ImportButtons() {
  const act = useAppStore().getState;
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        data-import=""
        onClick={() => {
          act().pick("skin");
        }}
      >
        <UploadIcon className={NARROW_ICON} /> Import…
      </Button>
      <Button
        variant="ghost"
        size="sm"
        pull="end"
        data-import-folder=""
        onClick={() => {
          act().pick("skin-folder");
        }}
      >
        <FolderOpenIcon className={NARROW_ICON} /> Import folder…
      </Button>
    </>
  );
}

/** My skins' empty row: how to start (*New skin…*, a built-in skin's *Duplicate…*, or the host's picker), its ways
 *  in a sentence: "Make a new one, duplicate a built-in skin below, or import a `.ngfxe-skin` file or its folder." */
function EmptyWords({ make, builtIn, picks }: { make: boolean; builtIn: boolean; picks: boolean }) {
  const file = (
    <>
      a <code className="font-mono">.ngfxe-skin</code> file or its folder
    </>
  );
  // each way in, its first word as the sentence's first and as one after a comma
  const ways: [ReactNode, ReactNode][] = [];
  if (make) ways.push(["Make a new one", "make a new one"]);
  if (builtIn) ways.push(["Duplicate a built-in skin below", "duplicate a built-in skin below"]);
  if (picks) ways.push([<>Import {file}</>, <>import {file}</>]);
  return (
    <>
      No skins of your own yet.
      {ways.map(([first, after], i) => (
        <span key={i}>
          {i === 0 ? " " : i === ways.length - 1 ? ", or " : ", "}
          {i === 0 ? first : after}
          {i === ways.length - 1 ? "." : null}
        </span>
      ))}
    </>
  );
}

/** Where the focus goes when the editor's way back opens the page: the door it was opened by (a selector: the page
 *  is drawn again), its card in view; the page's head where that door is gone. */
let backFromEditor: string | null = null;

/** No skin listed yet. */
const NONE: readonly SkinPackage[] = [];

/** The cards' gallery: cards at least 20rem wide (one on a phone), each three subgrid rows shared by its row. */
const GALLERY = "grid grid-cols-[repeat(auto-fill,minmax(min(20rem,100%),1fr))] gap-3";
const CARD = "row-span-3 grid min-w-0 grid-rows-subgrid gap-y-0";

export function Skins() {
  const store = useAppStore();
  const act = store.getState;
  const skins = useApp((s) => s.skins);
  const support = useApp((s) => s.support);
  const images = useApp((s) => s.images);
  const library = useApp((s) => s.library);
  // the host's picker asks where an export goes: its words say so
  const onComputer = useApp((s) => hostCan(s, "host_files"));
  const exportWords = onComputer ? "Export…" : "Export";
  const picks = usePicks();
  // the page's column (its head's width, the galleries'): narrower than 24 rem (a phone's), smaller tiles
  const column = useRef<HTMLElement>(null);
  const pageColumn = usePageColumn();
  const narrow = useNarrow(column, 24);
  const [ask, setAsk] = useState<SkinAsk | null>(null);
  // the control a dialog was asked from, where the focus returns (the page's head where it is gone)
  const back = useRef<string | null>(null);
  const asked = (a: SkinAsk, from: string | null) => {
    if (from !== null) back.current = from;
    setAsk(a);
  };
  const focusBack = () => {
    // a dialog asked from the one closing (Preview's Duplicate) keeps it
    if (document.querySelector('[role="dialog"][data-state="open"], [role="alertdialog"][data-state="open"]')) return;
    const at = back.current === null ? null : document.querySelector<HTMLElement>(back.current);
    (at ?? document.getElementById("ngfxe-skins-h"))?.focus();
  };
  // the drafts' times said from when the page opened
  const [now] = useState(() => Date.now());
  // back from the editor: the focus on the door it was opened by, once the skins are listed
  const listed = skins !== null;
  useEffect(() => {
    if (!listed || backFromEditor === null) return;
    const at = document.querySelector<HTMLElement>(backFromEditor) ?? document.getElementById("ngfxe-skins-h");
    backFromEditor = null;
    at?.focus();
    at?.scrollIntoView({ block: "center" });
  }, [listed]);
  useEffect(() => {
    act().refreshSkins();
    // the phones' names (the core's table), where the page opens before Home asked for them
    void act().loadSupport();
  }, [act]);
  const names = useMemo(() => modelNames({ support, images, library }), [support, images, library]);
  const nameOf = (product: string) => names.get(product);
  const packages = skins?.packages ?? NONE;
  const mine = byPhone(
    packages.filter((p) => !p.built_in),
    nameOf,
  );
  // a phone Home does not offer has no built-in skin here either; a person's own is always listed
  const builtIn = byPhone(
    packages.filter((p) => p.built_in && fitsOffered(p, (product) => offers(support, product))),
    nameOf,
  );
  const drafts = byPhone(skins?.drafts ?? [], nameOf);
  const editor = flagOn(pageFlags(), "skins.editor");
  // the phones a new skin may fit: those the core runs, as Home names them, by name
  const phones: NewSkinPhone[] = (support?.models ?? [])
    .map((m) => ({ product: m.product, name: phoneName(m.product, nameOf) }))
    .sort((a, b) => a.name.localeCompare(b.name));
  const close = () => {
    setAsk(null);
  };
  /** A control of a skin's card, as a selector (`part`: under the card). */
  const ofCard = (p: SkinPackage, part: string) => `[data-skin-package="${p.id}"] ${part}`;
  const more = (p: SkinPackage) => ofCard(p, 'button[aria-label^="More for"]');
  /** A card's actions: Preview, Duplicate, Edit, Export; a person's own also Rename… and Delete…; an unusable one
   *  only Preview, Export and Delete…. */
  const actionsOf = (p: SkinPackage) => {
    const usable = !(p.skins.length === 0 && p.findings.length > 0);
    return {
      preview: (look: string) => {
        asked({ kind: "preview", pkg: p, look }, ofCard(p, "[data-skin-open]"));
      },
      ...(usable
        ? {
            duplicate: () => {
              asked({ kind: "duplicate", pkg: p }, p.built_in ? ofCard(p, "[data-skin-duplicate]") : more(p));
            },
          }
        : {}),
      ...(editor && usable
        ? {
            edit: () => {
              backFromEditor = ofCard(p, "[data-skin-edit]");
              act().editSkin(p.id, "library");
            },
          }
        : {}),
      exportIt: () => {
        act().exportSkin(p);
      },
      ...(p.built_in
        ? {}
        : {
            ...(usable
              ? {
                  rename: () => {
                    asked({ kind: "rename", pkg: p }, more(p));
                  },
                }
              : {}),
            remove: () => {
              asked({ kind: "delete", pkg: p }, more(p));
            },
          }),
    };
  };
  return (
    <div className="@container/page relative flex h-full flex-col bg-background">
      {/* no door to this page in its own bar: the way back is its door */}
      <HomeBar skins={false} title="Skin editor">
        <HomeWay
          onClick={() => {
            act().goHome();
          }}
        />
      </HomeBar>
      <main
        {...focusRoom}
        className={cn("min-h-0 flex-1 overflow-auto overscroll-contain", STATUS_ROOM.into)}
        // its scrollbar's room kept whether or not it scrolls, so the column stays put as cards come and go
        style={{ scrollbarGutter: "stable" }}
      >
        <div className={pageColumn}>
          <header ref={column}>
            <h2
              id="ngfxe-skins-h"
              tabIndex={-1}
              className="font-heading text-page-title font-semibold tracking-tight outline-none"
            >
              Skin editor
            </h2>
          </header>
          {(skins?.notices ?? []).length > 0 ? (
            <Callout className="flex flex-col gap-1" role="status" data-skin-notices="">
              {(skins?.notices ?? []).map((n) => (
                <span key={n}>{n}</span>
              ))}
            </Callout>
          ) : null}
          {drafts.length > 0 ? (
            <section aria-labelledby="ngfxe-skins-drafts" className="flex flex-col gap-2">
              <SectionHead titleId="ngfxe-skins-drafts">Drafts</SectionHead>
              <DraftList
                drafts={drafts}
                packages={packages}
                nameOf={nameOf}
                now={now}
                {...(editor
                  ? {
                      onResume: (d) => {
                        backFromEditor = `[data-skin-draft="${d.id}"] [data-skin-resume]`;
                        act().editSkin(d.package, "library", d.id);
                      },
                    }
                  : {})}
                onDiscard={(d) => {
                  asked({ kind: "discard", draft: d }, `[data-skin-draft="${d.id}"] [data-skin-discard]`);
                }}
              />
            </section>
          ) : null}
          <section aria-labelledby="ngfxe-skins-mine" className="flex flex-col gap-2">
            {/* its ways in on a line of their own under its title where the two do not fit side by side (a phone's
                window), its title never crushed beside them */}
            <SectionHead
              titleId="ngfxe-skins-mine"
              className="flex-wrap"
              actions={
                editor || picks ? (
                  <MineButtons
                    onNew={
                      editor
                        ? () => {
                            asked({ kind: "new" }, "[data-skin-new]");
                          }
                        : undefined
                    }
                    picks={picks}
                  />
                ) : undefined
              }
            >
              My skins
            </SectionHead>
            {mine.length === 0 ? (
              <Empty variant="row" data-empty="skins">
                <p className="min-w-0">
                  <EmptyWords make={editor} builtIn={builtIn.length > 0} picks={picks} />
                </p>
              </Empty>
            ) : (
              <ul aria-labelledby="ngfxe-skins-mine" className={GALLERY}>
                {mine.map((p) => (
                  <li key={p.id} className={CARD}>
                    <SkinCard pkg={p} nameOf={nameOf} act={actionsOf(p)} exportWords={exportWords} narrow={narrow} />
                  </li>
                ))}
              </ul>
            )}
          </section>
          {builtIn.length > 0 ? (
            <section aria-labelledby="ngfxe-skins-built-in" className="flex flex-col gap-2">
              <SectionHead titleId="ngfxe-skins-built-in">Built in</SectionHead>
              <ul aria-labelledby="ngfxe-skins-built-in" className={GALLERY}>
                {builtIn.map((p) => (
                  <li key={p.id} className={CARD}>
                    <SkinCard pkg={p} nameOf={nameOf} act={actionsOf(p)} exportWords={exportWords} narrow={narrow} />
                  </li>
                ))}
              </ul>
            </section>
          ) : null}
        </div>
      </main>
      <HomeStatusLine />
      <NewSkin
        open={ask?.kind === "new"}
        phones={phones}
        onMake={(n) => {
          // back from the editor, the focus on the door that asked
          backFromEditor = "[data-skin-new]";
          return act().newSkin(n);
        }}
        onClose={close}
        onCloseFocus={focusBack}
      />
      <DuplicateSkin
        ask={ask?.kind === "duplicate" ? ask : null}
        taken={packages.map((p) => p.id)}
        onClose={close}
        onCloseFocus={focusBack}
      />
      <RenameSkin ask={ask?.kind === "rename" ? ask : null} onClose={close} onCloseFocus={focusBack} />
      <DeleteSkin
        ask={ask?.kind === "delete" ? ask : null}
        picker={onComputer}
        onClose={close}
        onCloseFocus={focusBack}
      />
      <DiscardDraft ask={ask?.kind === "discard" ? ask : null} onClose={close} onCloseFocus={focusBack} />
      <PreviewSkin
        ask={ask?.kind === "preview" ? ask : null}
        nameOf={nameOf}
        {...(editor
          ? {
              onEdit: (p: SkinPackage) => {
                backFromEditor = ofCard(p, "[data-skin-open]");
                act().editSkin(p.id, "library");
              },
            }
          : {})}
        onDuplicate={(p) => {
          // the focus's way back stays the card's top, which asked the Preview
          asked({ kind: "duplicate", pkg: p }, null);
        }}
        onClose={close}
        onCloseFocus={focusBack}
      />
    </div>
  );
}

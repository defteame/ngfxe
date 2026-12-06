// SPDX-License-Identifier: MPL-2.0
// Credits and licences: ngfxe's licence and what it carries of others':
// - the music: the built-in sounds' credits (the FM radio's stations, hold music, some callers' tunes), each piece with
//   its author's credit verbatim, its page, licence and the files made of it with their use and changes; the project's
//   own sounds get one line. From the sounds' manifest (`@ngfxe/core/sound-credits.json`, `cargo xtask gen ts`), so the
//   page is the same offline, in the desktop app and on the site; *Copy* gives the lines a video description needs;
// - the pictures and lettering: the skins' photos (Nokia's; About this phone names each), the wordmark's letters and
//   the theme's text fonts (`./lettering.ts`);
// - the software: the source and its licence, and the notices beside the page (`THIRD-PARTY-NOTICES.txt`, `NOTICE.txt`,
//   written by the build; in the desktop app, beside the program);
// - that ngfxe is not affiliated with Nokia. Reached from the Help menu and the palette, and wherever a piece of music
//   is named (`./CreditsLink.tsx`). A chunk of its own (`App.tsx` loads it on first open), so the credits are no part
//   of the first download.

import { CodeBlock } from "@ngfxe/ui-kit/components/code-block";
import { CopyIcon } from "lucide-react";
import { Fragment, useRef, type ReactNode } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { REPOSITORY } from "@ngfxe/brand/project";
import { inDesktop } from "../../core/env";
import { creditText, OTHER_SOUNDS, SOUND_PIECES } from "../../model/sounds/credits";
import { useApp, useAppStore } from "../../store/context";
import { letteringWords } from "./lettering";

/** A part of the page under its head, its own actions there. */
function Part({
  title,
  credits,
  actions,
  children,
}: {
  title: string;
  credits: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="flex flex-col gap-1" aria-label={title} data-credits={credits}>
      <SectionHead actions={actions}>{title}</SectionHead>
      <div className="flex flex-col gap-4">{children}</div>
    </section>
  );
}

/** A link out of the page, in a new tab. */
function Out({ href, children }: { href: string; children: ReactNode }) {
  return (
    <TextLink href={href} target="_blank" rel="noreferrer">
      {children}
    </TextLink>
  );
}

/** A credit's text, its addresses breaking after a "/" (inside a word only where the word alone is wider than the
 *  line). */
function slashBreaks(text: string): ReactNode {
  const parts = text.split(/(?<=\/)/);
  return parts.map((part, i) => (
    <Fragment key={i}>
      {part}
      {i < parts.length - 1 ? <wbr /> : null}
    </Fragment>
  ));
}

export function CreditsDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "credits");
  const close = () => {
    store.getState().closeDialog();
  };
  const music = SOUND_PIECES;
  const desktop = inDesktop();
  // its text takes the keyboard as it opens: read from its top, Copy credits not the first thing a key presses
  const text = useRef<HTMLDivElement>(null);
  return (
    <Dialog
      open={open}
      onClose={close}
      wide
      title="Credits and licences"
      description="Others' work in ngfxe, each under its own licence."
      initialFocus={() => text.current}
    >
      {/* the dialog's body scrolls it: one scrollbar, inside the frame */}
      <div
        ref={text}
        tabIndex={-1}
        // its text focused as it opens draws no ring and scrolls nothing
        onFocus={(e) => {
          if (e.target === e.currentTarget) e.stopPropagation();
        }}
        className="flex flex-col gap-6 outline-none"
        data-credits-text=""
      >
        <Part
          title="Music"
          credits="music"
          actions={
            <Button
              variant="ghost"
              size="sm"
              pull="end"
              onClick={() => {
                store.getState().copyText(music.map(creditText).join("\n\n"), "Credits");
              }}
            >
              <CopyIcon aria-hidden="true" />
              Copy credits
            </Button>
          }
        >
          <p className="text-note text-muted-foreground">
            Each piece of music is under its own licence, credited as its author asks.
          </p>
          {music.map((p) => (
            <section key={p.title} className="flex flex-col gap-1.5" aria-label={p.title}>
              <div className="flex items-center justify-between gap-3">
                <h4 className="text-body font-strong">
                  {p.title} <span className="font-normal text-muted-foreground">— {p.author}</span>
                </h4>
                {p.credit.length > 0 ? (
                  <Button
                    size="xs"
                    variant="ghost"
                    pull="end"
                    onClick={() => {
                      store.getState().copyText(creditText(p), `${p.title}'s credit`);
                    }}
                  >
                    <CopyIcon aria-hidden="true" />
                    Copy
                  </Button>
                ) : null}
              </div>
              {p.credit.length > 0 ? (
                <CodeBlock className="wrap-break-word">{slashBreaks(creditText(p))}</CodeBlock>
              ) : null}
              {/* the dot held to the link after it (a no-break space), so a wrapped line never ends on it */}
              <p className="text-note text-muted-foreground">
                {p.page !== "" ? (
                  <>
                    <Out href={p.page}>Its page</Out>
                    <span aria-hidden="true">{" ·\u00a0"}</span>
                  </>
                ) : null}
                <Out href={p.licence.url}>{p.licence.words}</Out>
              </p>
              <ul className="flex flex-col gap-0.5 text-note text-muted-foreground">
                {p.uses.map((u) => (
                  <li key={u.file}>
                    <span className="text-foreground">{u.use}</span> — {u.changes}
                  </li>
                ))}
              </ul>
            </section>
          ))}
          <p className="text-note text-muted-foreground" data-credits="others">
            {OTHER_SOUNDS}
          </p>
        </Part>
        <Part title="Pictures and lettering" credits="pictures">
          <p className="text-note text-muted-foreground">
            Skin photos: Nokia&apos;s press photographs. Wordmark: “Nokia Cellphone FC” by Zeh Fernando.{" "}
            {letteringWords()}
          </p>
        </Part>
        <Part title="Software" credits="software">
          <p className="text-note text-muted-foreground">
            Source: <Out href={REPOSITORY}>its repository</Out> (Mozilla Public License 2.0). Notices:{" "}
            {desktop ? (
              "LICENSE.txt, NOTICE.txt and THIRD-PARTY-NOTICES.txt, beside the program."
            ) : (
              <>
                <Out href="THIRD-PARTY-NOTICES.txt">the third-party notices</Out> ·{" "}
                <Out href="NOTICE.txt">ngfxe&apos;s notice</Out>.
              </>
            )}
          </p>
        </Part>
        <p className="text-note text-muted-foreground" data-credits="nokia">
          Not affiliated with Nokia. Nokia and its phones&apos; names are trademarks of their owners.
        </p>
      </div>
    </Dialog>
  );
}

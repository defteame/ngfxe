// SPDX-License-Identifier: MPL-2.0
// Credits and notices: who and what ngfxe stands on, and the notices of what it carries:
// - contributors: who brought a phone or a part of the app in (`@ngfxe/brand/project`'s `CONTRIBUTORS`, the README's
//   words, a test holding the two the same);
// - thanks: the README's acknowledgements, each table under its heading and the README's words before it, a line for
//   each source, linked (`@ngfxe/core/thanks.json`, `cargo xtask gen thanks`, through `../../model/credits/thanks.ts`,
//   so the README is the one place to edit them), and the README's own words on how each is used;
// - the music: the built-in sounds' credits (the FM radio's stations, hold music, some callers' tunes), each piece with
//   its author's credit verbatim, its page, licence and the files made of it with their use and changes; the project's
//   own sounds get one line. From the sounds' manifest (`@ngfxe/core/sound-credits.json`, `cargo xtask gen ts`), so the
//   page is the same offline, in the desktop app and on the site; *Copy* gives the lines a video description needs;
// - the pictures: each skin package's pictures, whose each is and where it was published (the library's packages,
//   `SkinPackage.pictures`, in Start new's order), those under a licence with it, the press pictures under their terms,
//   each terms said once (`./pictures.ts`); the wordmark's letters and the theme's text fonts (`./lettering.ts`);
// - the software: the source and its licence, and the notices the build writes beside the page
//   (`THIRD-PARTY-NOTICES.txt`, `NOTICE.txt`, `LICENSE.txt`; in the desktop app beside the program, *Show the files*
//   opening its folder);
// - that ngfxe is not affiliated with Nokia. Reached from the top bars' Credits, the Help menu and the palette, and
//   wherever a piece of music is named (`./CreditsLink.tsx`). A chunk of its own (`App.tsx` loads it on first open), so
//   the credits are no part of the first download.

import { CodeBlock } from "@ngfxe/ui-kit/components/code-block";
import { CopyIcon } from "lucide-react";
import { Fragment, useEffect, useRef, type ReactNode } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { Button } from "@ngfxe/ui-kit/components/button";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";
import { CONTRIBUTORS, creditPieces, REPOSITORY } from "@ngfxe/brand/project";
import type { SkinPackage } from "@ngfxe/core";
import { inDesktop } from "../../core/env";
import { THANKS } from "../../model/credits/thanks";
import { CREDITS_TITLE } from "../../model/credits/words";
import { creditText, OTHER_SOUNDS, SOUND_PIECES } from "../../model/sounds/credits";
import { useApp, useAppStore, useCore } from "../../store/context";
import { letteringWords } from "./lettering";
import { type CreditedPackage, DOT, type PictureLine, pictureGroups } from "./pictures";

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
function Out({
  href,
  className,
  ring,
  children,
}: {
  href: string;
  className?: string;
  ring?: "apart" | "edge";
  children: ReactNode;
}) {
  return (
    <TextLink href={href} target="_blank" rel="noreferrer" className={className} {...(ring ? { ring } : {})}>
      {typeof children === "string" ? wholeWords(children) : children}
    </TextLink>
  );
}

/** Whether a link has a bracket right beside its words (the text before it ends with one, or the text after starts
 *  with one): its focus ring then stands on its words' edge (`TextLink`'s `ring="edge"`), clear of the bracket. */
function bracketed(before: string | undefined, after: string | undefined): boolean {
  return /[([]$/.test(before ?? "") || /^[)\]]/.test(after ?? "");
}

/** A list's row: wrapped, its next lines stand in from its first (a hanging indent), so a row that wraps never reads
 *  as two. */
const ROW = "pl-4 -indent-4";

/** Words that follow others in a sentence: their first letter small ("The whole piece" after a dash). */
function lowerFirst(words: string): string {
  return words.charAt(0).toLowerCase() + words.slice(1);
}

/** A picture line's licence after its words: its page linked, where there is one. */
function Licence({ licence }: { licence: PictureLine["licence"] }) {
  if (licence === null) return null;
  return (
    <>
      {DOT}
      {licence.href === null ? licence.name : <Out href={licence.href}>{licence.name}</Out>}
    </>
  );
}

/** A picture line's sources after its words: one named "source"; several numbered, held together on one line, each
 *  number a box a finger can hit (24 px wide, its line's height and the kit's band above and below). */
function Sources({ sources }: { sources: PictureLine["sources"] }) {
  const [only] = sources;
  if (only === undefined) return null;
  if (sources.length === 1) {
    return (
      <>
        {DOT}
        <Out href={only.href}>source</Out>
      </>
    );
  }
  return (
    <>
      {DOT}
      <span className="whitespace-nowrap">
        sources:
        {sources.map((s) => (
          <Out key={s.href} href={s.href} className="inline-block min-w-6 text-center indent-0 after:inset-x-0">
            {s.name}
          </Out>
        ))}
      </span>
    </>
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

/** Words with each hyphenated one kept whole: "djr-747", "64-bit" and "THIRD-PARTY-NOTICES.txt" never split at a
 *  hyphen. */
function wholeWords(text: string): ReactNode {
  return text.split(/(\S*-\S*)/).map((part, i) =>
    i % 2 === 1 ? (
      <span key={i} className="whitespace-nowrap">
        {part}
      </span>
    ) : (
      part
    ),
  );
}

/** A source's words as the README has them: each link a link out, the rest as it is, each hyphenated word kept whole;
 *  `whole`, each link's words kept on one line too ("pull request #110"). */
function SourceWords({
  pieces,
  whole = false,
}: {
  pieces: readonly { text: string; href?: string }[];
  whole?: boolean;
}) {
  return pieces.map((p, i) =>
    p.href === undefined ? (
      <Fragment key={i}>{wholeWords(p.text)}</Fragment>
    ) : (
      <Out
        key={i}
        href={p.href}
        {...(whole ? { className: "whitespace-nowrap" } : {})}
        {...(bracketed(pieces[i - 1]?.text, pieces[i + 1]?.text) ? { ring: "edge" as const } : {})}
      >
        {p.text}
      </Out>
    ),
  );
}

/** The packages that carry pictures with credits (`./pictures.ts` puts them in Start new's order). */
function credited(packages: readonly SkinPackage[]): CreditedPackage[] {
  return packages
    .filter((p) => (p.pictures ?? []).length > 0)
    .map((p) => ({ title: p.title, builtIn: p.built_in, pictures: p.pictures ?? [] }));
}

const NO_PACKAGES: readonly SkinPackage[] = [];

export function CreditsDialog() {
  const store = useAppStore();
  const core = useCore();
  const open = useApp((s) => s.dialog === "credits");
  const packages = useApp((s) => s.skins?.packages ?? NO_PACKAGES);
  const listed = useApp((s) => s.skins !== null);
  // the skins' pictures come with the library: listed as the dialog opens where nothing has asked for it yet
  useEffect(() => {
    if (open && !listed) store.getState().refreshSkins();
  }, [open, listed, store]);
  const close = () => {
    store.getState().closeDialog();
  };
  // closed: the keyboard back on what opened it (`useOpenerFocus`: the bar's Credits, the Settings menu's button),
  // else, opened where nothing stays to take it back (the palette), on the running phone
  const giveBack = useOpenerFocus(open);
  const closeFocus = () => {
    const back = new Event("focus-back", { cancelable: true });
    giveBack(back);
    if (back.defaultPrevented || store.getState().phone === null) return;
    document.querySelector<HTMLElement>("[data-phone-keys]")?.focus({ preventScroll: true });
  };
  const music = SOUND_PIECES;
  const desktop = inDesktop();
  // the pictures under a licence, then the press pictures under their terms, each terms said once
  const groups = pictureGroups(credited(packages));
  // its text takes the keyboard as it opens: read from its top, Copy credits not the first thing a key presses
  const text = useRef<HTMLDivElement>(null);
  return (
    <Dialog
      open={open}
      onClose={close}
      wide
      title={CREDITS_TITLE}
      description="Who and what ngfxe stands on, each under its own licence."
      initialFocus={() => text.current}
      onCloseFocus={closeFocus}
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
        {CONTRIBUTORS.length > 0 ? (
          <Part title="Contributors" credits="contributors">
            <ul className="flex flex-col gap-1 text-note text-muted-foreground">
              {CONTRIBUTORS.map((c) => (
                <li key={c.words} className={ROW}>
                  <SourceWords pieces={creditPieces(c.words)} whole />
                </li>
              ))}
            </ul>
          </Part>
        ) : null}
        <Part title="Thanks" credits="thanks">
          {/* each table under its heading and the README's words before it, a line for each source, so a name is
              found by the eye */}
          {THANKS.map((g) => (
            <div key={g.title} className="flex flex-col gap-1 text-note text-muted-foreground" data-thanks={g.title}>
              <p>
                <span className="text-foreground">{g.title}</span>
                {g.note === undefined ? null : (
                  <>
                    : <SourceWords pieces={g.note} />
                  </>
                )}
              </p>
              <ul className="flex flex-col gap-0.5">
                {g.sources.map((s, i) => (
                  <li key={i} className={ROW}>
                    <SourceWords pieces={s} />
                  </li>
                ))}
              </ul>
            </div>
          ))}
          <p className="text-note text-muted-foreground">
            How each is used: <Out href={`${REPOSITORY}#acknowledgements`}>the acknowledgements in the README</Out>.
          </p>
        </Part>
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
                <h4 className="text-body">
                  {p.title} <span className="text-muted-foreground">— {p.author}</span>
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
                <CodeBlock className="wrap-break-word">
                  {creditText(p)
                    .split("\n")
                    .map((line, i) => (
                      <span key={i} className={cn("block", ROW)}>
                        {slashBreaks(line)}
                      </span>
                    ))}
                </CodeBlock>
              ) : null}
              {/* the dot held to the link before it (`DOT`), so a wrapped line never starts with it */}
              <p className="text-note text-muted-foreground">
                {p.page !== "" ? (
                  <>
                    <Out href={p.page}>Its page</Out>
                    <span aria-hidden="true">{DOT}</span>
                  </>
                ) : null}
                <Out href={p.licence.url}>{p.licence.words}</Out>
              </p>
              <ul className="flex flex-col gap-0.5 text-note text-muted-foreground">
                {p.uses.map((u) => (
                  <li key={u.file} className={ROW}>
                    <span className="text-foreground">{u.use}</span> — {lowerFirst(u.changes)}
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
          {/* those under a licence first, with it; then the press pictures under their terms, each terms said once over
              the pictures on them, so a package with pictures on two shows each under its own */}
          {groups.map((g) => (
            <div
              key={g.terms ?? ""}
              className="flex flex-col gap-1 text-note text-muted-foreground"
              data-credits-group={g.terms === null ? "licensed" : g.quoted ? "terms" : "unknown"}
            >
              {g.terms === null ? null : (
                <p>
                  {g.quoted ? (
                    <>Press pictures, on their publisher&apos;s terms: “{g.terms}”</>
                  ) : (
                    <>
                      Press pictures with terms{" "}
                      {/[.!?]$/.test(g.terms) ? lowerFirst(g.terms) : `${lowerFirst(g.terms)}.`}
                    </>
                  )}
                </p>
              )}
              <ul className="flex flex-col gap-1">
                {g.lines.map(({ title, line }, i) => (
                  <li key={`${title}-${String(i)}`} className={ROW} data-credits-skin={title}>
                    <span className="text-foreground">{title}:</span> {line.words}
                    <Licence licence={line.licence} />
                    <Sources sources={line.sources} />
                  </li>
                ))}
              </ul>
            </div>
          ))}
          <p className="text-note text-muted-foreground">
            Wordmark: “Nokia Cellphone FC” by Zeh Fernando, marked “100% Free” on{" "}
            <Out href="https://www.dafont.com/nokia-cellphone.font">its dafont page</Out>. {letteringWords()}
          </p>
        </Part>
        <Part title="Software" credits="software">
          <p className="text-note text-muted-foreground">
            Source: <Out href={REPOSITORY}>ngfxe&apos;s repository</Out> (Mozilla Public License 2.0). Notices:{" "}
            {desktop ? (
              wholeWords("LICENSE.txt, NOTICE.txt and THIRD-PARTY-NOTICES.txt, beside the program.")
            ) : (
              <>
                <Out href="THIRD-PARTY-NOTICES.txt">the third-party notices</Out>
                {DOT}
                <Out href="NOTICE.txt">ngfxe&apos;s notice</Out>
                {DOT}
                <Out href="LICENSE.txt">its licence</Out>.
              </>
            )}
          </p>
          {desktop && core.openFolder ? (
            <div>
              <Button
                variant="outline"
                size="sm"
                data-credits-files=""
                onClick={() => {
                  core.openFolder?.("program:");
                }}
              >
                Show the files
              </Button>
            </div>
          ) : null}
        </Part>
        <p className="text-note text-muted-foreground" data-credits="nokia">
          Not affiliated with Nokia. Nokia and its phones&apos; names are trademarks of their owners.
        </p>
      </div>
    </Dialog>
  );
}

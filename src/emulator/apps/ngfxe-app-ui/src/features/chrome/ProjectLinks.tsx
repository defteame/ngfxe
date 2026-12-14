// SPDX-License-Identifier: MPL-2.0
// The app's links in its top bars, beside the tools at the bar's right: Guide (the quick guide, a dialog), Privacy (the
// notice's words in a small dialog), Credits (*Credits and notices*, a dialog), the landing site where the page's
// environment names one (same tab), the source on GitHub (a new tab) and *Try other projects* (a dialog of other
// people's projects, `../emulators`). Each is its words alone, with no icon: a link the bar has no room for gives way
// whole, never down to a sign (into the Settings menu on Home, `../theme/LinksMenuItems.tsx`; a running phone's Help
// menu has them all), and the bar that holds them says which, and when. A 44 px target under a finger. The desktop
// app's bar has Guide, Privacy, Credits and *Try other projects* (its window has no tabs for the project's own pages).

import { memo } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { Separator } from "@ngfxe/ui-kit/components/form";
import { GUIDE_TITLE, GUIDE_WORD } from "../../model/guide/quickGuide";
import { PRIVACY_TITLE } from "../../model/privacy/notice";
import { CREDITS_TITLE, CREDITS_WORD } from "../../model/credits/words";
import { EMULATORS_WORDS } from "../../model/emulators/words";
import { REPOSITORY, REPOSITORY_HOST } from "@ngfxe/brand/project";
import { cn } from "@ngfxe/ui-kit/utils";
import { inDesktop, siteName, siteOf } from "../../core/env";
import { pageEnv } from "../../core/flags";
import { useAppStore } from "../../store/context";

/** A link's look: the bar's quiet ghost, a finger's 44 px. */
const LOOK = cn(
  buttonVariants({ variant: "ghost", size: "sm" }),
  "px-2 text-muted-foreground no-underline hover:text-foreground",
  "min-h-control-sm min-w-control-sm",
);

/** The links that give way, by name; Privacy never does. */
export type LinkName = "guide" | "credits" | "site" | "source" | "emulators";

/** One link out: its words, and its accessible name (`className`: the classes that hide it). */
function ProjectLink(props: {
  href: string;
  name: string;
  label: string;
  newTab: boolean;
  at: string;
  className?: string | undefined;
}) {
  return (
    <a
      href={props.href}
      aria-label={props.label}
      data-project-link={props.at}
      {...(props.newTab ? { target: "_blank", rel: "noreferrer" } : {})}
      className={cn(LOOK, props.className)}
    >
      <span data-bar-word="">{props.name}</span>
    </a>
  );
}

/** A dialog of the page's in a link's place and look: its word, its name (the dialog's title, holding the word). */
function DialogLink(props: {
  dialog: "privacy" | "guide" | "emulators" | "credits";
  name: string;
  word: string;
  className?: string | undefined;
}) {
  const store = useAppStore();
  return (
    <button
      type="button"
      aria-label={props.name}
      data-project-link={props.dialog}
      className={cn(LOOK, props.className)}
      onClick={() => {
        store.getState().openDialog(props.dialog);
      }}
    >
      <span data-bar-word="">{props.word}</span>
    </button>
  );
}

/** The links between rules: Guide, Privacy (unless `privacy` is false), Credits, the website and the source in a
 *  browser, and *Try other projects*. `shown`: which of those that give way the bar holds now (each by default), as it
 *  measures its room; `hidden`: the classes that hide each where the bar's width has no room for it (container
 *  queries); `rule`, the rule before them; `after`, the rule after them (none where not given). */
export const ProjectLinks = memo(function ProjectLinks({
  shown = {},
  hidden = {},
  rule,
  after,
  privacy = true,
}: {
  shown?: Partial<Readonly<Record<LinkName, boolean>>>;
  hidden?: Partial<Readonly<Record<LinkName, string>>>;
  rule?: string | undefined;
  after?: string | undefined;
  privacy?: boolean;
}) {
  const desktop = inDesktop();
  const site = siteOf(pageEnv());
  const holds = (l: LinkName) => shown[l] !== false;
  return (
    <span className="flex shrink-0 items-center gap-0.5" data-project-links="">
      {/* each rule centred in its gap: a link's words sit 8 px inside its box (its padding), the rule's own margin
          makes up the rest */}
      <Separator orientation="vertical" length="short" className={cn("mr-2", rule)} />
      {holds("guide") ? (
        <DialogLink dialog="guide" name={GUIDE_TITLE} word={GUIDE_WORD} className={hidden.guide} />
      ) : null}
      {privacy ? <DialogLink dialog="privacy" name={PRIVACY_TITLE} word={PRIVACY_TITLE} /> : null}
      {holds("credits") ? (
        <DialogLink dialog="credits" name={CREDITS_TITLE} word={CREDITS_WORD} className={hidden.credits} />
      ) : null}
      {/* the desktop app's window has no tabs to open the project's pages in */}
      {desktop || site === null || !holds("site") ? null : (
        <ProjectLink
          href={site}
          name={siteName(site)}
          label={siteName(site)}
          newTab={false}
          at="site"
          className={hidden.site}
        />
      )}
      {desktop || !holds("source") ? null : (
        <ProjectLink
          href={REPOSITORY}
          name={REPOSITORY_HOST}
          label="GitHub"
          newTab
          at="source"
          className={hidden.source}
        />
      )}
      {/* other people's projects, in a dialog of their links (from the desktop app in the system's browser) */}
      {holds("emulators") ? (
        <DialogLink dialog="emulators" name={EMULATORS_WORDS} word={EMULATORS_WORDS} className={hidden.emulators} />
      ) : null}
      {after === undefined ? null : <Separator orientation="vertical" length="short" className={cn("mr-1", after)} />}
    </span>
  );
});

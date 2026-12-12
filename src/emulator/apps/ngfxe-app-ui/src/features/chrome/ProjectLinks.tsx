// SPDX-License-Identifier: MPL-2.0
// The app's links in its top bars, beside the tools at the bar's right: Guide (the quick guide, a dialog), Privacy (the
// notice's words in a small dialog), the landing site where the page's environment names one (same tab), the source
// on GitHub (a new tab) and *Try other emulators* (a dialog of other people's emulators, `../emulators`). Each its icon
// and name where the bar has room for the names, its icon alone with a tooltip where it has not (the bar that holds
// them says which), a 44 px target under a finger. The desktop app's bar has Guide, Privacy and *Try other emulators*
// (its window has no tabs for the project's own pages); a running phone's Help menu has the guide, the website, the
// source and *Try other emulators* too.

import { CircleHelpIcon, CodeIcon, GlobeIcon, ShieldCheckIcon, UsersIcon } from "lucide-react";
import { memo, useRef, type ReactNode } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { Separator } from "@ngfxe/ui-kit/components/form";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { GUIDE_TITLE, GUIDE_WORD } from "../../model/guide/quickGuide";
import { PRIVACY_TITLE } from "../../model/privacy/notice";
import { EMULATORS_WORDS } from "../../model/emulators/words";
import { REPOSITORY, REPOSITORY_HOST } from "@ngfxe/brand/project";
import { cn } from "@ngfxe/ui-kit/utils";
import { inDesktop, siteName, siteOf } from "../../core/env";
import { pageEnv } from "../../core/flags";
import { useAppStore } from "../../store/context";
import { useWordsShown } from "./wordsShown";

/** A link's look: the bar's quiet ghost, a finger's 44 px. */
const LOOK = cn(
  buttonVariants({ variant: "ghost", size: "sm" }),
  "gap-1.5 px-2 text-muted-foreground no-underline hover:text-foreground has-[>svg]:px-2",
  "min-h-control-sm min-w-control-sm",
);

/** One link: its icon, its name (`named`: the classes that hide it where the bar has no room), its tooltip (only where
 *  the name is hidden) and accessible name (`className`: the classes that hide the link itself). */
function ProjectLink(props: {
  href: string;
  name: string;
  label: string;
  icon: ReactNode;
  newTab: boolean;
  at: string;
  named: string;
  className?: string | undefined;
}) {
  const name = useRef<HTMLSpanElement>(null);
  const nameShown = useWordsShown(name);
  return (
    <Tip tip={props.label} off={nameShown}>
      <a
        href={props.href}
        aria-label={props.label}
        data-project-link={props.at}
        {...(props.newTab ? { target: "_blank", rel: "noreferrer" } : {})}
        className={cn(LOOK, props.className)}
      >
        {props.icon}
        <span ref={name} className={props.named} data-bar-word="">
          {props.name}
        </span>
      </a>
    </Tip>
  );
}

/** A dialog of the page's in a link's place and look: its icon, its word (`named`: the classes that hide it where the
 *  bar has no room), its name (its tooltip, only where the word is hidden). */
function DialogLink(props: {
  dialog: "privacy" | "guide" | "emulators";
  name: string;
  word: string;
  icon: ReactNode;
  named: string;
  className?: string | undefined;
}) {
  const store = useAppStore();
  const name = useRef<HTMLSpanElement>(null);
  const nameShown = useWordsShown(name);
  return (
    <Tip tip={props.name} off={nameShown}>
      <button
        type="button"
        aria-label={props.name}
        data-project-link={props.dialog}
        className={cn(LOOK, props.className)}
        onClick={() => {
          store.getState().openDialog(props.dialog);
        }}
      >
        {props.icon}
        <span ref={name} className={props.named} data-bar-word="">
          {props.word}
        </span>
      </button>
    </Tip>
  );
}

/** The links between rules: Guide (unless `guide` is false), Privacy (unless `privacy` is false), the website and the
 *  source in a browser, and *Try other emulators*. The classes that hide what a tight bar has no room for: `away`, the
 *  website, the source and *Try other emulators*; `siteAway`, the website alone (the wordmark links to it too);
 *  `guideAway`, Guide; `named`, the links' names (shown by default); `emulatorsNamed`, *Try other emulators*' own name,
 *  where it gives way before the others' (else `named`); `rule`, the rule before them; `after`, the rule after them
 *  (none where not given). */
export const ProjectLinks = memo(function ProjectLinks({
  away,
  siteAway,
  guideAway,
  named = "",
  emulatorsNamed = named,
  rule,
  after,
  guide = true,
  privacy = true,
}: {
  away?: string | undefined;
  siteAway?: string | undefined;
  guideAway?: string | undefined;
  named?: string | undefined;
  emulatorsNamed?: string | undefined;
  rule?: string | undefined;
  after?: string | undefined;
  guide?: boolean;
  privacy?: boolean;
}) {
  const desktop = inDesktop();
  const site = siteOf(pageEnv());
  return (
    <span className="flex shrink-0 items-center gap-0.5" data-project-links="">
      <Separator orientation="vertical" length="short" className={cn("mr-1 ml-0.5", rule)} />
      {guide ? (
        <DialogLink
          dialog="guide"
          name={GUIDE_TITLE}
          word={GUIDE_WORD}
          icon={<CircleHelpIcon aria-hidden="true" />}
          named={named}
          className={guideAway}
        />
      ) : null}
      {privacy ? (
        <DialogLink
          dialog="privacy"
          name={PRIVACY_TITLE}
          word={PRIVACY_TITLE}
          icon={<ShieldCheckIcon aria-hidden="true" />}
          named={named}
        />
      ) : null}
      <span className={cn("flex items-center gap-0.5", away)} data-project-away="">
        {/* the desktop app's window has no tabs to open the project's pages in */}
        {desktop || site === null ? null : (
          <ProjectLink
            href={site}
            name={siteName(site)}
            label={siteName(site)}
            icon={<GlobeIcon aria-hidden="true" />}
            newTab={false}
            at="site"
            named={named}
            className={siteAway}
          />
        )}
        {desktop ? null : (
          <ProjectLink
            href={REPOSITORY}
            name={REPOSITORY_HOST}
            label="GitHub"
            icon={<CodeIcon aria-hidden="true" />}
            newTab
            at="source"
            named={named}
          />
        )}
        {/* other people's emulators, in a dialog of their links (from the desktop app in the system's browser) */}
        <DialogLink
          dialog="emulators"
          name={EMULATORS_WORDS}
          word={EMULATORS_WORDS}
          icon={<UsersIcon aria-hidden="true" />}
          named={emulatorsNamed}
        />
      </span>
      {after === undefined ? null : (
        <Separator orientation="vertical" length="short" className={cn("mr-0.5 ml-1", after)} />
      )}
    </span>
  );
});

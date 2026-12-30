// SPDX-License-Identifier: MPL-2.0
// The top bar of Home, a model's page and the Skins page: at its left the name and what the page puts beside it (a
// model's way back); at its right the tools (Skin editor, then between rules the links: Guide, Privacy, Credits, the
// website, the source, *Try other projects*, `./ProjectLinks.tsx`; then the palette's hint, the keyboard map's editor,
// Settings), 44 px each way under touch (`--spacing-target`). It spans the window on every page, as the phone's and the
// editor's bars do, the page's column centred under it (`docs/architecture/ui.md`). The running phone has its own
// (`./TopBar.tsx`).

import { KeyboardIcon, SwatchBookIcon } from "lucide-react";
import { useRef, type ReactNode } from "react";
import { useStore } from "zustand";

import { Button } from "@ngfxe/ui-kit/components/button";
import { PaletteHint } from "@ngfxe/ui-kit/components/palette-hint";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useTouch } from "../../shared/layout/touch";
import { isEarly } from "../../model/library/families";
import { useApp, useAppStore } from "../../store/context";
import { installStore } from "../../store/install";
import { inDesktop, siteOf } from "../../core/env";
import { pageEnv } from "../../core/flags";
import { ThemeMenu, type AwayLinks } from "../theme";
import { BarCrumb } from "./BarCrumb";
import { TopBar } from "./TopBar";
import { useGiveWay } from "./giveWay";
import { Brand } from "./Brand";
import { usePaletteHint } from "./paletteHint";
import { ProjectLinks } from "./ProjectLinks";
import { useWordsShown } from "./wordsShown";

/** How many of the bar's parts may give way (`useGiveWay`), in order: Skin editor's word, *Try other projects*, the
 *  source, the website, *Overrides*, the environment's name with the title's own room, Credits, Guide. Skin editor
 *  never does (its icon stays: the bar is its door, and the palette's *Skin editor* opens it too), nor Privacy. */
const GIVE_WAY = 8;

/** The top bar of Home, a model's page and the Skins page. `children`: beside the name (a way back); `title`: the
 *  page's title after it, whole or not at all (`./BarCrumb.tsx`); `titled`: a title in the way back's own words (the
 *  skin editor's crumb), which the bar makes room for as for `title`; `privacy`: Privacy among the links (on every page
 *  now; false leaves it out); `skins`: the Skins button (not on the Skins page, whose way back leads there). */
export function HomeBar({
  children,
  title,
  titled = title !== undefined,
  privacy = true,
  skins = true,
}: {
  children?: ReactNode;
  title?: string;
  titled?: boolean;
  privacy?: boolean;
  skins?: boolean;
}) {
  const store = useAppStore();
  const hint = usePaletteHint();
  // Skins' word: its tooltip names the icon only while the word is hidden
  const skinsWord = useRef<HTMLSpanElement>(null);
  const skinsWordShown = useWordsShown(skinsWord);
  // a finger's target: the tools 44 px each way under touch
  const finger = useTouch() ? "min-h-target min-w-target" : undefined;
  // a phone-shaped window (a phone's, upright or turned on its side) has no keyboard to map
  const phoneShaped = useShellLayout().phoneShaped;
  // what gives way where the bar has no room, in order, nothing running past its end: Skin editor's word (its icon
  // stays, a tooltip naming it under a mouse), then the links, each whole, into the Settings menu (a link is its words
  // alone): *Try other projects*, the source, the website (the wordmark links to it too); then *Overrides*; then
  // the environment's name, and the page's title where it still has no room; then Credits and last Guide; never Skin
  // editor or Privacy
  const bar = useRef<HTMLElement>(null);
  const away = useGiveWay(bar, GIVE_WAY, phoneShaped);
  const words = away >= 1 ? "hidden" : "";
  const shown = { emulators: away < 2, source: away < 3, site: away < 4, credits: away < 7, guide: away < 8 };
  // the links away from the bar, in the Settings menu (the desktop app's bar has neither the website nor the source);
  // the Android app's download on Android is always there but on the page of a model the app doesn't run
  const browser = !inDesktop();
  const site = siteOf(pageEnv());
  const apart = useApp((s) => s.route === "model" && isEarly(s.flow.product ?? ""));
  const android = useStore(installStore, (s) => s.android !== null) && !apart;
  const links: AwayLinks = {
    android,
    guide: !shown.guide,
    credits: !shown.credits,
    site: browser && !shown.site ? site : null,
    source: browser && !shown.source,
    emulators: !shown.emulators,
  };
  return (
    // what runs past the bar's end as it gives way is cut here and gives the page no scrollbars: they would take 8 px
    // of the bar's own room (`./giveWay.ts`)
    <div className="shrink-0 overflow-x-clip">
      <TopBar ref={bar} giveWay={away}>
        <h1 className="contents">
          <Brand badgesAway={away >= 6 ? 2 : away >= 5 ? 1 : 0} />
        </h1>
        {/* the page's title keeps its room while Skin editor's word, the links out (the other projects, the source, the
            website) and *Overrides* are in the bar: they give way before it does */}
        {children !== undefined ? (
          <BarCrumb title={title} kept={away < 6}>
            {children}
          </BarCrumb>
        ) : null}
        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          {/* Skin editor: word and icon where the bar has room, the icon alone where it has not; in sight at every width
              (the Skins page's door; the palette's *Skin editor* opens it too) */}
          {skins ? (
            <span className="flex" data-give-way-part="skins">
              <Tip tip="Skin editor" off={skinsWordShown}>
                <Button
                  variant="ghost"
                  size="sm"
                  className={cn("min-w-control-sm", finger)}
                  aria-label="Skin editor"
                  onClick={() => {
                    store.getState().openSkins();
                  }}
                >
                  <SwatchBookIcon />{" "}
                  <span ref={skinsWord} className={words} data-bar-word="">
                    Skin editor
                  </span>
                </Button>
              </Tip>
            </span>
          ) : null}
          {/* the links after Skin editor, a rule either side, each its words; under 360 px the website is left to the
              wordmark, which links to it too; where the bar has no room each gives way whole into the Settings menu, in
              the order above (never Privacy), and the rules with them where they part nothing else */}
          <ProjectLinks
            shown={shown}
            hidden={{ site: "@max-[22.5rem]/page:hidden" }}
            rule={skins ? undefined : "hidden"}
            after={away >= GIVE_WAY && !privacy ? "hidden" : "@max-[30rem]/page:hidden"}
            privacy={privacy}
          />
          {/* the keyboard tools are not on a phone-shaped window, as on a phone's view (an attached keyboard's Ctrl+K
              opens the palette, the key map's editor in it), nor on any phone-sized one, so the links keep their room */}
          <span className={cn("flex items-center gap-1.5 @max-[40rem]/page:hidden", phoneShaped && "hidden")}>
            {/* a field from 768 px on, from 1024 px where the bar holds a page title too */}
            <PaletteHint {...hint} from={titled ? "page-5xl" : "page-3xl"} />
            <Tip tip="Edit keyboard map">
              <Button
                variant="ghost"
                size="icon-sm"
                className={finger}
                aria-label="Edit keyboard map…"
                onClick={() => {
                  store.getState().openDialog("editor");
                }}
              >
                <KeyboardIcon />
              </Button>
            </Tip>
          </span>
          <ThemeMenu className={finger} links={links} />
        </div>
      </TopBar>
    </div>
  );
}

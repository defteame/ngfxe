// SPDX-License-Identifier: MPL-2.0
// The top bar of Home, a model's page and the Skins page: at its left the name and what the page puts beside it (a
// model's way back); at its right the tools (Skin editor, then between rules the links: Guide, Privacy, the website,
// the source, *Try other emulators*, `./ProjectLinks.tsx`; then the palette's hint, the keyboard map's editor,
// Settings), 44 px each way under touch (`--spacing-target`). It spans the window on every page, as the phone's and the
// editor's bars do, the page's column centred under it (`docs/architecture/ui.md`). The running phone has its own
// (`./TopBar.tsx`).

import { KeyboardIcon, SwatchBookIcon } from "lucide-react";
import { useRef, type ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { PaletteHint } from "@ngfxe/ui-kit/components/palette-hint";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useTouch } from "../../shared/layout/touch";
import { useAppStore } from "../../store/context";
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

/** How many of the bar's parts may give way (`useGiveWay`): the tools' words, the website and the source, *Overrides*,
 *  the environment's name, Guide. Skin editor never does: the bar is its door (the palette's *Skin editor* opens it
 *  too). */
const GIVE_WAY = 5;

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
  // what gives way where the bar has no room, in order, nothing running past its end: the tools' words (Skin editor's,
  // the links'; their icons stay, a tooltip naming each under a mouse), the website, the source and *Try other
  // emulators* (into the Settings menu; the wordmark links to the website too), *Overrides*, the environment's name,
  // and last Guide (into the Settings menu too); never Skin editor or Privacy
  const bar = useRef<HTMLElement>(null);
  const away = useGiveWay(bar, GIVE_WAY);
  const words = away >= 1 ? "hidden" : "";
  // the links away from the bar, in the Settings menu (the desktop app's bar has neither the website nor the source)
  const browser = !inDesktop();
  const site = siteOf(pageEnv());
  const links: AwayLinks = {
    guide: away >= 5,
    site: browser && away >= 2 ? site : null,
    source: browser && away >= 2,
    emulators: away >= 2,
  };
  return (
    <TopBar ref={bar} giveWay={away}>
      <h1 className="contents">
        <Brand badgesAway={Math.max(0, away - 2)} />
      </h1>
      {/* the page's title keeps its room while the tools' words show: they give way before it does */}
      {children !== undefined ? (
        <BarCrumb title={title} kept={away < 1}>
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
        {/* the links after Skin editor, a rule either side, named where the bar has room (a finger raises no
            tooltip); under 360 px the website is left to the wordmark, which links to it too; where the bar has no room
            the website and the source give way into the Settings menu, then Guide (never Privacy), and the rules with
            them where they part nothing else */}
        <ProjectLinks
          siteAway="@max-[22.5rem]/page:hidden"
          away={away >= 2 ? "hidden" : undefined}
          named={words}
          rule={skins ? undefined : "hidden"}
          after={away >= 5 && !privacy ? "hidden" : "@max-[30rem]/page:hidden"}
          guide={away < 5}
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
  );
}

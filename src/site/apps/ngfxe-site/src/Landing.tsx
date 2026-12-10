// SPDX-License-Identifier: MPL-2.0
// The landing page: the wordmark on the Nokia 6220's screen (`Outline.tsx`, behind the page), what ngfxe is, the ways
// in (*Try it now* alone on its row, then the web app, the desktop app and the source), and the licence, the notices
// and the not-affiliated note at the foot, below the phone. Rendered to static HTML at build time (`render.tsx`). From
// `@2xl` (42 rem) the three buttons share a row, the desktop app's note centred under it. The outline buttons stand on
// the page's ground (`Solid`), so the phone's lines behind them never show through their tint. A top bar over the page
// (taking none of the phone's room) holds *Vote*: the vote for the next phone, an outside page in a new tab, marked so
// by its arrow.

import { AppWindowIcon, ArrowUpRightIcon, CodeIcon, DownloadIcon, PlayIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { textLinkClass } from "@ngfxe/ui-kit/components/text-link";
import { cn } from "@ngfxe/ui-kit/utils";

import { Outline } from "./Outline";
import type { Targets } from "./targets";
import { Wordmark } from "@ngfxe/brand/wordmark";
import { WORDS } from "./words";

/** The page's ground behind a button whose fill is a tint, as wide as the button. */
function Solid({ children }: { children: ReactNode }) {
  return <span className="flex w-full rounded-md bg-background @2xl:w-auto">{children}</span>;
}

/** A link of the top bar: an outside page in a new tab, its arrow marking it as outside, its whole name (where it goes
 *  and that it opens a new tab) for a screen reader. */
function Outside({ href, link, name, children }: { href: string; link: string; name: string; children: ReactNode }) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      data-link={link}
      aria-label={name}
      className={cn(
        textLinkClass("quiet"),
        "over-outline inline-flex min-h-control-sm items-center gap-1 px-2 text-body text-muted-foreground",
      )}
    >
      {children}
      <ArrowUpRightIcon aria-hidden="true" className="size-icon-sm" />
    </a>
  );
}

export function Landing({ targets }: { targets: Targets }) {
  return (
    <div className="landing @container relative isolate flex min-h-full flex-col overflow-hidden">
      {/* the top bar, over the page: the phone keeps its place in the window */}
      <nav
        aria-label={WORDS.bar}
        className="absolute inset-x-0 top-0 z-(--z-raised) flex justify-end gap-1 px-2 pt-2 @2xl:px-4 @2xl:pt-3"
      >
        <Outside href={targets.vote} link="vote" name={WORDS.voteName}>
          {WORDS.vote}
        </Outside>
        <Outside href={targets.roadmap} link="roadmap" name={WORDS.roadmapName}>
          {WORDS.roadmap}
        </Outside>
      </nav>
      {/* the page starts at the phone's screen, the phone centred in the window (styles.css) */}
      <main className="landing-main flex flex-1 justify-center px-4 pb-8 @2xl:px-6">
        <div className="flex w-full max-w-xl flex-col items-center gap-10 text-center text-pretty">
          {/* at least as tall as the phone, so the foot starts below it */}
          <div className="landing-phone flex w-full flex-col items-center gap-10">
            <header className="relative flex flex-col items-center gap-2">
              <Outline className="landing-outline pointer-events-none absolute -z-(--z-raised) w-auto text-border" />
              {/* the phone's screen frame, the wordmark in its middle */}
              <div className="landing-screen flex items-center justify-center">
                <Wordmark className="wordmark shrink-0 text-foreground" />
              </div>
              <h1 className="sr-only">{WORDS.name}</h1>
              <div className="landing-about over-outline flex max-w-xl flex-col gap-2 text-body text-balance">
                <p className="text-foreground">{WORDS.lede}</p>
                <p className="text-muted-foreground">{WORDS.about}</p>
              </div>
            </header>
            <nav aria-label="Start" className="flex w-full flex-col items-center gap-5">
              <div className="flex w-full flex-col items-center gap-2.5">
                <Button asChild size="lg" className="w-full max-w-xs">
                  <a href={targets.tryIt} data-link="try" aria-describedby="ngfxe-try-note">
                    <PlayIcon aria-hidden="true" />
                    {WORDS.tryIt}
                  </a>
                </Button>
                <p id="ngfxe-try-note" className="over-outline text-note text-muted-foreground">
                  {WORDS.tryItNote}
                </p>
              </div>
              {/* stacked, each button with its note; from @2xl one row, the note on a line below it */}
              <div className="flex w-full max-w-xs flex-col gap-5 @2xl:max-w-none @2xl:flex-row @2xl:flex-wrap @2xl:justify-center @2xl:gap-x-3 @2xl:gap-y-2.5">
                <Solid>
                  <Button asChild variant="outline" className="w-full">
                    <a href={targets.app} data-link="launch">
                      <AppWindowIcon aria-hidden="true" />
                      {WORDS.launch}
                    </a>
                  </Button>
                </Solid>
                <div className="flex flex-col items-center gap-2.5 @2xl:contents">
                  <Solid>
                    <Button asChild variant="outline" className="w-full">
                      <a href={targets.desktop} data-link="desktop" aria-describedby="ngfxe-desktop-note">
                        <DownloadIcon aria-hidden="true" />
                        {WORDS.desktop}
                      </a>
                    </Button>
                  </Solid>
                  <p
                    id="ngfxe-desktop-note"
                    className="over-outline text-note text-muted-foreground @2xl:order-last @2xl:basis-full"
                  >
                    {WORDS.desktopNote}
                    {/* the dot stays with the words before it */}
                    <span aria-hidden="true">&nbsp;· </span>
                    {/* never broken over two lines; its hit band a finger's height */}
                    <a
                      href={targets.otherDownloads}
                      data-link="other"
                      className={`${textLinkClass("prose")} inline-block whitespace-nowrap`}
                    >
                      {WORDS.otherDownloads}
                    </a>
                  </p>
                </div>
                <Solid>
                  <Button asChild variant="outline" className="w-full">
                    <a href={targets.source} data-link="source">
                      <CodeIcon aria-hidden="true" />
                      {WORDS.source}
                    </a>
                  </Button>
                </Solid>
              </div>
            </nav>
          </div>
        </div>
      </main>
      <footer className="mx-auto flex w-full max-w-3xl flex-col items-center gap-2 px-4 pt-4 pb-6 text-center text-note text-muted-foreground @2xl:px-6">
        <p className="flex flex-wrap justify-center gap-x-1.5">
          <a href={targets.licence} data-link="licence" className={textLinkClass("prose")}>
            {WORDS.licence}
          </a>
          <span aria-hidden="true">·</span>
          <a href="NOTICE.txt" data-link="notice" className={textLinkClass("prose")}>
            {WORDS.notices.notice}
          </a>
          <span aria-hidden="true">·</span>
          <a href="THIRD-PARTY-NOTICES.txt" data-link="notices" className={textLinkClass("prose")}>
            {WORDS.notices.thirdParty}
          </a>
        </p>
        <p>{WORDS.notAffiliated}</p>
      </footer>
    </div>
  );
}

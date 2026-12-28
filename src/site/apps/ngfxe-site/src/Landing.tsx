// SPDX-License-Identifier: MPL-2.0
// The landing page: the wordmark on the Nokia 6220's screen (`Outline.tsx`, behind the page), what ngfxe is (its first
// line the page's heading), the ways in (*Try Nokia 6220 now* alone on its row, then the web app, the desktop app and
// the source), the phones it runs, and the licence, the notices and the not-affiliated note at the foot, below the
// phone. Rendered to static HTML at build time
// (`render.tsx`). From `@2xl` (42 rem) the three buttons share a row, the desktop app's note centred under it. The
// outline buttons stand on the page's ground (`Solid`), so the phone's lines behind them never show through their tint.
// Under the ways in, in the small words' size: who made ngfxe, the vote for the next phone and the roadmap (outside
// pages in new tabs, marked so by their arrows) on one line, then the project that runs Nokia's DCT-3 phones, which
// ngfxe does not.

import { AppWindowIcon, CodeIcon, DownloadIcon, PlayIcon } from "lucide-react";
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

/** Every small link's one style, under the ways in and at the foot: the small words' grey with a faint underline, the
 *  text's colour under the pointer. */
const SMALL_LINK = cn(textLinkClass("prose"), "text-muted-foreground hover:text-foreground");

/** A link under the ways in to an outside page in a new tab, its whole name (where it goes and that it opens a new
 *  tab) for a screen reader. */
function Outside({ href, link, name, children }: { href: string; link: string; name: string; children: ReactNode }) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      data-link={link}
      aria-label={name}
      className={cn(SMALL_LINK, "whitespace-nowrap")}
    >
      {children}
    </a>
  );
}

/** `text`, its words `word` never broken over two lines. */
function Whole({ text, word }: { text: string; word: string }) {
  const [before, after] = [text.slice(0, text.indexOf(word)), text.slice(text.indexOf(word) + word.length)];
  return (
    <>
      {before}
      <span className="whitespace-nowrap">{word}</span>
      {after}
    </>
  );
}

/** The dot between two things on a line, hidden from a screen reader. */
function Dot({ className }: { className?: string }) {
  return (
    <span aria-hidden="true" className={className}>
      ·
    </span>
  );
}

export function Landing({ targets }: { targets: Targets }) {
  return (
    <div className="landing @container relative isolate flex min-h-full flex-col overflow-hidden">
      {/* the page starts at the phone's screen, the phone centred in the window (styles.css) */}
      <main className="landing-main flex flex-1 justify-center px-4 pb-16 @2xl:px-6 @2xl:pb-8">
        <div className="flex w-full max-w-xl flex-col items-center gap-10 text-center text-pretty">
          {/* at least as tall as the phone, so the foot starts below it */}
          <div className="landing-phone flex w-full flex-col items-center gap-8">
            <header className="relative flex flex-col items-center gap-2">
              <Outline className="landing-outline pointer-events-none absolute -z-(--z-raised) w-auto text-border" />
              {/* the phone's screen frame, the wordmark in its middle */}
              <div className="landing-screen flex items-center justify-center">
                <Wordmark className="wordmark shrink-0 text-foreground" />
              </div>
              <p className="sr-only">{WORDS.name}</p>
              <div className="landing-about over-outline flex max-w-xl flex-col gap-2 text-body text-balance">
                <h1 className="text-title text-foreground">
                  <Whole text={WORDS.lede} word={WORDS.generation} />
                </h1>
                <p className="text-muted-foreground">{WORDS.about}</p>
                <p className="text-muted-foreground">{WORDS.depth}</p>
              </div>
            </header>
            <div className="flex w-full flex-col items-center gap-6">
              <nav aria-label="Start" className="flex w-full flex-col items-center gap-5">
                <div className="flex w-full flex-col items-center gap-2.5">
                  <Button asChild size="lg" className="w-full max-w-xs">
                    <a href={targets.tryIt} data-link="try">
                      <PlayIcon aria-hidden="true" />
                      {WORDS.tryIt}
                    </a>
                  </Button>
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
                    {/* the note, then the other downloads: on a narrow window each on a line of its own, so no
                        dot ends a line; wider, on one line, a dot between */}
                    <p
                      id="ngfxe-desktop-note"
                      className="over-outline flex flex-col items-center text-note text-muted-foreground @md:flex-row @md:flex-wrap @md:justify-center @md:gap-x-1.5 @2xl:order-last @2xl:basis-full"
                    >
                      <span>{WORDS.desktopNote}</span> <Dot className="hidden @md:inline" />
                      {/* never broken over two lines; its hit band a finger's height */}
                      <a
                        href={targets.otherDownloads}
                        data-link="other"
                        className={cn(SMALL_LINK, "whitespace-nowrap")}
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
              {/* the phones the page's buttons lead to, in the small words' size */}
              <p className="over-outline max-w-md text-note text-balance text-muted-foreground" data-runs="">
                {WORDS.runs(targets.phones)}
              </p>
              {/* under the ways in, quieter: the small words in one size and colour, every link among them in the one
                  small link's style. First what belongs to ngfxe: who made it, the vote for the next phone and the
                  roadmap (a line of its own for the name on a narrow window, so no dot ends a line); then, apart, the
                  project that runs Nokia's DCT-3 phones, which ngfxe does not */}
              <nav
                aria-label={WORDS.bar}
                className="over-outline flex w-full flex-col items-center gap-1.5 text-note text-muted-foreground"
              >
                <div className="flex flex-col items-center gap-1.5 @md:flex-row @md:gap-x-1.5">
                  <p data-made-by="">
                    {WORDS.madeBy.lead}{" "}
                    <a href={targets.author} data-link="author" className={SMALL_LINK}>
                      {WORDS.madeBy.author}
                    </a>
                  </p>
                  <Dot className="hidden @md:inline" />
                  <p className="flex items-center gap-x-1.5">
                    <Outside href={targets.vote} link="vote" name={WORDS.voteName}>
                      {WORDS.vote}
                    </Outside>
                    <Dot />
                    <Outside href={targets.roadmap} link="roadmap" name={WORDS.roadmapName}>
                      {WORDS.roadmap}
                    </Outside>
                  </p>
                </div>
                <p className="text-balance" data-also="">
                  {WORDS.also.lead}{" "}
                  <a href={targets.dct3} data-link="dct3" className={SMALL_LINK}>
                    {WORDS.also.name}
                  </a>{" "}
                  {WORDS.also.by}{" "}
                  <a href={targets.dct3Author} data-link="dct3-author" className={SMALL_LINK}>
                    {WORDS.also.author}
                  </a>
                </p>
              </nav>
            </div>
          </div>
        </div>
      </main>
      <footer className="mx-auto flex w-full max-w-3xl flex-col items-center gap-2 px-4 pt-4 pb-6 text-center text-note text-muted-foreground @2xl:px-6">
        <p className="flex flex-wrap justify-center gap-x-1.5">
          <a href={targets.licence} data-link="licence" className={SMALL_LINK}>
            {WORDS.licence}
          </a>
          <span aria-hidden="true">·</span>
          <a href="NOTICE.txt" data-link="notice" className={SMALL_LINK}>
            {WORDS.notices.notice}
          </a>
          <span aria-hidden="true">·</span>
          <a href="THIRD-PARTY-NOTICES.txt" data-link="notices" className={SMALL_LINK}>
            {WORDS.notices.thirdParty}
          </a>
        </p>
        <p>{WORDS.notAffiliated}</p>
      </footer>
    </div>
  );
}

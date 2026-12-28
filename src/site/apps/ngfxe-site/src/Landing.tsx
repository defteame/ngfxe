// SPDX-License-Identifier: MPL-2.0
// The landing page: the wordmark on the Nokia 6220's screen (`Outline.tsx`, behind the page), what ngfxe is (its first
// line the page's heading), the ways in (*Try Nokia 6220 now* alone on its row, then the web app, the desktop app for
// Windows and the source), and the foot, below the phone, in the small words' size: a row of links (the vote for the
// next phone and the roadmap, outside pages in new tabs, the notices and the licence), then who made ngfxe, the project
// that runs Nokia's DCT-3 phones, which ngfxe does not, and the not-affiliated note. Rendered to static HTML at build time (`render.tsx`). From
// `@2xl` (42 rem) the three buttons share a row, the desktop app's note centred under it. The outline buttons stand on
// the page's ground (`Solid`), so the phone's lines behind them never show through their tint.

import { AppWindowIcon, CodeIcon, PlayIcon } from "lucide-react";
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
  return <span className="flex w-full rounded-md bg-background">{children}</span>;
}

/** Windows' sign: a window of four panes, in the text's colour. */
function WindowsIcon() {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M3 3h8.5v8.5H3zM12.5 3H21v8.5h-8.5zM3 12.5h8.5V21H3zM12.5 12.5H21V21h-8.5z" />
    </svg>
  );
}

/** A link among small words: their grey with a faint underline, the text's colour under the pointer. */
const SMALL_LINK = cn(textLinkClass("prose"), "text-muted-foreground hover:text-foreground");

/** A link of the foot's row, which stands alone: the small words' grey, underlined under the pointer. */
const FOOT_LINK = cn(textLinkClass("quiet"), "whitespace-nowrap");

/** One of them to an outside page in a new tab, its whole name (where it goes and that it opens a new tab) for a screen
 *  reader. */
function Outside({ href, link, name, children }: { href: string; link: string; name: string; children: ReactNode }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" data-link={link} aria-label={name} className={FOOT_LINK}>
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
      <main className="landing-main flex flex-1 justify-center px-4 pb-10 @2xl:px-6 @2xl:pb-2">
        <div className="flex w-full max-w-160 flex-col items-center text-center text-pretty">
          {/* at least as tall as the phone, so the foot starts below it */}
          <div className="landing-phone flex w-full flex-col items-center">
            <header className="relative flex flex-col items-center">
              <Outline className="landing-outline pointer-events-none absolute -z-(--z-raised) w-auto text-border" />
              {/* the phone's screen frame, the wordmark in its middle */}
              <div className="landing-screen flex items-center justify-center">
                <Wordmark className="wordmark shrink-0 text-foreground" />
              </div>
              <p className="sr-only">{WORDS.name}</p>
              <div className="landing-about over-outline flex flex-col text-body text-balance">
                <h1 className="landing-headline text-title text-foreground">
                  <Whole text={WORDS.lede} word={WORDS.generation} />
                </h1>
                <p className="text-muted-foreground">{WORDS.about}</p>
                <p className="text-muted-foreground">
                  <Whole text={WORDS.depth} word={WORDS.lowLevel} />
                </p>
              </div>
            </header>
            <nav aria-label="Start" className="flex w-full flex-col items-center gap-3">
              <Button asChild size="lg" className="w-full max-w-xs">
                <a href={targets.tryIt} data-link="try">
                  <PlayIcon aria-hidden="true" />
                  {WORDS.tryIt}
                </a>
              </Button>
              {/* stacked, each button with its note; from @2xl one row, the note on a line below it */}
              <div className="flex w-full max-w-xs flex-col gap-3 @2xl:grid @2xl:max-w-none @2xl:grid-cols-[1fr_auto_1fr]">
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
                        <WindowsIcon />
                        {WORDS.desktop}
                      </a>
                    </Button>
                  </Solid>
                  {/* the note, then the other downloads: on a narrow window each on a line of its own, so no
                        dot ends a line; wider, on one line, a dot between */}
                  <p
                    id="ngfxe-desktop-note"
                    className="over-outline flex flex-col items-center text-note text-muted-foreground @md:flex-row @md:flex-wrap @md:justify-center @md:gap-x-1.5 @2xl:order-last @2xl:col-span-3"
                  >
                    <span>{WORDS.desktopNote}</span> <Dot className="hidden @md:inline" />
                    {/* never broken over two lines; its hit band a finger's height */}
                    <a href={targets.otherDownloads} data-link="other" className={cn(SMALL_LINK, "whitespace-nowrap")}>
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
      {/* the foot, below the phone, in the small words' size: a row of links that each stand alone, then a line of small
          print. On a narrow window the links take two rows and each part of the small print a line of its own, so no dot
          ends a line */}
      <footer className="flex w-full flex-col items-center gap-4 px-4 pt-4 pb-6 text-center text-note text-muted-foreground @2xl:gap-3 @2xl:px-6">
        <nav aria-label={WORDS.bar} className="flex flex-col items-center gap-x-6 gap-y-3 @2xl:flex-row">
          <div className="flex gap-x-6">
            <Outside href={targets.vote} link="vote" name={WORDS.voteName}>
              {WORDS.vote}
            </Outside>
            <Outside href={targets.roadmap} link="roadmap" name={WORDS.roadmapName}>
              {WORDS.roadmap}
            </Outside>
          </div>
          <div className="flex gap-x-6">
            <a href="NOTICE.txt" data-link="notice" className={FOOT_LINK}>
              {WORDS.notices.notice}
            </a>
            <a href="THIRD-PARTY-NOTICES.txt" data-link="notices" className={FOOT_LINK}>
              {WORDS.notices.thirdParty}
            </a>
            <a href={targets.licence} data-link="licence" className={FOOT_LINK}>
              {WORDS.licence}
            </a>
          </div>
        </nav>
        <div className="flex flex-col items-center gap-x-1.5 gap-y-1.5 @2xl:flex-row">
          <p data-made-by="">
            {WORDS.madeBy.lead}{" "}
            <a href={targets.author} data-link="author" className={SMALL_LINK}>
              {WORDS.madeBy.author}
            </a>
          </p>
          <Dot className="hidden @2xl:inline" />
          <p data-also="">
            {WORDS.also.lead}{" "}
            <a href={targets.dct3} data-link="dct3" className={SMALL_LINK}>
              {WORDS.also.name}
            </a>{" "}
            {WORDS.also.by}{" "}
            <a href={targets.dct3Author} data-link="dct3-author" className={SMALL_LINK}>
              {WORDS.also.author}
            </a>
          </p>
          <Dot className="hidden @2xl:inline" />
          <p>{WORDS.notAffiliated}</p>
        </div>
      </footer>
    </div>
  );
}

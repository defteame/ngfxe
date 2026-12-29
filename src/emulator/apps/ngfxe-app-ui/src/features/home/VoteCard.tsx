// SPDX-License-Identifier: MPL-2.0
// Home's card of the vote for the next phone, right after the privacy notice (first where there is none: the desktop
// app's Home): its question, then the vote and the roadmap, outside pages each its words alone, named whole for a
// screen reader, which says it opens in a new tab (`../../model/vote/words.ts`). Each opens in a new tab; from the
// desktop app in the system's browser (its window hands every new window to it). Its close button hides it for good in
// this browser (on this computer), kept in the page's preferences (`../../store/voteCard.ts`); Help keeps both links.
// The notice's kind of card: a rounded border on the card's ground, its icon before the words. Each link's words are
// held together, so a narrow window folds the line between the question and the links, or between the links, never
// inside one.

import { VoteIcon, XIcon } from "lucide-react";

import { PHONE_VOTE, ROADMAP_URL } from "@ngfxe/brand/project";
import { Button } from "@ngfxe/ui-kit/components/button";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { host as pageHost } from "../../core/env";
import {
  outsideName,
  ROADMAP_HOST,
  ROADMAP_LINK,
  VOTE_CLOSE,
  VOTE_HOST,
  VOTE_QUESTION,
  VOTE_WORDS,
} from "../../model/vote/words";
import { useApp, useAppStore } from "../../store/context";

/** One of the card's links: its words, kept on one line. */
function Outside({ href, words, host }: { href: string; words: string; host: string }) {
  return (
    <TextLink
      href={href}
      target="_blank"
      rel="noreferrer"
      aria-label={outsideName(words, host, pageHost() !== "browser")}
      className="whitespace-nowrap"
    >
      {words}
    </TextLink>
  );
}

/** The card, until it is closed. */
export function VoteCard() {
  const closed = useApp((s) => s.voteCardClosed);
  const store = useAppStore();
  if (closed) return null;
  return (
    <section
      aria-labelledby="ngfxe-vote-h"
      data-vote-card=""
      className="flex items-start gap-2.5 rounded-lg border bg-card px-4 py-2.5"
    >
      {/* the ballot box centred on the first line, not making it taller, as the notice's shield is */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
        <VoteIcon className="size-icon-sm text-muted-foreground" />
      </span>
      <p className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3 gap-y-1 text-left text-body text-muted-foreground">
        <span id="ngfxe-vote-h" className="text-pretty text-foreground">
          {VOTE_QUESTION}
        </span>
        {/* the two links a clear step apart, wider than the question's from them, so they read as two */}
        <span className="flex flex-wrap items-baseline gap-x-5 gap-y-1">
          <Outside href={PHONE_VOTE} words={VOTE_WORDS} host={VOTE_HOST} />
          <Outside href={ROADMAP_URL} words={ROADMAP_LINK} host={ROADMAP_HOST} />
        </span>
      </p>
      {/* the × centred on the first line, as the status line's is */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center">
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={VOTE_CLOSE}
          onClick={() => {
            store.getState().closeVoteCard();
          }}
        >
          <XIcon />
        </Button>
      </span>
    </section>
  );
}

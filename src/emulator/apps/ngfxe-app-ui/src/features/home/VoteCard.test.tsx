// SPDX-License-Identifier: MPL-2.0
// Home's card of the vote for the next phone: right after the privacy notice in a browser, first in the desktop app;
// its question and its two links, each an outside page in a new tab (the system's browser from the desktop app), its
// words alone, with no arrow, and named whole; closed for good by its button, and remembered.

import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { PHONE_VOTE, ROADMAP_URL } from "@ngfxe/brand/project";
import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import { resolveFlags, setPage } from "../../core/flags";
import {
  outsideName,
  ROADMAP_HOST,
  ROADMAP_LINK,
  VOTE_CLOSE,
  VOTE_HOST,
  VOTE_QUESTION,
  VOTE_WORDS,
} from "../../model/vote/words";
import { createAppStore } from "../../store/store";
import { VOTE_CARD_KEY } from "../../store/voteCard";
import { fakeDeps, renderIn, type Harness } from "../../test/harness";
import { PrivacyNotice } from "./PrivacyNotice";
import { VoteCard } from "./VoteCard";

afterEach(() => {
  setPage(null, resolveFlags("", null, null));
  delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
});

/** A started store over this browser's kept preferences. */
async function withPrefs(prefs: Record<string, string>): Promise<Harness> {
  const deps = fakeDeps({ fresh: true });
  for (const [k, v] of Object.entries(prefs)) deps.stored.set(k, v);
  const core = createMockCore({ tickMs: 20 });
  const store = createAppStore(core, deps);
  await store.getState().start();
  return { core, store, deps };
}

/** The card's two links, by their whole names, as `desktop` names them. */
function links(card: HTMLElement, desktop: boolean) {
  return [
    within(card).getByRole("link", { name: outsideName(VOTE_WORDS, VOTE_HOST, desktop) }),
    within(card).getByRole("link", { name: outsideName(ROADMAP_LINK, ROADMAP_HOST, desktop) }),
  ];
}

describe("Home's card of the vote for the next phone", () => {
  it("stands right after the privacy notice: its question, then the vote and the roadmap, each in a new tab", async () => {
    const h = await withPrefs({});
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    const card = screen.getByRole("region", { name: VOTE_QUESTION });
    expect(screen.getByRole("region", { name: "Privacy" }).nextElementSibling).toBe(card);
    // the notice's kind of card: a rounded border on the card's ground, its icon before the words
    expect(card).toHaveClass("rounded-lg", "border", "bg-card");
    expect(card.firstElementChild?.querySelector("svg")).not.toBeNull();
    expect(card).toHaveTextContent(`${VOTE_QUESTION}${VOTE_WORDS}${ROADMAP_LINK}`);
    const [vote, roadmap] = links(card, false);
    // the two links a clear step apart, so they read as two
    expect(vote?.parentElement).toHaveClass("gap-x-5");
    for (const [link, href, words] of [
      [vote, PHONE_VOTE, VOTE_WORDS],
      [roadmap, ROADMAP_URL, ROADMAP_LINK],
    ] as const) {
      expect(link).toHaveAttribute("href", href);
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noreferrer");
      // its words alone, no arrow (its whole name says it opens in a new tab), held on one line
      expect(link).toHaveTextContent(words);
      expect(link?.getAttribute("aria-label")?.startsWith(words)).toBe(true);
      expect(link?.getAttribute("aria-label")).toMatch(/\(opens in a new tab\)$/);
      expect(link?.querySelector("svg")).toBeNull();
      expect(link).toHaveClass("whitespace-nowrap");
    }
    expect(within(card).getByRole("button", { name: VOTE_CLOSE })).toBeInTheDocument();
  });

  it("is closed for good by its button: gone at once, noted in the preferences, not shown again", async () => {
    const h = await withPrefs({});
    const { unmount } = renderIn(h, <VoteCard />);
    const user = userEvent.setup();
    await user.click(
      within(screen.getByRole("region", { name: VOTE_QUESTION })).getByRole("button", { name: VOTE_CLOSE }),
    );
    expect(screen.queryByRole("region", { name: VOTE_QUESTION })).toBeNull();
    expect(h.deps.stored.get(VOTE_CARD_KEY)).toBe("closed");
    unmount();
    // the page opened again, over the same preferences: no card
    const again = await withPrefs(Object.fromEntries(h.deps.stored));
    expect(again.store.getState().voteCardClosed).toBe(true);
    renderIn(again, <VoteCard />);
    expect(screen.queryByRole("region", { name: VOTE_QUESTION })).toBeNull();
    // and a page whose preferences note nothing shows it
    const fresh = await withPrefs({});
    expect(fresh.store.getState().voteCardClosed).toBe(false);
  });

  it("stands first in the desktop app, which shows no notice; its links named for the system's browser", async () => {
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const h = await withPrefs({});
    const { container } = renderIn(
      h,
      <div data-column="">
        <PrivacyNotice />
        <VoteCard />
      </div>,
    );
    const card = screen.getByRole("region", { name: VOTE_QUESTION });
    expect(container.querySelector("[data-column]")?.firstElementChild).toBe(card);
    expect(screen.queryByRole("region", { name: "Privacy" })).toBeNull();
    for (const link of links(card, true)) {
      expect(link.getAttribute("aria-label")).toMatch(/\(opens in your browser\)$/);
      // a new window, which the desktop app's window hands to the system's browser
      expect(link).toHaveAttribute("target", "_blank");
    }
  });
});

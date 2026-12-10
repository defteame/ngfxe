// SPDX-License-Identifier: MPL-2.0
// The landing page as a person and a screen reader meet it (`Landing.tsx`), for dev's and prod's links: one heading,
// what ngfxe is, *Try it now* first and alone on its row, then *Web app*, *Get the desktop app* (its note and the other
// downloads) and the source, and the foot, each link where its environment says.

import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { Landing } from "./Landing";
import { renderPage } from "./render";
import { targetsFor } from "./targets";
import { PHONE_VOTE } from "@ngfxe/brand/project";
import { COLUMNS, ROWS } from "@ngfxe/brand/wordmark";
import { WORDS } from "./words";

// as deploy/env's files name the hosted apps (`targets.test.ts` holds the files to these)
const DEV = targetsFor("dev", { app: "https://app-dev.ngfxe.com" });
const PROD = targetsFor("prod", { app: "https://app.ngfxe.com" });

describe("the landing page", () => {
  for (const targets of [DEV, PROD]) {
    it(`links where ${targets.env}'s environment says`, () => {
      render(<Landing targets={targets} />);
      const link = (name: string) => screen.getByRole("link", { name: new RegExp(`^${name}`) });
      expect(link(WORDS.tryIt)).toHaveAttribute("href", targets.tryIt);
      expect(link(WORDS.launch)).toHaveAttribute("href", targets.app);
      expect(link(WORDS.desktop)).toHaveAttribute("href", targets.desktop);
      expect(link(WORDS.otherDownloads)).toHaveAttribute("href", targets.otherDownloads);
      expect(link(WORDS.source)).toHaveAttribute("href", targets.source);
      expect(link(WORDS.licence)).toHaveAttribute("href", targets.licence);
      // and the notices beside the page
      expect(link(WORDS.notices.notice)).toHaveAttribute("href", "NOTICE.txt");
      expect(link(WORDS.notices.thirdParty)).toHaveAttribute("href", "THIRD-PARTY-NOTICES.txt");
      // the top bar's vote and roadmap, outside pages in new tabs
      expect(link(WORDS.vote)).toHaveAttribute("href", targets.vote);
      expect(link(WORDS.roadmap)).toHaveAttribute("href", targets.roadmap);
      expect(screen.getAllByRole("link")).toHaveLength(10);
    });
  }

  it("goes to each environment's own app, and to the same releases from both", () => {
    expect(DEV.tryIt).toBe("https://app-dev.ngfxe.com/try/6220");
    expect(PROD.tryIt).toBe("https://app.ngfxe.com/try/6220");
    expect(DEV.app).toBe("https://app-dev.ngfxe.com/");
    expect(PROD.app).toBe("https://app.ngfxe.com/");
    for (const t of [DEV, PROD]) {
      expect(t.desktop).toBe(
        "https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-windows-x64-portable.zip",
      );
      expect(t.otherDownloads).toBe("https://github.com/defteame/ngfxe/releases/latest");
      expect(t.source).toBe("https://github.com/defteame/ngfxe");
      expect(t.licence).toBe("https://github.com/defteame/ngfxe/blob/main/LICENSE");
      expect(t.vote).toBe(PHONE_VOTE);
    }
  });

  it("has a top bar over the page: Vote and Roadmap, each in a new tab and marked as outside", () => {
    render(<Landing targets={PROD} />);
    const bar = screen.getByRole("navigation", { name: WORDS.bar });
    const links = within(bar).getAllByRole("link");
    expect(links.map((l) => l.getAttribute("href"))).toEqual([PROD.vote, PROD.roadmap]);
    for (const [link, word, name] of [
      [links[0], WORDS.vote, WORDS.voteName],
      [links[1], WORDS.roadmap, WORDS.roadmapName],
    ] as const) {
      // its word, and its whole name: what it is, where it goes and that it opens a new tab, the word first
      expect(link).toHaveTextContent(word);
      expect(link).toHaveAccessibleName(name);
      expect(name.startsWith(word)).toBe(true);
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noreferrer");
      // the arrow that marks an outside page, after the word
      expect(link?.lastElementChild?.tagName.toLowerCase()).toBe("svg");
    }
    // over the page: the phone keeps its place
    expect(bar).toHaveClass("absolute");
  });

  it("says what ngfxe is under one heading, the main way in alone on its row, the three others on the next", () => {
    render(<Landing targets={PROD} />);
    expect(screen.getAllByRole("heading").map((h) => h.textContent)).toEqual([WORDS.name]);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(WORDS.name);
    // the lede in the text's colour, the line after it in the secondary words', both balanced over their lines
    const lede = screen.getByText(WORDS.lede);
    expect(lede).toHaveClass("text-foreground");
    expect(screen.getByText(WORDS.about)).toHaveClass("text-muted-foreground");
    expect(lede.parentElement).toHaveClass("text-balance");
    expect(WORDS.lede).toBe("An open-source emulator of Nokia DCT-4 (and beyond) phones.");
    expect(WORDS.description.startsWith("An emulator of Nokia DCT-4 (and beyond) phones")).toBe(true);
    // an emulator, as the project calls itself: no word of the page says it is experimental
    expect(JSON.stringify(WORDS)).not.toMatch(/experimental/i);
    const nav = screen.getByRole("navigation", { name: "Start" });
    const links = within(nav).getAllByRole("link");
    expect(links.map((l) => l.dataset.link)).toEqual(["try", "launch", "desktop", "other", "source"]);
    // the main button's row holds it alone; the web app, the desktop app and the source share the next, in that order
    const tryRow = links[0]?.parentElement;
    expect(tryRow && within(tryRow).getAllByRole("link")).toHaveLength(1);
    const buttons = links.filter((l) => l.dataset.link !== "other");
    expect(buttons[0]).toHaveClass("bg-primary");
    // (each on the page's ground: the phone's lines never show through its tint)
    const row = buttons[1]?.parentElement?.parentElement;
    expect(row?.parentElement).toBe(tryRow?.parentElement);
    for (const b of buttons.slice(1)) {
      // the others the secondary button: the quiet tint, no line, on a solid ground of the page's
      expect(b).toHaveClass("bg-secondary");
      expect(b.parentElement).toHaveClass("bg-background");
      expect(row?.contains(b)).toBe(true);
    }
    // their notes read with them, both in one style; the main button's play glyph an outline, as the app's Start
    expect(links[0]).toHaveAccessibleDescription(WORDS.tryItNote);
    expect(links[2]).toHaveAccessibleDescription(`${WORDS.desktopNote} ${WORDS.otherDownloads}`);
    for (const note of [screen.getByText(WORDS.tryItNote), screen.getByText(WORDS.desktopNote)]) {
      expect(note).toHaveClass("text-note", "text-muted-foreground");
    }
    expect(links[0]?.querySelector("svg")).not.toHaveClass("fill-current");
    // the foot: the licence, its link the repository's LICENSE, and the notices beside the page on one line (each
    // link's band a finger's height: the kit's text link at the note's size), then the note
    const foot = screen.getByRole("contentinfo");
    expect(foot).toHaveClass("text-note");
    expect(foot).toHaveTextContent(
      `${WORDS.licence}·${WORDS.notices.notice}·${WORDS.notices.thirdParty}${WORDS.notAffiliated}`,
    );
    const footLinks = within(foot).getAllByRole("link");
    expect(footLinks.map((l) => l.textContent)).toEqual([
      WORDS.licence,
      WORDS.notices.notice,
      WORDS.notices.thirdParty,
    ]);
    expect(new Set(footLinks.map((l) => l.parentElement)).size).toBe(1);
    expect(footLinks[1]).toHaveAttribute("href", "NOTICE.txt");
    expect(footLinks[2]).toHaveAttribute("href", "THIRD-PARTY-NOTICES.txt");
    expect(within(foot).queryByRole("link", { name: WORDS.source })).toBeNull();
  });

  it("has the 6220's outline: lines alone, hidden from a screen reader, a halo on every word over it", () => {
    const { container } = render(<Landing targets={PROD} />);
    const outlines = container.querySelectorAll("svg[data-outline]");
    expect(outlines).toHaveLength(1);
    const outline = outlines[0] as SVGSVGElement;
    expect(outline).toHaveAttribute("aria-hidden", "true");
    expect(outline).toHaveClass("pointer-events-none");
    // strokes only: no words (no maker's name), no picture, nothing it would load
    expect(outline.textContent).toBe("");
    expect(outline.querySelectorAll("text, image, img, use, foreignObject")).toHaveLength(0);
    expect(outline.outerHTML).not.toMatch(/href=|data:/);
    expect(outline.querySelectorAll("path[d]").length).toBeGreaterThan(4);
    // the page's logo is the name alone: no picture on the page
    expect(container.querySelectorAll("img")).toHaveLength(0);
    // the page stays light: the drawing a few kilobytes
    expect(outline.outerHTML.length).toBeLessThan(10_000);
    // every block of words that can lie over its lines carries the halo that keeps the lines off its letters (the
    // foot starts below the phone)
    const words = [
      screen.getByText(WORDS.lede).parentElement,
      screen.getByText(WORDS.tryItNote),
      screen.getByText(WORDS.desktopNote),
    ];
    for (const block of words) expect(block).toHaveClass("over-outline");
  });

  it("says in its opening words that the phones go online too; the privacy notice is the app's", () => {
    render(<Landing targets={PROD} />);
    expect(screen.getByText(WORDS.about)).toBeInTheDocument();
    expect(WORDS.about).toContain("the internet");
    expect(screen.queryByRole("region", { name: "Privacy" })).toBeNull();
  });

  it("shows the name as the wordmark, the heading saying it to a screen reader", () => {
    const { container } = render(<Landing targets={PROD} />);
    const mark = container.querySelector("svg[data-wordmark]");
    expect(mark).toHaveAttribute("aria-hidden", "true");
    expect(mark?.textContent).toBe("");
    expect(mark).toHaveAttribute("shape-rendering", "crispEdges");
    expect(screen.getByRole("heading", { level: 1 })).toHaveClass("sr-only");
    // the stylesheet sizes the wordmark as 27 x 8 cells (`.wordmark`)
    expect([COLUMNS, ROWS]).toEqual([27, 8]);
    expect(mark).toHaveAttribute("viewBox", `0 0 ${COLUMNS} ${ROWS}`);
  });

  it("is rendered as HTML with its head's lines and no script", () => {
    const { head, page } = renderPage(PROD);
    expect(head).toContain(`<title>${WORDS.title}</title>`);
    expect(head).toContain('<link rel="icon" href="favicon.svg" type="image/svg+xml"/>');
    expect(head).toContain('<meta name="description"');
    expect(page).toContain(`href="${PROD.tryIt}"`);
    expect(`${head}${page}`).not.toMatch(/<script/i);
  });

  it("names nothing it should not: no tracker, no other site than the app's, the project's and the vote's", () => {
    const { head, page } = renderPage(PROD);
    const hosts = new Set([...`${head}${page}`.matchAll(/https?:\/\/([^/"'\s]+)/g)].map((m) => m[1]));
    hosts.delete("www.w3.org"); // the inline icons' SVG namespace, not a request
    expect([...hosts].sort()).toEqual(["app.ngfxe.com", "github.com", new URL(PHONE_VOTE).host].sort());
  });
});

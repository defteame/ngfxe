// SPDX-License-Identifier: MPL-2.0
// The landing page as a person and a screen reader meet it (`Landing.tsx`), for dev's and prod's links: one heading, its
// first line (the project's description in every other place, there with "open-source"), what ngfxe is, *Try Nokia 6220 now* first and alone
// on its row, then *Web app*, the device's own download with the list of the others and the source, and the foot, each
// link where its environment says.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { Landing } from "./Landing";
import { PREVIEW, renderPage } from "./render";
import { targetsFor } from "./targets";
import { offeredModels } from "@ngfxe/core/offered";
import { ANDROID_DOWNLOAD, DCT3_AUTHOR, DCT3_EMULATOR, DCT3_SOURCE, PHONE_VOTE } from "@ngfxe/brand/project";
import { COLUMNS, ROWS } from "@ngfxe/brand/wordmark";
import { WORDS } from "./words";

// as deploy/env's files name the hosted apps (`targets.test.ts` holds the files to these)
const DEV = targetsFor("dev", { app: "https://app-dev.ngfxe.com", site: "https://dev.ngfxe.com" });
const PROD = targetsFor("prod", { app: "https://app.ngfxe.com", site: "https://ngfxe.com" });

/** The places that say what ngfxe is in the page's first line, from the repository's root. */
const DESCRIBED = [
  "README.md",
  "docs/architecture/overview.md",
  "src/emulator/apps/ngfxe-app-ui/index.html",
  "src/emulator/apps/ngfxe-app-ui/public/manifest.webmanifest",
  "src/emulator/apps/ngfxe-desktop/tauri.conf.json",
  "tools/xtask/src/ship/desktop.rs",
  "tools/xtask/src/ship/release.rs",
];

describe("the landing page", () => {
  for (const targets of [DEV, PROD]) {
    it(`links where ${targets.env}'s environment says`, () => {
      render(<Landing targets={targets} />);
      const link = (name: string) => screen.getByRole("link", { name: new RegExp(`^${name}`) });
      expect(link(WORDS.tryIt)).toHaveAttribute("href", targets.tryIt);
      expect(link(WORDS.launch)).toHaveAttribute("href", targets.app);
      // each download twice: the device's own button and its row in the list, then the release's page
      for (const { id, href } of targets.downloads) {
        expect(link(WORDS.downloads[id].get)).toHaveAttribute("href", href);
        expect(document.querySelector(`[data-link="list-${id}"]`)).toHaveAttribute("href", href);
      }
      expect(link(WORDS.allDownloads)).toHaveAttribute("href", targets.allDownloads);
      expect(link(WORDS.source)).toHaveAttribute("href", targets.source);
      expect(link(WORDS.licence)).toHaveAttribute("href", targets.licence);
      // who made ngfxe, in the foot
      expect(link(WORDS.madeBy.author)).toHaveAttribute("href", targets.author);
      // and the notices beside the page
      expect(link(WORDS.notices.notice)).toHaveAttribute("href", "NOTICE.txt");
      expect(link(WORDS.notices.thirdParty)).toHaveAttribute("href", "THIRD-PARTY-NOTICES.txt");
      // the vote and the roadmap under the ways in, outside pages in new tabs
      expect(link(WORDS.vote)).toHaveAttribute("href", targets.vote);
      expect(link(WORDS.roadmap)).toHaveAttribute("href", targets.roadmap);
      // the DCT-3 emulator and its author's source
      expect(link(WORDS.also.name)).toHaveAttribute("href", targets.dct3);
      expect(link(WORDS.also.author)).toHaveAttribute("href", targets.dct3Author);
      expect(screen.getAllByRole("link")).toHaveLength(16);
    });
  }

  it("goes to each environment's own app, and to the same releases from both", () => {
    expect(DEV.tryIt).toBe("https://app-dev.ngfxe.com/try/6220");
    expect(PROD.tryIt).toBe("https://app.ngfxe.com/try/6220");
    expect(DEV.app).toBe("https://app-dev.ngfxe.com/");
    expect(PROD.app).toBe("https://app.ngfxe.com/");
    for (const t of [DEV, PROD]) {
      expect(t.downloads.map((d) => [d.id, d.href])).toEqual([
        ["windows", "https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-windows-x64-portable.zip"],
        ["android", ANDROID_DOWNLOAD],
      ]);
      expect(t.allDownloads).toBe("https://github.com/defteame/ngfxe/releases/latest");
      expect(t.source).toBe("https://github.com/defteame/ngfxe");
      expect(t.licence).toBe("https://github.com/defteame/ngfxe/blob/main/LICENSE");
      expect(t.vote).toBe(PHONE_VOTE);
      expect(t.dct3).toBe("https://retro-phone.com/");
      expect(t.dct3Author).toBe("https://github.com/djr-747/nokia-dct3-emulator");
    }
  });

  it("says at the foot where DCT-3 phones run: For DCT-3 emulation, try the project by djr-747", () => {
    render(<Landing targets={PROD} />);
    const line = document.querySelector("[data-also]");
    expect(line?.textContent).toBe("For DCT-3 emulation, try the project by djr-747");
    expect(DCT3_AUTHOR).toBe("djr-747");
    const links = [...(line?.querySelectorAll("a") ?? [])];
    expect(links.map((l) => [l.textContent, l.getAttribute("href")])).toEqual([
      ["project", DCT3_EMULATOR],
      ["djr-747", DCT3_SOURCE],
    ]);
    // in the foot's small print, between who made ngfxe and the note
    expect(line?.parentElement?.parentElement).toBe(screen.getByRole("contentinfo"));
    expect(line?.previousElementSibling?.previousElementSibling).toHaveAttribute("data-made-by");
    expect(line?.nextElementSibling?.nextElementSibling?.textContent).toBe(WORDS.notAffiliated);
  });

  it("says at the foot who made ngfxe, their name a link to their profile", () => {
    render(<Landing targets={PROD} />);
    const foot = screen.getByRole("contentinfo");
    const madeBy = foot.querySelector("[data-made-by]");
    expect(madeBy?.textContent).toBe("Made by defteame");
    expect(WORDS.madeBy.author).toBe("defteame");
    expect(within(madeBy as HTMLElement).getByRole("link", { name: WORDS.madeBy.author })).toHaveAttribute(
      "href",
      PROD.author,
    );
    expect(PROD.author).toBe("https://github.com/defteame");
    // the small words all one size and tone: the note's, in the secondary words' colour
    expect(foot).toHaveClass("text-note", "text-muted-foreground");
  });

  it("underlines a link among small words faintly, and one that stands alone at the foot only under the pointer", () => {
    render(<Landing targets={PROD} />);
    const foot = screen.getByRole("contentinfo");
    const row = within(screen.getByRole("navigation", { name: WORDS.bar })).getAllByRole("link");
    const among = within(foot.lastElementChild as HTMLElement).getAllByRole("link");
    expect(among.map((l) => l.dataset.link)).toEqual(["author", "dct3", "dct3-author"]);
    for (const link of among) {
      expect(link).toHaveClass("text-muted-foreground", "underline", "decoration-underline", "hover:text-foreground");
      expect(link).not.toHaveClass("text-foreground");
    }
    expect(row.map((l) => l.dataset.link)).toEqual(["vote", "roadmap", "notice", "notices", "licence"]);
    for (const link of row) {
      expect(link).toHaveClass("hover:underline", "hover:text-foreground", "whitespace-nowrap");
      expect(link).not.toHaveClass("underline");
    }
    // every small link of the foot is one or the other; a dot only where the small print shares one line
    expect(within(foot).getAllByRole("link")).toHaveLength(row.length + among.length);
    const dots = foot.querySelectorAll("[aria-hidden=true]");
    expect(dots).toHaveLength(2);
    for (const dot of dots) expect(dot).toHaveClass("hidden", "@2xl:inline");
  });

  it("puts Vote for the next phone and Roadmap at the foot, each in a new tab, its name saying so", () => {
    render(<Landing targets={PROD} />);
    const bar = screen.getByRole("navigation", { name: WORDS.bar });
    const links = within(bar)
      .getAllByRole("link")
      .filter((l) => l.dataset.link === "vote" || l.dataset.link === "roadmap");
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
      // no arrow: its name says it opens a new tab, and it looks as every small link does
      expect(link?.querySelector("svg")).toBeNull();
    }
    // in the page's flow, after the ways in: nothing sits over the phone
    expect(bar).not.toHaveClass("absolute");
    const start = screen.getByRole("navigation", { name: "Start" });
    expect(start.compareDocumentPosition(bar) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(start.contains(bar)).toBe(false);
  });

  it("says what ngfxe is under one heading, the main way in alone on its row, the three others on the next", () => {
    render(<Landing targets={PROD} />);
    expect(screen.getAllByRole("heading").map((h) => h.textContent)).toEqual([WORDS.lede]);
    // the heading in the text's colour, the lines after it in the secondary words', all balanced over their lines
    const lede = screen.getByRole("heading", { level: 1 });
    expect(lede).toHaveClass("text-title", "text-foreground");
    expect(WORDS.lede).toBe("An emulator of Nokia DCT-4 (and beyond) phones, Symbian included.");
    const after = [...(lede.parentElement?.children ?? [])].slice(1);
    expect(after.map((p) => p.textContent)).toEqual([WORDS.about, WORDS.depth]);
    for (const p of after) expect(p).toHaveClass("text-muted-foreground");
    expect(lede.parentElement).toHaveClass("text-balance");
    // the phones' generation never broken over two lines, at its hyphen or in its brackets
    expect(WORDS.lede).toContain(WORDS.generation);
    expect(within(lede).getByText(WORDS.generation)).toHaveClass("whitespace-nowrap");
    // nor the kind of emulation, which people search for
    expect(WORDS.depth).toContain(WORDS.lowLevel);
    expect(screen.getByText(WORDS.lowLevel)).toHaveClass("whitespace-nowrap");
    // an emulator, as the project calls itself: no word of the page says it is experimental
    expect(JSON.stringify(WORDS)).not.toMatch(/experimental/i);
    const nav = screen.getByRole("navigation", { name: "Start" });
    const links = within(nav).getAllByRole("link");
    // the main button's row holds it alone; the web app, the download and the source share the next, in that order (the
    // download one button for each kind of device, one of them shown)
    const buttons = links.filter((l) => !l.dataset.link?.startsWith("list-"));
    expect(buttons.map((l) => l.dataset.link)).toEqual(["try", "launch", "windows", "android", "source"]);
    expect(buttons[0]).toHaveClass("bg-primary");
    // (each on the page's ground: the phone's lines never show through its tint)
    const row = buttons[1]?.parentElement?.parentElement;
    expect(row?.parentElement).toBe(nav);
    expect(links[0]?.parentElement).toBe(nav);
    for (const b of buttons.slice(1)) {
      // the others the secondary button: the quiet tint, no line, on a solid ground of the page's
      expect(b).toHaveClass("bg-secondary");
      expect(b.parentElement).toHaveClass("bg-background");
      expect(row?.contains(b)).toBe(true);
    }
    // the main button says which phone it opens, with no line under it; the desktop app's note reads with its button;
    // the main button's play glyph an outline, as the app's Start
    expect(WORDS.tryIt).toBe("Try Nokia 6220 now");
    expect(links[0]).not.toHaveAttribute("aria-describedby");
    // each download's button names the system its file is for, with that system's sign, a picture alone; the desktop
    // app's note reads with its button
    expect(WORDS.downloads.windows.get).toBe("Download for Windows");
    expect(links[2]).toHaveAttribute("href", expect.stringContaining("windows") as string);
    expect(links[2]?.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
    expect(links[2]).toHaveAccessibleDescription(WORDS.desktopNote);
    expect(screen.getByText(WORDS.desktopNote)).toHaveClass("text-note", "text-muted-foreground");
    expect(links[0]?.querySelector("svg")).not.toHaveClass("fill-current");
    // the foot: the notices beside the page and the licence, its link the repository's LICENSE, in the row of links (each
    // link's band a finger's height: the kit's text link at the note's size), and the note last
    const foot = screen.getByRole("contentinfo");
    const small = within(foot).getByRole("navigation", { name: WORDS.bar });
    expect(foot.firstElementChild).toBe(small);
    for (const [name, href] of [
      [WORDS.notices.notice, "NOTICE.txt"],
      [WORDS.notices.thirdParty, "THIRD-PARTY-NOTICES.txt"],
      [WORDS.licence, PROD.licence],
    ] as const) {
      expect(within(small).getByRole("link", { name })).toHaveAttribute("href", href);
    }
    expect(foot.lastElementChild?.lastElementChild?.textContent).toBe(WORDS.notAffiliated);
    expect(within(foot).queryByRole("link", { name: WORDS.source })).toBeNull();
  });

  it("downloads for the device by one button, whose end opens the list of every download", () => {
    render(<Landing targets={PROD} />);
    const at = (link: string) => document.querySelector<HTMLElement>(`[data-link="${link}"]`);
    // the stylesheet chooses (`styles.css`'s `android`): one of the two is shown, the desktop app's note with its own
    for (const el of [at("windows"), screen.getByText(WORDS.desktopNote)]) expect(el).toHaveClass("android:hidden");
    expect(at("android")).toHaveClass("hidden", "android:inline-flex");
    expect(at("android")).toHaveAccessibleName("Download for Android");
    expect(at("android")).not.toHaveAttribute("aria-describedby");
    // the end of the same button, a finger wide, with a name of its own: it opens the list by the browser alone
    const more = screen.getByRole("button", { name: WORDS.chooseDownload });
    expect(WORDS.chooseDownload).toBe("Choose another download");
    expect(more.parentElement).toBe(at("windows")?.parentElement);
    expect(more).toHaveClass("w-target", "rounded-l-none", "border-l");
    const list = screen.getByRole("group", { name: "Downloads" });
    expect(more).toHaveAttribute("popovertarget", list.id);
    expect(list).toHaveAttribute("popover", "auto");
    expect(more.nextElementSibling).toBe(list);
    // a list of links, the same on every device: each system and what its file is, then the release's page
    expect(within(list).queryByRole("menuitem")).toBeNull();
    const rows = within(list)
      .getAllByRole("listitem")
      .map((row) => within(row).getByRole("link"));
    expect(rows.map((r) => [...r.querySelectorAll(":scope > span, :scope > span > span")].at(-1)?.textContent)).toEqual(
      ["Portable app", "APK, early version", "All downloads on GitHub"],
    );
    expect(rows.map((r) => r.getAttribute("href"))).toEqual([...PROD.downloads.map((d) => d.href), PROD.allDownloads]);
    for (const row of rows) expect(row.querySelector("svg")).toHaveAttribute("aria-hidden", "true");
  });

  it("has a button and a row for every download, each with its words", () => {
    // another system is one more entry: with no device of its own it is in the list alone
    const more = {
      ...PROD,
      downloads: PROD.downloads.map((d) => (d.id === "android" ? { id: d.id, href: d.href } : d)),
    };
    render(<Landing targets={more} />);
    expect(document.querySelector('[data-link="android"]')).toBeNull();
    expect(document.querySelector('[data-link="list-android"]')).toHaveTextContent("AndroidAPK, early version");
    expect(PROD.downloads.map((d) => d.id)).toEqual(Object.keys(WORDS.downloads));
  });

  it("names in a search result only phones the app offers", () => {
    const offered = offeredModels({}).map((p) => p.replace("Nokia ", ""));
    const named = WORDS.description.match(/\b\d{4}[a-z]?\b/g) ?? [];
    expect(named.length).toBeGreaterThan(2);
    for (const name of named) expect(offered).toContain(name);
  });

  it("says what ngfxe is in the same words as every other place that describes it", () => {
    // (they say "open-source" too, which the page leaves to its source button and its licence)
    const words = WORDS.lede.replace(/^An /, "open-source ");
    for (const file of DESCRIBED) {
      const text = readFileSync(join(import.meta.dirname, "../../../../..", file), "utf8").replace(/\s+/g, " ");
      expect(text, file).toContain(words);
    }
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
    const words = [screen.getByRole("heading", { level: 1 }).parentElement, screen.getByText(WORDS.desktopNote)];
    for (const block of words) expect(block).toHaveClass("over-outline");
  });

  it("says in its opening words that the phones go online too; the privacy notice is the app's", () => {
    render(<Landing targets={PROD} />);
    expect(screen.getByRole("main")).toHaveTextContent(WORDS.about);
    expect(WORDS.about).toContain("the internet");
    expect(screen.queryByRole("region", { name: "Privacy" })).toBeNull();
  });

  it("shows the name as the wordmark, a line before the heading saying it to a screen reader", () => {
    const { container } = render(<Landing targets={PROD} />);
    const mark = container.querySelector("svg[data-wordmark]");
    expect(mark).toHaveAttribute("aria-hidden", "true");
    expect(mark?.textContent).toBe("");
    expect(mark).toHaveAttribute("shape-rendering", "crispEdges");
    const name = screen.getByText(WORDS.name, { exact: true });
    expect(name).toHaveClass("sr-only");
    expect(name.nextElementSibling?.contains(screen.getByRole("heading", { level: 1 }))).toBe(true);
    // the stylesheet sizes the wordmark as 27 x 8 cells (`.wordmark`)
    expect([COLUMNS, ROWS]).toEqual([27, 8]);
    expect(mark).toHaveAttribute("viewBox", `0 0 ${COLUMNS} ${ROWS}`);
  });

  it("is rendered as HTML with its head's lines and no script", () => {
    const { head, page } = renderPage(PROD);
    expect(head).toContain(`<title>${WORDS.title}</title>`);
    expect(head).toContain('<link rel="icon" href="favicon.svg" type="image/svg+xml"/>');
    expect(head).toContain(`<meta name="description" content="${WORDS.description}"/>`);
    // about as much as a search result shows
    expect(WORDS.title.length).toBeLessThanOrEqual(60);
    expect(WORDS.description.length).toBeLessThanOrEqual(160);
    expect(page).toContain(`href="${PROD.tryIt}"`);
    expect(`${head}${page}`).not.toMatch(/<script/i);
  });

  it("gives a search engine the page's address, and a shared link its title, its line and its picture", () => {
    const { head } = renderPage(PROD);
    expect(head).toContain('<link rel="canonical" href="https://ngfxe.com/"/>');
    const said = new Map(
      [...head.matchAll(/<meta (?:property|name)="([^"]+)" content="([^"]*)"/g)].map((m) => [m[1], m[2]]),
    );
    expect(Object.fromEntries([...said].filter(([k]) => /^(og|twitter):/.test(k ?? "")))).toEqual({
      "og:type": "website",
      "og:site_name": "ngfxe",
      "og:url": "https://ngfxe.com/",
      "og:title": WORDS.title,
      "og:description": WORDS.description,
      "og:image": "https://ngfxe.com/preview.png",
      "og:image:width": "1200",
      "og:image:height": "630",
      "og:image:alt": WORDS.preview,
      "twitter:card": "summary_large_image",
    });
    // the picture beside the page: as large as the head says, and light
    const png = readFileSync(join(import.meta.dirname, "../public", PREVIEW.file));
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([PREVIEW.width, PREVIEW.height]);
    expect(png.length).toBeLessThan(100_000);
    // each environment's its own address; a page with none of its own says none
    expect(renderPage(DEV).head).toContain('<link rel="canonical" href="https://dev.ngfxe.com/"/>');
    expect(renderPage(targetsFor("local", {})).head).not.toMatch(/canonical|og:|twitter:/);
  });

  it("names nothing it should not: no tracker, no other site than its own, the app's, the project's, the vote's and the DCT-3 emulator's", () => {
    const { head, page } = renderPage(PROD);
    const hosts = new Set([...`${head}${page}`.matchAll(/https?:\/\/([^/"'\s]+)/g)].map((m) => m[1]));
    hosts.delete("www.w3.org"); // the inline icons' SVG namespace, not a request
    expect([...hosts].sort()).toEqual(
      ["ngfxe.com", "app.ngfxe.com", "github.com", new URL(PHONE_VOTE).host, new URL(DCT3_EMULATOR).host].sort(),
    );
  });
});

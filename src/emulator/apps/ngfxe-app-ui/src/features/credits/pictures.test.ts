// SPDX-License-Identifier: MPL-2.0
// The skins' pictures as Credits and notices says them (`./pictures.ts`): a package's pictures of one credit, licence
// and terms once, their sources merged (a saved copy before the address it saved); the packages in Start new's order;
// the press pictures under their terms, each terms once with the pictures on them, a note of unknown terms last.

import { describe, expect, it } from "vitest";

import type { PictureCredit } from "@ngfxe/core";
import { pictureGroups, pictureLines } from "./pictures";

const TERMS = "Press Use Only. Copyright © Nokia, 2003.";
const BY = "https://creativecommons.org/licenses/by/4.0/";
const press = (archive: string, terms = TERMS, year = 2003): PictureCredit => ({
  credit: `Nokia press image, ${String(year)}`,
  terms,
  sources: [{ url: `http://nokia.example/${archive}.jpg`, archive: `https://web.archive.example/${archive}` }],
});
const mine: PictureCredit = {
  credit: "Jane Doe, 2024",
  licence: "CC-BY-4.0",
  sources: [{ url: "https://example.com/a" }],
};

describe("the skins' pictures as Credits and notices says them", () => {
  it("say a package's pictures of one credit once, their sources merged, each a saved copy where there is one", () => {
    // a press picture's line is its credit alone: its terms are said over its group
    expect(pictureLines([press("front"), press("back")])).toEqual([
      {
        words: "Nokia press image, 2003",
        licence: null,
        sources: [
          { href: "https://web.archive.example/front", name: "1" },
          { href: "https://web.archive.example/back", name: "2" },
        ],
      },
    ]);
    // one source: named so; a licensed picture's licence with its page; one with neither says its credit alone; an
    // address without a saved copy is linked as it is
    expect(pictureLines([mine, { credit: "the demo core", sources: [] }])).toEqual([
      {
        words: "Jane Doe, 2024",
        licence: { name: "CC-BY-4.0", href: BY },
        sources: [{ href: "https://example.com/a", name: "source" }],
      },
      { words: "the demo core", licence: null, sources: [] },
    ]);
  });

  it("end a credit of whole sentences with the dot alone where a licence or a source follows", () => {
    const words = (c: Partial<PictureCredit>) =>
      pictureLines([{ credit: "Nokia press image, 2004. Changed: screen opened.", sources: [], ...c }])[0]?.words;
    const said = "Nokia press image, 2004. Changed: screen opened";
    expect(words({ terms: TERMS, sources: [{ url: "https://example.com/a" }] })).toBe(said);
    expect(words({ licence: "CC-BY-4.0" })).toBe(said);
    // nothing after it: the sentence keeps its full stop; an ellipsis is no full stop
    expect(words({})).toBe(`${said}.`);
    expect(words({ credit: "Jane Doe and others...", licence: "CC-BY-4.0" })).toBe("Jane Doe and others...");
  });

  it("name a licence once: where the credit's own words do, its link says just licence", () => {
    const named = (credit: string, licence: string) => pictureLines([{ credit, licence, sources: [] }])[0]?.licence;
    expect(named("Jane Doe / A Museum, CC BY 4.0; straightened", "CC-BY-4.0")).toEqual({ name: "licence", href: BY });
    expect(named("Jane Doe, 2024", "CC0-1.0")).toEqual({
      name: "CC0-1.0",
      href: "https://creativecommons.org/publicdomain/zero/1.0/",
    });
    // a licence the format knows no page of: by its name, no link
    expect(named("Jane Doe, under MIT", "MIT")).toEqual({ name: "MIT", href: null });
  });

  it("group the press pictures under their terms, in Start new's order, the licensed first and unknown terms last", () => {
    const unknown = "Not known: the press kit was archived without the page that would have given its terms";
    const groups = pictureGroups([
      { title: "Nokia 6610i", builtIn: true, pictures: [press("a", "Terms of 2004.", 2004)] },
      {
        title: "Nokia 3220",
        builtIn: true,
        pictures: [press("b", unknown, 2005), press("c", "Terms of 2004.", 2004)],
      },
      { title: "Jane's phone", builtIn: false, pictures: [mine] },
      { title: "Nokia 6220", builtIn: true, pictures: [press("d"), press("e")] },
      { title: "Nokia 10", builtIn: true, pictures: [press("f")] },
    ]);
    const said = groups.map((g) => ({
      terms: g.terms,
      quoted: g.quoted,
      lines: g.lines.map((l) => `${l.title}: ${l.line.words} (${String(l.line.sources.length)})`),
    }));
    expect(said).toEqual([
      // the person's own, under their licences: listed after the built-in packages, said first on the page
      { terms: null, quoted: false, lines: ["Jane's phone: Jane Doe, 2024 (1)"] },
      // the publisher's words, in their text's order; the packages built in first, by title as numbers read
      {
        terms: TERMS,
        quoted: true,
        lines: ["Nokia 10: Nokia press image, 2003 (1)", "Nokia 6220: Nokia press image, 2003 (2)"],
      },
      {
        terms: "Terms of 2004.",
        quoted: true,
        lines: ["Nokia 3220: Nokia press image, 2004 (1)", "Nokia 6610i: Nokia press image, 2004 (1)"],
      },
      // the 3220's other picture under its own terms, not known
      { terms: unknown, quoted: false, lines: ["Nokia 3220: Nokia press image, 2005 (1)"] },
    ]);
    // no pictures at all: nothing to say
    expect(pictureGroups([])).toEqual([]);
  });
});

// SPDX-License-Identifier: MPL-2.0
// Sentence search: word matching, sentence splitting, snippets, the parts and cells searched, and a variant's
// inherited text found once; over small documents, then the worked examples.
import { describe, expect, it } from "vitest";

import { catalogOf, examplesFixture } from "../../test/support.ts";
import type { YamlMap } from "./wire.ts";
import {
  DEFAULT_PARTS,
  type Hit,
  findWords,
  needleParam,
  partOf,
  readNeedle,
  searchStatements,
  sentences,
  snippet,
} from "./search.ts";

const marked = (text: string, needle: string) => findWords(text, needle).map(([a, b]) => text.slice(a, b));
const shown = (h: Hit) => {
  let out = "";
  let at = 0;
  for (const [a, b] of h.marks) {
    out += `${h.text.slice(at, a)}[${h.text.slice(a, b)}]`;
    at = b;
  }
  return out + h.text.slice(at);
};

describe("how a query's words match", () => {
  it("each word begins a word of the text, in the query's order, at most three words apart", () => {
    expect(marked("and an FM stereo radio.", "FM radio")).toEqual(["FM stereo radio"]);
    expect(marked("Bluetooth 2.0 and the FM radio with RDS", "fm radio")).toEqual(["FM radio"]);
    expect(marked("an FM receiver that uses the headset cable as its radio", "FM radio")).toEqual([]);
    expect(marked("radio FM", "FM radio")).toEqual([]);
    // matches at a word's start: `radios` holds `radio`, `stereoradio` does not
    expect(marked("two radios", "radio")).toEqual(["radios"]);
    expect(marked("a stereoradio", "radio")).toEqual([]);
    // `118.4` is two adjacent words
    expect(marked("downloads at up to 118.4 kbit/s", "118.4")).toEqual(["118.4"]);
    // every run, none overlapping; case ignored
    expect(marked("Music keys and music player", "MUSIC")).toEqual(["Music", "music"]);
    expect(marked("anything", "  ")).toEqual([]);
  });

  it("cuts a paragraph into its sentences where a full stop is followed by a capital, a digit or a quote", () => {
    expect(sentences("One. Two 2.0 in. 3 more. “Quoted” end").map((s) => s.text)).toEqual([
      "One.",
      "Two 2.0 in.",
      "3 more.",
      "“Quoted” end",
    ]);
    expect(sentences("Mobile-review.com's news.").map((s) => s.text)).toEqual(["Mobile-review.com's news."]);
  });

  it("shows a long sentence cut around its words, `…` where something is left out", () => {
    const long = `${"word ".repeat(60)}the FM radio ${"tail ".repeat(40)}end.`;
    const cut = snippet(long, findWords(long, "FM radio"), true, true);
    expect(cut.text.startsWith("… word")).toBe(true);
    expect(cut.text.endsWith(" …")).toBe(true);
    expect(cut.text.length).toBeLessThan(260);
    expect(cut.marks.map(([a, b]) => cut.text.slice(a, b))).toEqual(["FM radio"]);
    // a short sentence whole; `…` before one that is not its statement's first
    const short = snippet("It had an FM radio.", [[10, 18]], false, true);
    expect(short).toEqual({ text: "… It had an FM radio.", marks: [[12, 20]] });
  });
});

const fact = (value: string | null, evidence = "[W]"): YamlMap => ({ value, evidence, source: "maker-2008" });
const MODEL: YamlMap = {
  about: {
    overview: fact("The M was a music phone. It had an FM stereo radio and music keys."),
    notable: [fact("The first with an FM radio"), fact(null, "[U]")],
  },
  spec: { media: fact("FM radio with RDS; a music player") },
  parts: { fm: fact("an FM radio chip", "[C:fw]") },
};
const VARIANT: YamlMap = {
  about: { same_as: "M-1", variant: fact("The M for other bands, its radio the same.") },
  spec: { same_as: "M-1" },
};
const products = [
  { id: "M-1", facts: MODEL },
  { id: "M-2", facts: VARIANT },
  { id: "M-3", facts: null },
];

describe("what is searched", () => {
  it("the account, the notable facts and the specification by default; each hit its cell and its sentence", () => {
    const r = searchStatements(products, [{ text: "FM radio", within: null }], DEFAULT_PARTS);
    expect(r.hits.map((h) => `${h.id} ${h.cell}[${h.index}] ${shown(h)}`)).toEqual([
      "M-1 about.overview[0] … It had an [FM stereo radio] and music keys.",
      "M-1 about.notable[0] The first with an [FM radio]",
      "M-1 spec.media[0] [FM radio] with RDS; a music player",
    ]);
    expect([r.total, r.types]).toEqual([3, 1]);
    // the engineering cells only when asked
    expect(searchStatements(products, [{ text: "FM radio", within: null }], ["facts"]).hits.map((h) => h.cell)).toEqual(
      ["parts.fm"],
    );
  });

  it("a variant's own text only: what it shows of its model is found once, under the model", () => {
    const r = searchStatements(products, [{ text: "radio", within: null }], DEFAULT_PARTS);
    expect(r.hits.filter((h) => h.id === "M-2").map((h) => h.cell)).toEqual(["about.variant"]);
    expect(r.types).toBe(2);
  });

  it("a word within a section or a cell is looked for there alone; several words marked each", () => {
    const within = (w: string) =>
      searchStatements(products, [{ text: "music", within: w }], DEFAULT_PARTS).hits.map((h) => h.cell);
    expect(within("about")).toEqual(["about.overview", "about.overview"]);
    expect(within("spec.media")).toEqual(["spec.media"]);
    const both = searchStatements(
      products,
      [
        { text: "music", within: null },
        { text: "keys", within: null },
      ],
      ["account"],
    );
    expect(both.hits.map(shown)).toEqual([
      "The M was a [music] phone. …",
      "… It had an FM stereo radio and [music] [keys].",
    ]);
    expect(searchStatements(products, [], DEFAULT_PARTS)).toEqual({ hits: [], total: 0, types: 0 });
  });

  it("names a cell's part, and writes a needle in an address and reads it back", () => {
    expect(["about.notable", "about.inside", "spec.price", "parts.fm"].map(partOf)).toEqual([
      "notable",
      "account",
      "spec",
      "facts",
    ]);
    for (const n of [
      { text: "FM radio", within: null },
      { text: "a~b", within: "about" },
      { text: "radio", within: "spec.media" },
    ])
      expect(readNeedle(needleParam(n))).toEqual(n);
    expect(readNeedle("no tilde")).toBeNull();
    expect(readNeedle("Bad Cell~x")).toBeNull();
  });

  it("over the worked examples: the 6220's and the 5320's sentences, the 5320's variant adding none", async () => {
    const catalog = await catalogOf(examplesFixture());
    const r = catalog.search([{ text: "FM radio", within: null }], DEFAULT_PARTS);
    // catalog order: DCT-4, then BB5
    expect(r.hits.map((h) => `${h.id} ${h.cell}`)).toEqual([
      "RH-20 about.overview",
      "RH-20 spec.media",
      "RM-409 about.inside",
      "RM-409 spec.media",
    ]);
    expect(r.hits.find((h) => h.cell === "about.inside")?.text).toContain("Bluetooth 2.0 and the FM radio with RDS");
  });
});

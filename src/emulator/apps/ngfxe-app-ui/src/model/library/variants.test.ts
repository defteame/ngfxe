// SPDX-License-Identifier: MPL-2.0
// A package's variants as a person chooses them: one list in three groups, the reference first; the search; the words a
// variant is told in. The entries are made up, shaped like the factory's `firmware_variants`.

import { describe, expect, it } from "vitest";

import type { VariantOffer } from "../../core/types";
import { readDieId, referenceDieOf } from "./models";
import {
  COUNTRIES,
  NOT_FULLY_TESTED,
  NOT_FULLY_TESTED_WORDS,
  NOT_TESTED,
  NOT_TESTED_WORDS,
  NOT_TRIALLED,
  TRIALLED,
  buildMark,
  chosenEntry,
  countriesOf,
  entryMark,
  grouped,
  languagesOf,
  referenceOf,
  search,
  stillNeeded,
  trialWords,
  variantLine,
  variantName,
} from "./variants";

const L = {
  en: { name: "UK00", tag: "en-GB", english: "English", own: "English" },
  fr: { name: "FRA0", tag: "fr", english: "French", own: "Français" },
  de: { name: "DEU0", tag: "de", english: "German", own: "Deutsch" },
  fi: { name: "FIN0", tag: "fi", english: "Finnish", own: "Suomi" },
  sv: { name: "SWE0", tag: "sv", english: "Swedish", own: "Svenska" },
  uk: { name: "UKRA", tag: "uk", english: "Ukrainian", own: "Українська" },
  zh: { name: "CHHK", tag: "zh-Hant-HK", english: "Chinese (Hong Kong)", own: "中文（香港）" },
  // a name the tools' table lacks: the pack's own spelling, no tag
  xx: { name: "XX99" },
};

function offer(slug: string, o: Partial<VariantOffer>): VariantOffer {
  return {
    slug,
    codes: o.code != null ? [o.code] : [],
    groups: o.code != null ? [{ code: o.code, group: o.group ?? null }] : [],
    languages: [],
    reference: false,
    die: `ab12-0110-${slug}`,
    complete: true,
    ...o,
  };
}

const EURO_B = offer("0500010", { code: "0500010", group: "Euro B", letter: "b", languages: [L.en, L.fi, L.sv] });
const EURO_A = offer("0500001", {
  code: "0500001",
  group: "Euro A",
  letter: "a",
  languages: [L.en, L.fr, L.de],
  reference: true,
  die: "ab12-0110",
});
const UKRAINE = offer("0500020", {
  code: "0500020",
  group: "Country Variant Ukraine",
  letter: "c",
  languages: [L.uk, L.en],
  kind: "country",
});
const NORTH = offer("0500030", {
  code: "0500030",
  group: "Operator North",
  letter: "a",
  languages: [L.en, L.fr, L.de],
  kind: "operator",
});
const PACK_D = offer("pack-d", { letter: "d", languages: [L.zh, L.xx] });
const BARE = offer("pack-e", { letter: "e" });
// the factory's order, the reference variant not first
const ALL = [EURO_B, EURO_A, UKRAINE, NORTH, PACK_D];

describe("a package's variants as a person chooses them", () => {
  it("are one list in three groups — Standard, Country editions, Operator editions —, the reference variant first", () => {
    expect(grouped(ALL).map((g) => [g.title, g.entries.map((e) => e.slug)])).toEqual([
      ["Standard", ["0500001", "0500010", "pack-d"]],
      ["Country editions", ["0500020"]],
      ["Operator editions", ["0500030"]],
    ]);
    // a group with no entry is left out
    expect(grouped([EURO_A, EURO_B]).map((g) => g.kind)).toEqual(["standard"]);
    expect(referenceOf(ALL)).toBe(EURO_A);
    expect(referenceOf([EURO_B])).toBeUndefined();
  });

  it("build the one chosen, else the reference, else the first the files hold whole", () => {
    expect(chosenEntry(ALL, null)).toBe(EURO_A);
    expect(chosenEntry(ALL, "0500030")).toBe(NORTH);
    expect(chosenEntry(ALL, "0599999")).toBe(EURO_A);
    // loose files: the reference lacks a file and another variant does not
    const lacking = { ...EURO_A, complete: false, lacks: "ab120_nai1.10a" };
    expect(chosenEntry([lacking, EURO_B], undefined)).toBe(EURO_B);
    expect(chosenEntry([lacking, EURO_B], EURO_A.slug)).toBe(lacking);
    // none whole: the reference, else the first
    const b = { ...EURO_B, complete: false };
    expect(chosenEntry([b, lacking], null)).toBe(lacking);
    expect(chosenEntry([b], null)).toBe(b);
    expect(chosenEntry([], null)).toBeUndefined();
  });

  it("say what they still need in the factory's words, a whole one nothing", () => {
    const words = "ab120n.l120 and ab120n.u120";
    expect(stillNeeded({ ...EURO_A, complete: false, lacks: words })).toBe(words);
    expect(stillNeeded({ ...EURO_A, complete: false })).toBeNull();
    expect(stillNeeded(EURO_A)).toBeNull();
    expect(stillNeeded(undefined)).toBeNull();
  });

  it("name each entry by its group, else its languages spelled out, else its pack", () => {
    expect(variantName(EURO_A)).toBe("Euro A");
    expect(languagesOf(EURO_A)).toEqual(["English", "French", "German"]);
    // a language the table lacks: as the pack spells it
    expect(variantName(PACK_D)).toBe("Chinese (Hong Kong), XX99");
    expect(variantName(BARE)).toBe("language pack e");
    expect(variantLine(EURO_A)).toBe(`Euro A — English, French, German · ${TRIALLED}`);
    expect(variantLine(EURO_B)).toBe(`Euro B — English, Finnish, Swedish · ${NOT_TRIALLED}`);
    expect(variantLine(PACK_D)).toBe(`Chinese (Hong Kong), XX99 · ${NOT_TRIALLED}`);
  });

  it("are found by a language: its English name, its own, its tag — a word of them starting so", () => {
    const slugs = (q: string) => search(ALL, q).map((e) => e.slug);
    expect(slugs("finn")).toEqual(["0500010"]);
    expect(slugs("SUOMI")).toEqual(["0500010"]);
    expect(slugs("deutsch")).toEqual(["0500001", "0500030"]);
    expect(slugs("hong kong")).toEqual(["pack-d"]);
    expect(slugs("kong")).toEqual(["pack-d"]);
    expect(slugs("zh")).toEqual(["pack-d"]);
    // nothing is found inside a word
    expect(slugs("innish")).toEqual([]);
    // an empty search finds every entry, in the list's order
    expect(slugs("  ")).toEqual(ALL.map((e) => e.slug));
  });

  it("are found by a country, through the emulator's own small table of countries and their languages", () => {
    const slugs = (q: string) => search(ALL, q).map((e) => e.slug);
    // Finland's first language: Finnish
    expect(slugs("Finland")).toEqual(["0500010"]);
    // a country edition's group names its country itself
    expect(slugs("ukraine")).toEqual(["0500020"]);
    // Switzerland's first language: German
    expect(slugs("switz")).toEqual(["0500001", "0500030"]);
    // its other names, its regional tags matched whole (Hong Kong's zh-Hant-HK)
    expect(countriesOf("Czechia").map((c) => c.name)).toEqual(["Czech Republic"]);
    expect(slugs("Hong")).toEqual(["pack-d"]);
    // a country none of whose languages a pack carries: nothing
    expect(slugs("Brazil")).toEqual([]);
    // the table is the emulator's aid: a country a name, its languages tags
    for (const c of COUNTRIES) {
      expect(c.languages.length).toBeGreaterThan(0);
      for (const t of c.languages) expect(t).toMatch(/^[a-z]{2,3}(-[A-Za-z0-9]+)*$/);
    }
  });

  it("are found by an operator, a product code or a pack's letter", () => {
    const slugs = (q: string) => search(ALL, q).map((e) => e.slug);
    expect(slugs("north")).toEqual(["0500030"]);
    expect(slugs("operator")).toEqual(["0500030"]);
    expect(slugs("0500010")).toEqual(["0500010"]);
    expect(slugs("050000")).toEqual(["0500001"]);
    expect(slugs("pack d")).toEqual(["pack-d"]);
  });

  it("say what a variant other than the tested one is, in one place", () => {
    expect(trialWords("not_trialled")).toBe(NOT_TRIALLED);
    expect(NOT_TRIALLED).toBe("untested variant");
    expect(TRIALLED).toBe("tested");
  });

  it("say what phone software never tested is, beside it: every variant of it untested", () => {
    expect(trialWords("not_tested")).toBe(NOT_TESTED);
    expect(NOT_TESTED).toBe("untested version");
    expect(NOT_TESTED_WORDS).toBe(
      "Untested version: ngfxe's tests do not run this version. Its display, calls or sound may not work.",
    );
    const reference = ALL.find((e) => e.reference);
    const other = ALL.find((e) => !e.reference);
    if (!reference || !other) throw new Error("the made-up list has both");
    expect([entryMark(reference), entryMark(other)]).toEqual([TRIALLED, NOT_TRIALLED]);
    expect([entryMark(reference, "not_tested"), entryMark(other, "not_tested")]).toEqual([NOT_TESTED, NOT_TESTED]);
    expect(variantLine(reference, "not_tested").endsWith(` · ${NOT_TESTED}`)).toBe(true);
    expect(buildMark("not_tested")).toEqual({ mark: NOT_TESTED, words: NOT_TESTED_WORDS });
  });

  it("say what a build being brought up is, beside it: tested in part, every variant of it so", () => {
    expect(trialWords("not_fully_tested")).toBe(NOT_FULLY_TESTED);
    expect(NOT_FULLY_TESTED).toBe("not fully tested");
    expect(NOT_FULLY_TESTED_WORDS).toBe("Not fully tested: ngfxe's tests cover only part of this version.");
    expect(buildMark("not_fully_tested")).toEqual({ mark: NOT_FULLY_TESTED, words: NOT_FULLY_TESTED_WORDS });
    expect([buildMark(undefined), buildMark("not_trialled")]).toEqual([null, null]);
    const reference = ALL.find((e) => e.reference);
    const other = ALL.find((e) => !e.reference);
    if (!reference || !other) throw new Error("the made-up list has both");
    expect([entryMark(reference, "not_fully_tested"), entryMark(other, "not_fully_tested")]).toEqual([
      NOT_FULLY_TESTED,
      NOT_FULLY_TESTED,
    ]);
    expect(variantLine(other, "not_fully_tested").endsWith(` · ${NOT_FULLY_TESTED}`)).toBe(true);
  });

  it("read a variant's die id as the catalogue does: its build, its slug, its source", () => {
    expect(readDieId("rh20-0634")).toEqual({ build: "rh20-0634", variant: null, bare: false });
    expect(readDieId("rh20-0634-bare")).toEqual({ build: "rh20-0634", variant: null, bare: true });
    expect(readDieId("rh20-0634-0510960")).toEqual({ build: "rh20-0634", variant: "0510960", bare: false });
    expect(readDieId("rh20-0634-pack-e-bare")).toEqual({ build: "rh20-0634", variant: "pack-e", bare: true });
    expect(readDieId("rh20-v0515-bare")).toEqual({ build: "rh20-v0515", variant: null, bare: true });
    // a variant's image shares its build's own die's row, laid as it is
    expect(referenceDieOf("rh20-0634-0510960-bare")).toBe("rh20-0634-bare");
    expect(referenceDieOf("rh20-0634-pack-e")).toBe("rh20-0634");
    expect(referenceDieOf("rh20-0634")).toBe("rh20-0634");
  });
});

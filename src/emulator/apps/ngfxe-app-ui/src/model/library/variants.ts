// SPDX-License-Identifier: MPL-2.0
// A firmware's variants: the language packs and contents it carries for one phone software (a region's, a language's,
// an operator's edition), as the factory lists them (`firmware_variants`: the package's table, product codes that lay
// the same files as one entry, or the language packs among loose files). One list in three groups (Standard, Country
// editions, Operator editions; the factory's `kind`), the reference variant first and marked; a search by language,
// country, operator or product code (countries through a small table kept here, the emulator's aid and not Nokia's
// data); and the marks *untested variant*, *untested version* and *not fully tested* (which image carries which is the
// catalogue's rule, by die id: the protocol's `Trial`).

import type { Trial, VariantOffer } from "../../core/types";

/** The mark of a variant ngfxe's tests do not run, as a second line or a badge. */
export const NOT_TRIALLED = "untested variant";

export const TRIALLED = "tested";

/** The mark of a version no build registers, whatever its variant, as a second line or a badge. */
export const NOT_TESTED = "untested version";

/** [`NOT_TESTED`] explained under a build's version (the factory's words, `ngfxe_emu_factory::variant::not_tested`). */
export const NOT_TESTED_WORDS =
  "Untested version: ngfxe's tests do not run this version. Its display, calls or sound may not work.";

/** The mark of a build being brought up, whatever its variant, as a second line or a badge. */
export const NOT_FULLY_TESTED = "not fully tested";

/** [`NOT_FULLY_TESTED`] explained under a build's version (the factory's words,
 *  `ngfxe_emu_factory::variant::not_fully_tested`). */
export const NOT_FULLY_TESTED_WORDS = "Not fully tested: ngfxe's tests cover only part of this version.";

/** What an operator's edition carries [C]: its content, never its settings. */
export const OPERATOR_WORDS = "Content only, not settings.";

const TRIAL_WORDS: Record<Trial, string> = {
  not_trialled: NOT_TRIALLED,
  not_tested: NOT_TESTED,
  not_fully_tested: NOT_FULLY_TESTED,
};

/** A kept image's mark in words (the protocol's `Trial`). */
export function trialWords(t: Trial): string {
  return TRIAL_WORDS[t];
}

/** A build's own mark, which every variant of it carries, and what it means: *untested version* for a version no build
 *  registers, *not fully tested* for a build being brought up; null for a tested build. */
export function buildMark(trial?: Trial): { mark: string; words: string } | null {
  if (trial === "not_tested") return { mark: NOT_TESTED, words: NOT_TESTED_WORDS };
  if (trial === "not_fully_tested") return { mark: NOT_FULLY_TESTED, words: NOT_FULLY_TESTED_WORDS };
  return null;
}

/** An entry's languages in English (the tools' table's); a name the table lacks as the pack spells it. */
export function languagesOf(o: VariantOffer): string[] {
  return o.languages.map((l) => l.english ?? l.name);
}

/** An entry's name: its group (`Euro E`), else its languages, else its pack's letter. */
export function variantName(o: VariantOffer): string {
  if (o.group != null && o.group !== "") return o.group;
  const langs = languagesOf(o);
  if (langs.length > 0) return langs.join(", ");
  return o.letter != null ? `language pack ${o.letter}` : "another variant";
}

type VariantKind = "standard" | "country" | "operator";

/** A group of the list: its title and entries (the reference variant first). */
interface VariantGroup {
  kind: VariantKind;
  title: string;
  entries: VariantOffer[];
}

const TITLES: Record<VariantKind, string> = {
  standard: "Standard",
  country: "Country editions",
  operator: "Operator editions",
};

/** The entries in their groups, each in the factory's order with the reference variant first; an empty group is left
 *  out. */
export function grouped(entries: readonly VariantOffer[]): VariantGroup[] {
  const order: VariantKind[] = ["standard", "country", "operator"];
  return order
    .map((kind) => ({
      kind,
      title: TITLES[kind],
      entries: entries
        .filter((e) => (e.kind ?? "standard") === kind)
        .sort((a, b) => Number(b.reference) - Number(a.reference)),
    }))
    .filter((g) => g.entries.length > 0);
}

export function referenceOf(entries: readonly VariantOffer[]): VariantOffer | undefined {
  return entries.find((e) => e.reference);
}

/** The variant a build's card builds: the one chosen (by slug), else the reference variant where the files hold it
 *  whole, else the first they hold whole (loose files holding another variant only), else the reference, or the first.
 */
export function chosenEntry(
  entries: readonly VariantOffer[],
  slug: string | null | undefined,
): VariantOffer | undefined {
  const whole = entries.filter((e) => e.complete);
  return (
    entries.find((e) => slug != null && e.slug === slug) ??
    referenceOf(whole) ??
    whole[0] ??
    referenceOf(entries) ??
    entries[0]
  );
}

/** What the variant a card builds still needs, in the factory's words (`RA2n4511.l120 and RA2n4511.u120`): a file of it
 *  that none of those given holds. Null: it is whole, or the factory names nothing. */
export function stillNeeded(chosen: VariantOffer | undefined): string | null {
  return chosen === undefined || chosen.complete ? null : (chosen.lacks ?? null);
}

/** A country and its readers' languages by tag: the emulator's search aid, not Nokia's data (a package names a country
 *  only in a row such as "Country Variant Finland"). */
export interface Country {
  name: string;
  /** Other names it is searched by. */
  aka?: readonly string[];
  /** Its languages' tags (BCP 47): a pack matches by its tag, or by its primary subtag. */
  languages: readonly string[];
}

/** The countries a search knows. */
export const COUNTRIES: readonly Country[] = [
  { name: "Argentina", languages: ["es-419", "es"] },
  { name: "Australia", languages: ["en"] },
  { name: "Austria", languages: ["de"] },
  { name: "Belarus", languages: ["ru", "be"] },
  { name: "Belgium", languages: ["nl", "fr", "de"] },
  { name: "Brazil", languages: ["pt-BR"] },
  { name: "Bulgaria", languages: ["bg"] },
  { name: "Canada", languages: ["en", "fr-CA"] },
  { name: "China", languages: ["zh-Hans-CN", "zh-Hans"] },
  { name: "Croatia", languages: ["hr"] },
  { name: "Czech Republic", aka: ["Czechia"], languages: ["cs"] },
  { name: "Denmark", languages: ["da"] },
  { name: "Egypt", languages: ["ar"] },
  { name: "Estonia", languages: ["et", "ru"] },
  { name: "Finland", languages: ["fi", "sv"] },
  { name: "France", languages: ["fr"] },
  { name: "Germany", languages: ["de"] },
  { name: "Greece", languages: ["el"] },
  { name: "Hong Kong", languages: ["zh-Hant-HK", "zh-Hant"] },
  { name: "Hungary", languages: ["hu"] },
  { name: "Iceland", languages: ["is"] },
  { name: "India", languages: ["hi", "en"] },
  { name: "Indonesia", languages: ["id"] },
  { name: "Iran", languages: ["fa"] },
  { name: "Ireland", languages: ["en"] },
  { name: "Israel", languages: ["he", "ar"] },
  { name: "Italy", languages: ["it"] },
  { name: "Kazakhstan", languages: ["ru", "kk"] },
  { name: "Kenya", languages: ["sw", "en"] },
  { name: "Latvia", languages: ["lv", "ru"] },
  { name: "Lebanon", languages: ["ar", "fr"] },
  { name: "Lithuania", languages: ["lt", "ru"] },
  { name: "Malaysia", languages: ["ms", "en", "zh-Hans"] },
  { name: "Mexico", languages: ["es-419"] },
  { name: "Netherlands", aka: ["Holland"], languages: ["nl"] },
  { name: "Norway", languages: ["no"] },
  { name: "Pakistan", languages: ["ur", "en"] },
  { name: "Philippines", languages: ["tl", "en"] },
  { name: "Poland", languages: ["pl"] },
  { name: "Portugal", languages: ["pt"] },
  { name: "Romania", languages: ["ro"] },
  { name: "Russia", languages: ["ru"] },
  { name: "Saudi Arabia", languages: ["ar"] },
  { name: "Serbia", languages: ["sr-Latn", "sr"] },
  { name: "Singapore", languages: ["en", "zh-Hans", "ms"] },
  { name: "Slovakia", languages: ["sk"] },
  { name: "Slovenia", languages: ["sl"] },
  { name: "South Africa", languages: ["en", "af", "zu", "xh", "st"] },
  { name: "Spain", languages: ["es"] },
  { name: "Sweden", languages: ["sv"] },
  { name: "Switzerland", languages: ["de", "fr", "it"] },
  { name: "Taiwan", languages: ["zh-Hant"] },
  { name: "Tanzania", languages: ["sw", "en"] },
  { name: "Thailand", languages: ["th"] },
  { name: "Turkey", aka: ["Türkiye"], languages: ["tr"] },
  { name: "Ukraine", languages: ["uk", "ru"] },
  { name: "United Arab Emirates", aka: ["UAE"], languages: ["ar"] },
  { name: "United Kingdom", aka: ["UK", "Britain", "Great Britain", "England"], languages: ["en"] },
  { name: "United States", aka: ["USA", "US", "America"], languages: ["en-US", "en"] },
  { name: "Vietnam", aka: ["Viet Nam"], languages: ["vi"] },
];

/** The primary subtag of a language tag (`zh-Hant-HK` → `zh`). */
function primary(tag: string): string {
  return tag.split("-")[0]?.toLowerCase() ?? "";
}

/** The countries `q` names (a name or another name, any case, by prefix). */
export function countriesOf(q: string): Country[] {
  const want = q.trim().toLowerCase();
  if (want.length < 2) return [];
  return COUNTRIES.filter((c) => [c.name, ...(c.aka ?? [])].some((n) => n.toLowerCase().startsWith(want)));
}

/** Whether `o` carries a language of `tags`: by the whole tag, else for a country's plain tag (`uk`) by the primary
 *  subtag. A country's first language ranks the search. */
function carriesAny(o: VariantOffer, tags: readonly string[]): boolean {
  return o.languages.some((l) => {
    const t = l.tag?.toLowerCase();
    if (t == null) return false;
    return tags.some((w) => {
      const x = w.toLowerCase();
      return t === x || (!x.includes("-") && primary(t) === x);
    });
  });
}

/** What a search matches an entry by: its languages (English, own, tag, pack name), its rows' groups and codes, its
 *  letter. */
function haystack(o: VariantOffer): string[] {
  return [
    ...o.languages.flatMap((l) => [l.english, l.own, l.tag, l.name].filter((x): x is string => x != null)),
    ...o.groups.flatMap((r) => [r.group, r.code].filter((x): x is string => x != null)),
    ...(o.group != null ? [o.group] : []),
    ...(o.letter != null ? [o.letter, `pack ${o.letter}`] : []),
  ].map((x) => x.toLowerCase());
}

/** The entries search `q` finds, in list order: by a word of a language, group, product code or letter starting with
 *  it, or by carrying a language of a country it names (`COUNTRIES`). An empty search finds all. */
export function search(entries: readonly VariantOffer[], q: string): VariantOffer[] {
  const want = q.trim().toLowerCase();
  if (want === "") return [...entries];
  const countries = countriesOf(want);
  const tags = countries.flatMap((c) => c.languages.slice(0, 1));
  return entries.filter((o) => {
    const words = haystack(o).flatMap((h) => [h, ...h.split(/[\s,()/-]+/)]);
    if (words.some((w) => w.startsWith(want))) return true;
    return tags.length > 0 && carriesAny(o, tags);
  });
}

/** An entry's mark: every entry of an unregistered version or of a build being brought up carries the build's own mark
 *  ([`buildMark`]); else the reference variant is tested and any other untested. */
export function entryMark(o: VariantOffer, trial?: Trial): string {
  const own = buildMark(trial);
  if (own) return own.mark;
  return o.reference ? TRIALLED : NOT_TRIALLED;
}

/** An entry's line on the build's card: its name, its languages, and its mark
 *  (`Euro G — English, French, German, Spanish, Arabic · tested`). */
export function variantLine(o: VariantOffer, trial?: Trial): string {
  const langs = languagesOf(o).join(", ");
  const name = variantName(o);
  const head = langs !== "" && name !== langs ? `${name} — ${langs}` : name;
  return `${head} · ${entryMark(o, trial)}`;
}

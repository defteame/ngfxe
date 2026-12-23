// SPDX-License-Identifier: MPL-2.0
// The skins' pictures as *Credits and notices* says them (`./CreditsDialog.tsx`): a package's pictures of one credit,
// licence and terms said once, their sources merged (a front and a back view share their credit, each with its own
// address); the packages in Start new's order (built in first, by title); the press pictures under their terms, each
// terms said once with the pictures on them, so a package with pictures on two terms shows each picture under its own
// and no line says "press" twice.

import type { PictureCredit } from "@ngfxe/core";

import { licencePage } from "../../model/credits/licences";

/** A line of a package's pictures: its words (the credit), its licence where it has one (its name, and its page where
 *  the format knows it, as a Creative Commons licence asks), and its sources (each a saved copy where the manifest
 *  names one, else the address it was published at). */
export interface PictureLine {
  readonly words: string;
  readonly licence: { readonly name: string; readonly href: string | null } | null;
  readonly sources: readonly { readonly href: string; readonly name: string }[];
}

/** A package's pictures as the dialog lists them: its title, whether it is built in, and its pictures' credits. */
export interface CreditedPackage {
  readonly title: string;
  readonly builtIn: boolean;
  readonly pictures: readonly PictureCredit[];
}

/** Pictures said together: `terms` null for those under a licence (or with a credit alone), else the press pictures on
 *  those terms, `quoted` where the terms are the publisher's words rather than a note that they are not known or not
 *  recorded (the manifests' "Not known: …", where a press kit was saved without the page that gave its terms); each
 *  line with its package's title. */
export interface PictureGroup {
  readonly terms: string | null;
  readonly quoted: boolean;
  readonly lines: readonly { readonly title: string; readonly line: PictureLine }[];
}

/** The dot between two things said on one line, held to the words before it (a no-break space before it), so a
 *  wrapped line never starts with one. */
export const DOT = "\u00a0· ";

/** Whether a picture is a press picture: its publisher's terms given and no licence (`ngfxe_skin::v5::Rights`). */
function press(c: PictureCredit): boolean {
  return (c.licence ?? null) === null && (c.terms ?? "").trim() !== "";
}

/** Whether terms are a note that they are not known or not recorded, not the publisher's words. */
function note(terms: string): boolean {
  return /^not (known|recorded)\b/i.test(terms);
}

/** A picture's licence as its line names it: by its identifier, or just "licence" where the credit's own words name it
 *  ("…, CC BY 4.0") and its page is linked. */
function licenceOf(c: PictureCredit): PictureLine["licence"] {
  const licence = (c.licence ?? "").trim();
  if (licence === "") return null;
  const href = licencePage(licence);
  const plain = (words: string) => words.replaceAll("-", " ");
  return { name: href !== null && plain(c.credit).includes(plain(licence)) ? "licence" : licence, href };
}

/** A credit's words with a licence or a source after them: the dot between (`DOT`) ends them, so a sentence's own full
 *  stop goes. */
function beforeDot(words: string): string {
  return words.endsWith(".") && !words.endsWith("..") ? words.slice(0, -1) : words;
}

/** A package's pictures of one credit, licence and terms as one line, their sources merged in order; a press picture's
 *  line says its credit alone (its terms are said over its group, `pictureGroups`). */
export function pictureLines(credits: readonly PictureCredit[]): PictureLine[] {
  const groups: { key: string; first: PictureCredit; hrefs: string[] }[] = [];
  for (const c of credits) {
    const key = JSON.stringify([c.credit, c.licence ?? null, press(c) ? (c.terms ?? "").trim() : null]);
    const hrefs = c.sources.map((s) => s.archive ?? s.url);
    const same = groups.find((g) => g.key === key);
    if (same) same.hrefs.push(...hrefs.filter((h) => !same.hrefs.includes(h)));
    else groups.push({ key, first: c, hrefs: [...new Set(hrefs)] });
  }
  return groups.map(({ first, hrefs }) => {
    const licence = licenceOf(first);
    return {
      words: licence === null && hrefs.length === 0 ? first.credit : beforeDot(first.credit),
      licence,
      sources: hrefs.map((href, i) => ({ href, name: hrefs.length === 1 ? "source" : String(i + 1) })),
    };
  });
}

/** The packages' pictures in groups: those under a licence first, then the press pictures by their terms (the
 *  publisher's words in their text's order, notes last), each group's lines in Start new's order of the packages
 *  (built in first, then by title as a person reads numbers). */
export function pictureGroups(packages: readonly CreditedPackage[]): PictureGroup[] {
  const byTitle = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true });
  const order = [...packages].sort((a, b) => Number(b.builtIn) - Number(a.builtIn) || byTitle(a.title, b.title));
  const licensed: { title: string; line: PictureLine }[] = [];
  const byTerms = new Map<string, { title: string; line: PictureLine }[]>();
  for (const p of order) {
    // a package's credits, split by the terms they are on, so each line stands under its own
    const on = new Map<string | null, PictureCredit[]>();
    for (const c of p.pictures) {
      const terms = press(c) ? (c.terms ?? "").trim() : null;
      on.set(terms, [...(on.get(terms) ?? []), c]);
    }
    for (const [terms, credits] of on) {
      const lines = pictureLines(credits).map((line) => ({ title: p.title, line }));
      if (terms === null) licensed.push(...lines);
      else byTerms.set(terms, [...(byTerms.get(terms) ?? []), ...lines]);
    }
  }
  const pressed = [...byTerms.entries()]
    .map(([terms, lines]) => ({ terms, quoted: !note(terms), lines }))
    .sort((a, b) => Number(b.quoted) - Number(a.quoted) || byTitle(a.terms, b.terms));
  return [...(licensed.length > 0 ? [{ terms: null, quoted: false, lines: licensed }] : []), ...pressed];
}

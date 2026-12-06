// SPDX-License-Identifier: MPL-2.0
// The catalog's sources (`sources.yaml`), cited by id in statements: `census:dct4 core`,
// `doc:rh30/L3 L4 Issue 2 2004-11 RH-30 RH-31/02-rh30-parts p. 11`, `prior:manifest row 129`. The id comes first,
// then the part, document set and page, or row. `cargo xtask catalog check` requires every cited id to have an entry and
// every entry to be cited; the page links an id to its entry on the Sources page.

import { maps, str, strs, text } from "./facts.ts";
import type { PublicSource, PublicSources, YamlMap } from "./wire.ts";

/** An id's prefixes, by kind of source: the catalog's measurements, prior work, readings of Nokia's documents,
 *  surveys, listings, web pages, documents. */
export const SOURCE_PREFIXES = ["census", "prior", "reading", "survey", "listing", "web", "doc"] as const;

/** A cited id, as a regex source: a prefix, `:`, then lower-case letters, digits and `-`; not inside a word, path or
 *  address (the rule of `ngfxe-catalog-facts`'s `sources.rs`). */
export const SOURCE_ID = `(?<![\\w/.:-])(?:${SOURCE_PREFIXES.join("|")}):[a-z0-9][a-z0-9-]*`;

/** The ids a text cites, in order; web addresses are skipped. */
export function citedSources(textIn: string): string[] {
  const bare = textIn.replace(/https?:\/\/\S+/g, " ");
  return [...bare.matchAll(new RegExp(SOURCE_ID, "g"))].map((m) => m[0]);
}

/** `sources.yaml` as the page reads it: a missing key reads as null or empty (`cargo xtask catalog check` reports it). */
export function sourcesOf(doc: YamlMap | null): PublicSources {
  return {
    kinds: maps(doc?.kinds).map((k) => ({ kind: text(k.kind), description: text(k.description) })),
    sources: maps(doc?.sources).map((s): PublicSource => ({
      id: text(s.id),
      kind: text(s.kind),
      title: text(s.title),
      publisher: str(s.publisher),
      url: str(s.url),
      archived: str(s.archived),
      read: str(s.read),
      date: str(s.date),
      designators: strs(s.designators),
      description: str(s.description),
    })),
  };
}

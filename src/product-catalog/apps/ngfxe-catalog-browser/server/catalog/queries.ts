// SPDX-License-Identifier: MPL-2.0
// What the routes ask of a reading: a product type whole, a cell of every type, the sentences that hold some words, the
// deep text, an item's carriers, and which pictures and originals may be served.

import { statSync } from "node:fs";
import { join } from "node:path";

import { heldOriginalName, sectionOf } from "../../src/model/account.ts";
import { cellsOf, factsOf, int, map, maps, str, strs, text } from "../../src/model/facts.ts";
import { SECTIONS } from "../../src/model/generated/schema.ts";
import { type Needle, type SearchPart, type SearchResult, searchStatements } from "../../src/model/search.ts";
import type { Carrier, CellColumn, DeepText, Fact, PictureFile, ProductDetail, YamlMap } from "../../src/model/wire.ts";
import type { Reading } from "./reading.ts";

/** A held original: its path in the originals folder, and its record's size and SHA-256. */
export interface HeldOriginal {
  path: string;
  bytes: number | null;
  sha256: string | null;
}

/** A product type's whole detail, or null for an unknown designator. Its held originals are those the walk found;
 *  `originals` is whether the server serves any. */
export function productDetail(
  reading: Reading,
  id: string,
  rootPath: string,
  originals: boolean,
): ProductDetail | null {
  const p = reading.products.get(id);
  if (p === undefined) return null;
  return {
    id: p.id,
    folder: p.folder,
    folder_path: join(rootPath, ...p.folder.split("/")),
    facts: p.facts,
    builds: p.builds,
    files: p.files,
    pictures: p.pictures,
    photo_of: p.photoOf,
    originals: originals
      ? maps(p.facts?.photos)
          .map(heldOriginalName)
          .filter((name): name is string => name !== null && p.originals.includes(name))
      : null,
  };
}

/** The held original `name` (`<stem>-original.<ext>`) of the type in `folder`: only for a record with
 *  `original_format`, and only when the originals folder holds the file; else null. */
export function heldOriginal(
  reading: Reading,
  originalsPath: string,
  folder: string,
  name: string,
): HeldOriginal | null {
  const p = reading.folders.get(folder);
  const record = maps(p?.facts?.photos).find((r) => heldOriginalName(r) === name);
  if (record === undefined) return null;
  const path = join(originalsPath, ...folder.split("/"), name);
  try {
    if (!statSync(path).isFile()) return null;
  } catch {
    return null;
  }
  return { path, bytes: int(record.bytes), sha256: str(record.sha256) };
}

/** The picture `file` (`<generation>/<folder>/<name>`) where the type in `folder` records it and the pictures' folder
 *  holds it: the only pictures served. */
export function servedPicture(reading: Reading, folder: string, file: string): PictureFile | null {
  const p = reading.folders.get(folder);
  return p?.shown.includes(file) === true ? (p.pictures.find((x) => x.file === file) ?? null) : null;
}

/** One fact cell (`section.key`) of every product type, or null for a name that is no cell. An `about` or `spec`
 *  cell is read through `same_as`, inherited statements marked `from`; `about` or `spec` alone is the whole
 *  section. Made once per reading. */
export function cellColumn(reading: Reading, cell: string): CellColumn | null {
  const [section = "", key = "", more] = cell.split(".");
  const sections: readonly string[] = [...SECTIONS, "open_questions"];
  const whole = key === "" && more === undefined && !cell.includes(".") && (section === "about" || section === "spec");
  if (!whole && (more !== undefined || !sections.includes(section) || !/^[a-z][a-z0-9_]*$/.test(key))) return null;
  let column = reading.columns.get(cell);
  if (column === undefined) {
    column = {};
    const { products } = reading;
    for (const [id, p] of products) {
      let statements: Fact[];
      if (section === "about" || section === "spec") {
        const sameAs = str(map(p.facts?.[section]).same_as);
        const target = sameAs === null ? undefined : products.get(sameAs)?.facts?.[section];
        const shown = sectionOf(p.facts?.[section], target, []);
        statements = shown.cells
          .filter((c) => whole || c.key === key)
          .flatMap((c) => c.statements.map((s) => (c.from === null ? s : { ...s, from: c.from })));
      } else statements = factsOf(map(p.facts?.[section])[key]);
      if (statements.length > 0) column[id] = statements;
    }
    reading.columns.set(cell, column);
  }
  return column;
}

/** The account, specification or engineering statements that hold the words, with their sentences
 *  (`model/search.ts`). Only each type's own statements are searched, so inherited text is found once. */
export function search(reading: Reading, needles: readonly Needle[], parts: readonly SearchPart[]): SearchResult {
  return searchStatements(
    [...reading.products.values()].map((p) => ({ id: p.id, facts: p.facts })),
    needles,
    parts,
  );
}

/** A product type's text for the deep search, lower-cased. A statement's `source` is left out: a page number is not
 *  worth finding. */
export function deepText(facts: YamlMap | null): string {
  if (facts === null) return "";
  const out: string[] = [];
  for (const [, cell] of cellsOf(facts)) {
    for (const s of cell) {
      if (s.value !== null) out.push(s.value);
      if (s.note !== undefined) out.push(s.note);
    }
  }
  const open = map(facts.open_questions);
  for (const c of maps(open.conflicts)) out.push(text(c.record), text(c.finding));
  for (const q of maps(open.questions)) out.push(text(q.question), text(q.answer));
  const sources = map(facts.sources);
  out.push(...strs(sources.documents), text(sources.documents_status));
  for (const picture of maps(facts.photos)) out.push(text(picture.note));
  for (const web of maps(sources.web)) out.push(text(web.title), text(web.publisher));
  return out
    .filter((x) => x !== "")
    .join("\n")
    .toLowerCase();
}

/** Every statement and note of every product type, lower-cased; made once per reading. */
export function deepTexts(reading: Reading): DeepText {
  if (reading.deep === null) {
    const out: DeepText = {};
    for (const [id, p] of reading.products) out[id] = deepText(p.facts);
    reading.deep = out;
  }
  return reading.deep;
}

/** The product types that carry an item, with the basis and the cells it is read from. */
export function carriers(reading: Reading, item: string): Carrier[] {
  const out: Carrier[] = [];
  for (const [id, p] of reading.products) {
    const use = maps(p.facts?.hardware).find((h) => h.item === item);
    if (use !== undefined) out.push({ id, basis: text(use.basis), from: strs(use.from) });
  }
  return out;
}

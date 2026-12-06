// SPDX-License-Identifier: MPL-2.0
// One reading of the catalog: its root files and each product folder's `facts.yaml` and `builds.yaml`, checked against
// the schema and each other, and the lists' rows. **An unreadable file is a problem, not a failure**: the rest is shown,
// and a product type with a broken `facts.yaml` is listed from its index entry.

import { int, maps, text } from "../../src/model/facts.ts";
import { TABLES } from "../../src/model/generated/schema.ts";
import { sourcesOf } from "../../src/model/sources.ts";
import type {
  CatalogIndex,
  CellColumn,
  Corrections,
  DeepText,
  Inventory,
  Problem,
  ProductRow,
  YamlMap,
} from "../../src/model/wire.ts";
import { check } from "../schema.ts";
import { type Say, between, checkHardware, checkPictures, checkVersions } from "./checks.ts";
import { inventoryOf, itemRow } from "./inventory.ts";
import type { ParseCache } from "./parse.ts";
import {
  type ProductEntry,
  addModels,
  addPhoneFields,
  pictureFiles,
  pictureOwner,
  picturesIn,
  productRow,
  setPicture,
} from "./rows.ts";
import type { Scan } from "./walk.ts";

/** A family id a page's name may carry (`family-<id>.md`). */
const SEGMENT_PAGE = /^[a-z0-9][a-z0-9-]*$/;

export interface Reading {
  index: CatalogIndex;
  products: ReadonlyMap<string, ProductEntry>;
  /** The same, by folder. */
  folders: ReadonlyMap<string, ProductEntry>;
  /** The walk it was made from. */
  seen: string;
  /** Made on first use: the fact cells' columns, by `section.key`, and the deep text. */
  columns: Map<string, CellColumn>;
  deep: DeepText | null;
}

/** The catalog's folder as the server was given it, and resolved. */
interface Root {
  root: string;
  rootPath: string;
}

/** Makes a reading, `id`, from a walk and its files as parsed. */
export function readingOf(at: Root, scan: Scan, docs: ParseCache, id: string, started: number): Reading {
  const problems: Problem[] = [];
  const say: Say = (level, kind, file, message, where) =>
    problems.push(where === undefined ? { level, kind, file, message } : { level, kind, file, at: where, message });
  if (!scan.root) say("error", "unreadable", ".", `the catalog's folder is not there: ${at.rootPath}`);
  const yaml = (rel: string): YamlMap | null => docs.doc(rel, scan, problems);
  const held = (doc: YamlMap | null, table: keyof typeof TABLES, file: string) => {
    if (doc === null) return;
    for (const f of check(doc, TABLES[table])) say("warning", "schema", file, f.message, f.at);
  };

  // the root's files
  const hardwareDoc = yaml("hardware.yaml");
  held(hardwareDoc, "hardware.yaml", "hardware.yaml");
  const inventory: Inventory =
    hardwareDoc === null ? { families: [], nodes: [], kinds: [], items: [] } : inventoryOf(hardwareDoc);
  // a family's page, where its generation's folder holds one
  for (const f of inventory.families) {
    const page = `${f.generation}/family-${f.id}.md`;
    f.page = SEGMENT_PAGE.test(f.id) && scan.pages.has(page) ? page : null;
  }
  const correctionsDoc = yaml("corrections.yaml");
  held(correctionsDoc, "corrections.yaml", "corrections.yaml");
  const corrections: Corrections = {};
  for (const [key, rows] of Object.entries(correctionsDoc ?? {}))
    if (Array.isArray(rows)) corrections[key] = maps(rows);
  const sourcesDoc = yaml("sources.yaml");
  held(sourcesDoc, "sources.yaml", "sources.yaml");
  const indexDoc = yaml("index.yaml");
  const indexed = new Map<string, YamlMap>();
  for (const entry of maps(indexDoc?.products)) {
    const folder = text(entry.folder);
    if (folder !== "") indexed.set(folder, entry);
  }

  // the product folders: in the index's order, then those the index does not list
  const folders = [
    ...[...indexed.keys()].filter((f) => scan.listings.has(f)),
    ...[...scan.listings.keys()].filter((f) => !indexed.has(f)),
  ];
  for (const folder of indexed.keys()) {
    if (!scan.listings.has(folder))
      say(
        "error",
        "between-files",
        "index.yaml",
        `lists the folder \`${folder}\`, which has no facts.yaml: add the file, or run \`cargo xtask catalog gen\``,
      );
  }

  const products = new Map<string, ProductEntry>();
  const rows: ProductRow[] = [];
  const rowOf = new Map<string, ProductRow>();
  const versions = new Set<number>();
  let factsRead = 0;
  let buildsRead = 0;
  for (const folder of folders) {
    const factsFile = `${folder}/facts.yaml`;
    const buildsFile = `${folder}/builds.yaml`;
    const facts = yaml(factsFile);
    const builds = yaml(buildsFile);
    held(facts, "facts.yaml", factsFile);
    held(builds, "builds.yaml", buildsFile);
    if (facts !== null) factsRead++;
    if (builds !== null) buildsRead++;
    for (const doc of [facts, builds]) {
      const v = int(doc?.schema);
      if (v !== null) versions.add(v);
    }
    const entry = indexed.get(folder) ?? null;
    if (entry === null && indexDoc !== null) {
      say(
        "warning",
        "stale-index",
        "index.yaml",
        `does not list the folder \`${folder}\`, so its conflicts, questions and unknown cells are missing: run \`cargo xtask catalog gen\``,
      );
    }
    const row = productRow({ folder, index: entry, facts, builds }, inventory);
    const id = row.id;
    const before = products.get(id);
    if (before !== undefined) {
      say(
        "error",
        "between-files",
        factsFile,
        `the designator \`${id}\` is also the folder \`${before.folder}\`'s, so this folder is not listed: give each product type one folder`,
      );
      continue;
    }
    const listing = scan.listings.get(folder) ?? { files: [], pictures: [], originals: [] };
    products.set(id, {
      id,
      folder,
      facts,
      builds,
      files: listing.files,
      pictures: picturesIn(listing.pictures, facts, scan),
      originals: listing.originals,
      photoOf: null,
      shown: pictureFiles(facts),
    });
    rows.push(row);
    rowOf.set(id, row);
    between(row, { folder, entry, facts, builds, inventory }, say);
  }
  const indexVersion = int(indexDoc?.schema);
  for (const doc of [hardwareDoc, correctionsDoc, sourcesDoc, indexDoc]) {
    const v = int(doc?.schema);
    if (v !== null) versions.add(v);
  }
  checkVersions(versions, say);

  // the pictures: the lead of the type's own list, or of the type its first entry names by `same_as`
  let photos = 0;
  for (const [id, p] of products) {
    const row = rowOf.get(id);
    if (row === undefined) continue;
    photos += p.shown.filter((f) => p.pictures.some((x) => x.file === f)).length;
    checkPictures(p, products, say);
    const shown = pictureOwner(p, products);
    p.photoOf = shown?.id ?? null;
    setPicture(row, p, shown);
  }
  addPhoneFields(rows, products);
  addModels(rows, products);
  checkHardware(rows, inventory, hardwareDoc !== null, say);

  const versionsKnown = [...versions];
  const index: CatalogIndex = {
    reading: id,
    format: 1,
    loaded_at: new Date().toISOString(),
    load_ms: 0,
    root: at.root,
    root_path: at.rootPath,
    schema_version: indexVersion ?? (versionsKnown.length === 1 ? (versionsKnown[0] ?? null) : null),
    products: rows,
    // made last: an item's row counts the product types that carry it
    items: inventory.items.map((item) => itemRow(item, rowOf)),
    inventory,
    corrections,
    sources: sourcesOf(sourcesDoc),
    problems,
    files: { facts: factsRead, builds: buildsRead, photos },
  };
  index.load_ms = Math.round(performance.now() - started);
  const byFolder = new Map([...products.values()].map((p) => [p.folder, p]));
  return { index, products, folders: byFolder, seen: scan.seen, columns: new Map(), deep: null };
}

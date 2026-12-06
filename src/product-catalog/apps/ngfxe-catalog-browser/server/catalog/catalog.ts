// SPDX-License-Identifier: MPL-2.0
// The catalog, read from its folder into memory; nothing is written. The pictures are in a folder of their own (the
// assets' `product-catalog/`), each at its record's `file`: `<generation>/<folder>/<name>`. A refresh walks the
// catalog's, the pictures' and the originals' folders and parses only what changed; an unchanged walk keeps the reading.

import { resolve } from "node:path";

import type { Needle, SearchPart, SearchResult } from "../../src/model/search.ts";
import type { Carrier, CellColumn, DeepText, PictureFile, ProductDetail } from "../../src/model/wire.ts";
import { ParseCache } from "./parse.ts";
import {
  type HeldOriginal,
  carriers,
  cellColumn,
  deepTexts,
  heldOriginal,
  productDetail,
  search,
  servedPicture,
} from "./queries.ts";
import { type Reading, readingOf } from "./reading.ts";
import { walk } from "./walk.ts";

export type { HeldOriginal, Reading };

export class Catalog {
  /** The folder as given, and resolved. */
  readonly root: string;
  readonly rootPath: string;
  /** The pictures' folder, resolved. */
  readonly picturesPath: string;
  /** The held originals' folder, resolved; null serves none. */
  readonly originalsPath: string | null;
  private readonly docs: ParseCache;
  /** When the catalog was made, in base 36: the first half of each reading's id. */
  private readonly boot = Date.now().toString(36);
  private reading: Reading | null = null;
  private count = 0;

  constructor(root: string, pictures: string, originals: string | null = null) {
    this.root = root;
    this.rootPath = resolve(root);
    this.picturesPath = resolve(pictures);
    this.originalsPath = originals === null ? null : resolve(originals);
    this.docs = new ParseCache(this.rootPath);
  }

  /** The current reading; [[refresh]] makes the first. */
  get current(): Reading {
    if (this.reading === null) throw new Error("the catalog has not been read: refresh() first");
    return this.reading;
  }

  /** Reads the catalog again: a new reading, or "unchanged" when the walk finds nothing changed. */
  async refresh(): Promise<Reading | "unchanged"> {
    const started = performance.now();
    const scan = await walk(this.rootPath, this.picturesPath, this.originalsPath);
    if (this.reading !== null && this.reading.seen === scan.seen) return "unchanged";
    await this.docs.update(scan);
    this.count++;
    const id = `${this.boot}-${this.count}`;
    this.reading = readingOf({ root: this.root, rootPath: this.rootPath }, scan, this.docs, id, started);
    return this.reading;
  }

  /** Whether a product type has the designator `id`. */
  has(id: string): boolean {
    return this.current.products.has(id);
  }

  /** A product type's whole detail, or null for an unknown designator. */
  product(id: string): ProductDetail | null {
    return productDetail(this.current, id, this.rootPath, this.originalsPath !== null);
  }

  /** The held original `name` of the type in `folder`, where the originals folder holds it. */
  heldOriginal(folder: string, name: string): HeldOriginal | null {
    return this.originalsPath === null ? null : heldOriginal(this.current, this.originalsPath, folder, name);
  }

  /** The display copy `file` where the type in `folder` records it and the pictures' folder holds it; else null. */
  picture(folder: string, file: string): PictureFile | null {
    return servedPicture(this.current, folder, file);
  }

  /** One fact cell (`section.key`) of every product type, or null for a name that is no cell. */
  cells(cell: string): CellColumn | null {
    return cellColumn(this.current, cell);
  }

  /** The statements that hold the words, with their sentences. */
  search(needles: readonly Needle[], parts: readonly SearchPart[]): SearchResult {
    return search(this.current, needles, parts);
  }

  /** Every statement and note of every product type, lower-cased. */
  deepText(): DeepText {
    return deepTexts(this.current);
  }

  /** The product types that carry an item, with the basis and the cells it is read from. */
  carriers(item: string): Carrier[] {
    return carriers(this.current, item);
  }
}

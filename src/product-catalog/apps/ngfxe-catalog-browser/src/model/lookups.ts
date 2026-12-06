// SPDX-License-Identifier: MPL-2.0
// What every page looks up in a reading's index, made once a reading.

import { strs } from "./facts.ts";
import { type Catalogue, hardwareCatalogue, productCatalogue } from "./fields.ts";
import type { CatalogIndex, Item, ItemRow, Kind, ProductRow, PublicSource } from "./wire.ts";

export interface Lookups {
  index: CatalogIndex;
  products: ProductRow[];
  items: ItemRow[];
  productById: Map<string, ProductRow>;
  itemById: Map<string, Item>;
  itemRowById: Map<string, ItemRow>;
  kindById: Map<string, Kind>;
  productCatalogue: Catalogue;
  hardwareCatalogue: Catalogue;
  /** Each designator and alias, upper-cased, to its designator. */
  designators: Map<string, string>;
  /** The sources (`sources.yaml`) by id. */
  sources: Map<string, PublicSource>;
}

/** The lookups of an index. Each row's words (`model/rowText.ts`) are made here, not on a list's first render. */
export function lookupsOf(index: CatalogIndex): Lookups {
  const designators = new Map<string, string>();
  for (const p of index.products) {
    designators.set(p.id.toUpperCase(), p.id);
    for (const alias of strs(p.cells.aliases)) {
      if (!designators.has(alias.toUpperCase())) designators.set(alias.toUpperCase(), p.id);
    }
  }
  const products = productCatalogue(index);
  const hardware = hardwareCatalogue(index);
  for (const row of index.products) products.text(row);
  for (const row of index.items) hardware.text(row);
  return {
    index,
    products: index.products,
    items: index.items,
    productById: new Map(index.products.map((p) => [p.id, p])),
    itemById: new Map(index.inventory.items.map((i) => [i.id, i])),
    itemRowById: new Map(index.items.map((i) => [i.id, i])),
    kindById: new Map(index.inventory.kinds.map((k) => [k.id, k])),
    productCatalogue: products,
    hardwareCatalogue: hardware,
    designators,
    sources: new Map(index.sources.sources.map((s) => [s.id, s])),
  };
}

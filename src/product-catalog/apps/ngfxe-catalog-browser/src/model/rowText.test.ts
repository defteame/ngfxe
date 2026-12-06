// SPDX-License-Identifier: MPL-2.0
// The rows' free-text words over the test catalog, pinned in `rowtext-cases.json` (`WRITE_CASES=1` writes it again),
// and over the repository's catalog where it is present.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import { readCases, writeCases } from "../../test/cases.ts";
import { realCatalog } from "../../test/real.ts";
import { FIXTURE, catalogOf } from "../../test/support.ts";
import { itemText, productText } from "./rowText.ts";
import type { CatalogIndex } from "./wire.ts";

const FILE = join(dirname(fileURLToPath(import.meta.url)), "rowtext-cases.json");

/** Each row's words by list and id. */
function texts(index: CatalogIndex): { products: Record<string, string>; items: Record<string, string> } {
  const items = new Map(index.inventory.items.map((i) => [i.id, i]));
  const kinds = new Map(index.inventory.kinds.map((k) => [k.id, k]));
  return {
    products: Object.fromEntries(index.products.map((r) => [r.id, productText(r, items)])),
    items: Object.fromEntries(index.items.map((r) => [r.id, itemText(r, kinds)])),
  };
}

const real = await realCatalog();

describe("a row's words", () => {
  it("are the pinned words of every row of the test catalog", async () => {
    const { index } = (await catalogOf(FIXTURE)).current;
    const made = texts(index);
    writeCases(FILE, made);
    expect(made).toEqual(readCases(FILE));
  });

  it.skipIf(real === null)("name every row of the repository's catalog, and each product type's folder", () => {
    const index = real?.current.index;
    if (index === undefined) return;
    const { products, items } = texts(index);
    expect(Object.keys(products)).toHaveLength(index.products.length);
    for (const r of index.products) {
      expect(products[r.id]?.startsWith(r.id.toLowerCase()), r.id).toBe(true);
      expect(products[r.id], r.id).toContain(r.folder);
    }
    for (const r of index.items) expect(items[r.id]?.startsWith(r.id.toLowerCase()), r.id).toBe(true);
  });
});

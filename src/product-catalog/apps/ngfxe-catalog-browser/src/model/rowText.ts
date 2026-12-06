// SPDX-License-Identifier: MPL-2.0
// The words free text is matched against, lower-cased, one per line: a product type's names and each part under every
// name the inventory gives it; an inventory item's names, description and kind.

import { strs } from "./facts.ts";
import type { FieldValue, Item, ItemRow, Kind, ProductRow } from "./wire.ts";

/** A cell's words: its string, or its list. */
const words = (v: FieldValue | undefined): string[] => (typeof v === "string" ? [v] : strs(v));

const joined = (list: readonly string[]): string =>
  list
    .filter((w) => w !== "")
    .join("\n")
    .toLowerCase();

/** A product type's words; `items` is the inventory by id. */
export function productText(row: ProductRow, items: ReadonlyMap<string, Item>): string {
  const cell = (key: string) => words(row.cells[key]);
  const list = [
    row.id,
    ...cell("aliases"),
    row.model,
    ...cell("names").flatMap((x) => [x, `nokia ${x}`]),
    row.folder,
    row.family ?? "",
    ...cell("nodes"),
    ...cell("main_asic"),
    ...cell("pmic"),
    ...cell("dsp"),
    ...cell("ui"),
    ...cell("line"),
  ];
  for (const id of cell("hardware")) {
    const item = items.get(id);
    list.push(id);
    if (item !== undefined) list.push(item.name, ...item.names, ...item.part_numbers);
  }
  return joined(list);
}

/** An inventory item's words; `kinds` is the inventory's kinds by id. */
export function itemText(row: ItemRow, kinds: ReadonlyMap<string, Kind>): string {
  const cell = (key: string) => words(row.cells[key]);
  return joined([
    row.id,
    row.name,
    ...cell("names"),
    ...cell("part_numbers"),
    ...cell("what"),
    ...cell("note"),
    kinds.get(row.kind)?.title ?? "",
  ]);
}

// SPDX-License-Identifier: MPL-2.0
// `hardware.yaml` as the page's inventory, and an inventory item's row.

import { isMap, maps, str, strs, text } from "../../src/model/facts.ts";
import type {
  Family,
  HwNode,
  Inventory,
  Item,
  ItemRow,
  Kind,
  Processor,
  ProductRow,
  Yaml,
  YamlMap,
} from "../../src/model/wire.ts";

function processorOf(v: Yaml | undefined): Processor | undefined {
  if (!isMap(v)) return undefined;
  return {
    isa: str(v.isa),
    program: text(v.program),
    interface: text(v.interface),
    needed_for: text(v.needed_for),
  };
}

/** `hardware.yaml` as the page's inventory. */
export function inventoryOf(doc: YamlMap): Inventory {
  const families: Family[] = maps(doc.families).map((f) => ({
    id: text(f.id),
    generation: text(f.generation),
    name: text(f.name),
    what: text(f.what),
    page: null,
  }));
  const nodes: HwNode[] = maps(doc.nodes).map((n) => {
    const node: HwNode = {
      id: text(n.id),
      role: text(n.role),
      name: text(n.name),
      what: text(n.what),
    };
    const processor = processorOf(n.processor);
    if (processor !== undefined) node.processor = processor;
    return node;
  });
  const kinds: Kind[] = maps(doc.kinds).map((k) => ({
    id: text(k.id),
    title: text(k.title),
  }));
  const items: Item[] = maps(doc.items).map((i) => {
    const item: Item = {
      id: text(i.id),
      kind: text(i.kind),
      name: text(i.name),
      names: strs(i.names),
      part_numbers: strs(i.part_numbers),
      what: text(i.what),
      evidence: text(i.evidence),
      source: text(i.source),
      products: strs(i.products),
    };
    const note = str(i.note);
    const processor = processorOf(i.processor);
    if (processor !== undefined) item.processor = processor;
    if (note !== null) item.note = note;
    return item;
  });
  return { families, nodes, kinds, items };
}

const unique = (values: string[]): string[] => [...new Set(values)];

/** An inventory item's row; `products` (the product types' rows) gives the generations and families it serves. */
export function itemRow(item: Item, products: ReadonlyMap<string, ProductRow>): ItemRow {
  const carriers = item.products.map((p) => products.get(p)).filter((r): r is ProductRow => r !== undefined);
  const named = (values: (string | null)[]) => unique(values.filter((x): x is string => x !== null && x !== ""));
  return {
    id: item.id,
    name: item.name,
    kind: item.kind,
    cells: {
      what: item.what,
      names: item.names,
      part_numbers: item.part_numbers,
      note: item.note ?? null,
      evidence: item.evidence,
      source: item.source,
      processor: item.processor !== undefined,
      processor_isa: item.processor?.isa ?? null,
      processor_program: item.processor?.program ?? null,
      product_count: item.products.length,
      products: item.products,
      generations: named(carriers.map((r) => r.generation)),
      families: named(carriers.map((r) => r.family)),
    },
  };
}

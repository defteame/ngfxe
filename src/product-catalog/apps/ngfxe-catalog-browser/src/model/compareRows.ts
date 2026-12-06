// SPDX-License-Identifier: MPL-2.0
// The compare's rows, a part at a time: each row's value in every column, whether the columns differ, and where a
// variant's value is inherited (`same_as`), the type it comes from. A column still being read has no value (null).
//
// A fact cell's row compares statements word for word, so it usually differs: two manuals rarely word a part alike.

import type { ShownSection } from "./account.ts";
import { formatPartialDate } from "./dates.ts";
import { rowOf, rowsOf, str, strs } from "./facts.ts";
import { type Catalogue, type FieldDef, SPEC_KEYS, factCells } from "./fields.ts";
import { FACTS, type Section } from "./generated/schema.ts";
import { valueText } from "./list.ts";
import { type Fact, type FieldValue, type Kind, type ProductRow, cellOf } from "./wire.ts";

/** The summary's fields that a product type's short readings and the compare's Hardware show, in order. */
export const READINGS = [
  "names",
  "aliases",
  "generation",
  "family",
  "nodes",
  "radio",
  "bands",
  "category",
  "ui",
  "year",
  "announced",
  "released",
  "first_build",
  "last_build",
  "main_asic",
  "pmic",
  "dsp",
  "census",
  "builds",
  "packages",
  "first_version",
  "last_version",
  "asic_ids",
  "decrypt",
  "documents",
  "readings",
  "photo",
  "conflicts",
  "questions",
  "hardware_count",
] as const;

/** A compared product type. */
export interface Column {
  /** Its row; undefined for a designator no product type has. */
  row: ProductRow | undefined;
  /** Its specification through `same_as`; null while being read. */
  spec: ShownSection | null;
  /** Its fact cells by id; null while being read. */
  cells: ReadonlyMap<string, readonly Fact[]> | null;
}

/** A row of the compare: its key, its title and description, a value a column, and whether they differ. */
export interface Line<V> {
  key: string;
  title: string;
  doc: string;
  values: V[];
  differs: boolean;
}

/** A column's value in the specification: its published statement (the first), whether it is known, whether another
 *  statement gives another value, and the type it is inherited from. */
export interface SpecValue {
  text: string;
  known: boolean;
  flagged: boolean;
  from: string | null;
}

const SPEC = rowsOf(FACTS, "spec");

const same = (texts: readonly string[]): boolean => texts.every((t) => t === texts[0]);

function specValue(statements: readonly Fact[], from: string | null): SpecValue {
  const first = statements[0]?.value ?? null;
  const values = new Set(statements.map((s) => s.value).filter((v) => v !== null));
  return { text: first ?? "", known: first !== null, flagged: values.size > 1, from };
}

/** The specification: the announcement and the release, then the spec cells; an optional cell (`req: may`) only where
 *  a column states it. */
export function specLines(columns: readonly Column[], catalogue: Catalogue): Line<SpecValue | null>[] {
  const dates = (["announced", "released"] as const).map((key): Line<SpecValue | null> => {
    const values = columns.map((c) => {
      const v = c.row === undefined ? null : str(cellOf(c.row, key));
      return { text: v === null ? "" : formatPartialDate(v), known: v !== null, flagged: false, from: null };
    });
    const def = catalogue.get(key);
    return { key, title: def?.title ?? key, doc: def?.doc ?? "", values, differs: !same(values.map((v) => v.text)) };
  });
  const cellOfSpec = (c: Column, key: string) => c.spec?.cells.find((x) => x.key === key);
  const stated = (key: string) => columns.some((c) => (cellOfSpec(c, key)?.statements.length ?? 0) > 0);
  const cells = SPEC_KEYS.filter((key) => rowOf(SPEC, key).req !== "may" || stated(key)).map(
    (key): Line<SpecValue | null> => {
      const values = columns.map((c) => {
        if (c.spec === null) return null;
        const cell = cellOfSpec(c, key);
        return specValue(cell?.statements ?? [], cell?.from ?? null);
      });
      const def = rowOf(SPEC, key);
      return { key, title: def.title, doc: def.doc, values, differs: !same(values.map((v) => v?.text ?? "")) };
    },
  );
  return [...dates, ...cells];
}

/** The short readings (`READINGS`) that any column holds, each with its field. */
export function readingLines(
  columns: readonly Column[],
  catalogue: Catalogue,
): (Line<FieldValue | undefined> & { def: FieldDef })[] {
  return READINGS.flatMap((id) => {
    const def = catalogue.get(id);
    if (def === undefined) return [];
    const values = columns.map((c) => (c.row === undefined ? undefined : cellOf(c.row, def.id)));
    const texts = values.map((v) => valueText(def, v));
    if (texts.every((t) => t === "")) return [];
    return [{ key: def.id, title: def.title, doc: def.doc, def, values, differs: !same(texts) }];
  });
}

/** The inventory items each column carries, kind by kind (a kind no column carries is no row); `partial`, the items
 *  not every column carries. */
export function kindLines(
  columns: readonly Column[],
  kinds: readonly Kind[],
): (Line<string[]> & { partial: string[] })[] {
  return kinds.flatMap((kind) => {
    const values = columns.map((c) => (c.row === undefined ? [] : strs(cellOf(c.row, `hw.${kind.id}`))));
    if (values.every((l) => l.length === 0)) return [];
    const all = [...new Set(values.flat())];
    return [
      {
        key: kind.id,
        title: kind.title,
        doc: "",
        values,
        differs: !same(values.map((l) => [...l].sort().join(","))),
        partial: all.filter((item) => !values.every((l) => l.includes(item))),
      },
    ];
  });
}

/** Every fact cell any column states, in the schema's order, with its section. */
export function cellLines(columns: readonly Column[]): (Line<readonly Fact[] | null> & { section: Section })[] {
  return factCells().flatMap((cell) => {
    const values = columns.map((c) => (c.cells === null ? null : (c.cells.get(cell.id) ?? [])));
    if (values.every((v) => v === null || v.length === 0)) return [];
    const texts = values.map((v) => (v ?? []).map((f) => f.value ?? "?").join("\n"));
    return [{ key: cell.id, title: cell.title, doc: cell.doc, section: cell.section, values, differs: !same(texts) }];
  });
}

/** How many of `lines` differ. */
export function differing(lines: readonly { differs: boolean }[]): { differ: number; of: number } {
  return { differ: lines.filter((l) => l.differs).length, of: lines.length };
}

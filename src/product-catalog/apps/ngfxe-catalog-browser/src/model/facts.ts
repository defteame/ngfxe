// SPDX-License-Identifier: MPL-2.0
// Typed readers for the catalog's YAML values, and the schema's tables (`generated/schema.ts`) read by key. A missing
// key, or a value of the wrong type in a file that `cargo xtask catalog check` would refuse, reads as empty rather than
// failing, so a page still shows what a broken file holds. A table's keys are its type's, so a key the schema does not
// have is a type error.

import { FACTS, SECTIONS, type FactsKey, type Section } from "./generated/schema.ts";
import type { Fact, Yaml, YamlMap } from "./wire.ts";

export const isMap = (v: Yaml | undefined): v is YamlMap => typeof v === "object" && v !== null && !Array.isArray(v);
/** The string, or null. */
export const str = (v: Yaml | undefined): string | null => (typeof v === "string" ? v : null);
/** The string, or the empty string. */
export const text = (v: Yaml | undefined): string => (typeof v === "string" ? v : "");
export const int = (v: Yaml | undefined): number | null => (typeof v === "number" ? v : null);
export const strs = (v: Yaml | undefined): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
export const maps = (v: Yaml | undefined): YamlMap[] => (Array.isArray(v) ? v.filter(isMap) : []);
export const map = (v: Yaml | undefined): YamlMap => (isMap(v) ? v : {});

// ---- the schema ----

/** A key of a schema table. */
export interface SchemaRow {
  readonly key: string;
  /** `own`: required unless the mapping names a `same_as` (a variant's `about` and `spec`). */
  readonly req: "must" | "null" | "may" | "own";
  readonly title: string;
  readonly doc: string;
  readonly ty: SchemaType;
}

/** What a key holds. `paragraph`: a fact whose value is a paragraph (`about`'s cells); `notable`: a list of short
 *  facts. */
export type SchemaType =
  | { readonly kind: "str" | "int" | "strs" | "facts" | "paragraph" | "notable" }
  | { readonly kind: "enum" | "enums"; readonly set: readonly string[] }
  | { readonly kind: "map" | "maps"; readonly fields: readonly SchemaRow[] };

type Rows = readonly SchemaRow[];

/** The rows of the mapping, or of each mapping of the list, a table's key `K` holds. */
type Inner<T extends Rows, K extends T[number]["key"]> = Extract<T[number], { readonly key: K }>["ty"] extends {
  readonly fields: infer F extends Rows;
}
  ? F
  : never;

/** A key of the mapping at a key of `facts.yaml` (`FactsMapKey<"spec">`: `same_as`, `form_factor`, …). */
export type FactsMapKey<K extends FactsKey> = Inner<typeof FACTS, K>[number]["key"];

/** The rows of the mapping a table's `key` holds: a section's keys, a record's. */
export function rowsOf<const T extends Rows, K extends T[number]["key"]>(table: T, key: K): Inner<T, K> {
  const ty = table.find((r) => r.key === key)?.ty;
  return (ty !== undefined && "fields" in ty ? ty.fields : []) as Inner<T, K>;
}

/** The row of `key` in a table whose type names its keys. */
export function rowOf<const T extends Rows>(table: T, key: T[number]["key"]): T[number] {
  const row = table.find((r) => r.key === key);
  if (row === undefined) throw new Error(`the schema's table has no key \`${key}\``);
  return row;
}

/** Whether a key holds a fact cell: a fact or a list of facts, a paragraph's among them, or the notable facts. */
export const isCell = (row: SchemaRow): boolean =>
  row.ty.kind === "facts" || row.ty.kind === "paragraph" || row.ty.kind === "notable";

/** The keys of a section of `facts.yaml`, in the schema's order. */
export const sectionRows = (section: Section): Rows => rowsOf(FACTS, section);

/** The fact cells of a section of `facts.yaml`, in the schema's order. */
export const cellRows = (section: Section): Rows => sectionRows(section).filter(isCell);

/** The keys of a section's fact cells, in the schema's order. */
export const cellKeys = <S extends Section>(section: S): FactsMapKey<S>[] =>
  cellRows(section).map((r) => r.key as FactsMapKey<S>);

/** A section of `facts.yaml`, or an empty mapping. */
export const sectionMap = (facts: YamlMap | null | undefined, section: Section): YamlMap => map(facts?.[section]);

// ---- the values ----

/** A value as text for a table cell; a list or mapping as JSON. */
export function scalarText(v: Yaml | undefined): string {
  if (v === null || v === undefined) return "";
  return typeof v === "object" ? JSON.stringify(v) : String(v);
}

/** A cell's statements as a list, from a fact or a list of facts; anything else gives none. */
export function factsOf(cell: Yaml | undefined): Fact[] {
  const one = (v: Yaml): Fact | null => {
    if (!isMap(v) || !Object.hasOwn(v, "evidence")) return null;
    const fact: Fact = { value: str(v.value), evidence: text(v.evidence) };
    const source = str(v.source);
    const note = str(v.note);
    if (source !== null) fact.source = source;
    if (note !== null) fact.note = note;
    return fact;
  };
  if (Array.isArray(cell)) return cell.map(one).filter((f): f is Fact => f !== null);
  const fact = cell === undefined ? null : one(cell);
  return fact === null ? [] : [fact];
}

/** Every fact cell of a product's `facts.yaml` with its statements, keyed `section.key`: the sections in schema
 *  order, then `open_questions.remarks`. */
export function cellsOf(facts: YamlMap): [string, Fact[]][] {
  const out: [string, Fact[]][] = [];
  for (const section of SECTIONS) {
    for (const [key, cell] of Object.entries(sectionMap(facts, section))) {
      const statements = factsOf(cell);
      if (statements.length > 0) out.push([`${section}.${key}`, statements]);
    }
  }
  const remarks = factsOf(map(facts.open_questions).remarks);
  if (remarks.length > 0) out.push(["open_questions.remarks", remarks]);
  return out;
}

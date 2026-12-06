// SPDX-License-Identifier: MPL-2.0
// The catalog as the server sends it, built from the catalog's files (`server/catalog/`) and kept in memory only. Its
// rows' fields are read by id through [[cellOf]].
//
// Three depths, so the first page is light:
// - the **index** (`GET /api/catalog`): a row per product type (its `facts.yaml` summary, what `cargo xtask catalog gen`
//   derived into `index.yaml`, and the browser's own readings), the hardware inventory, the corrections and the problems
//   found;
// - a **product** (`GET /api/products/<designator>`): its `facts.yaml` and `builds.yaml` as they are;
// - a **cell column** (`GET /api/cells/<section>.<key>`): one fact cell of every product type, for a table column or
//   a filter; and the **text** (`GET /api/text`): every statement and note, for the deep search.

/** A value of the catalog's YAML subset (`SCHEMA.md`, "The YAML"). */
export type Yaml = null | boolean | number | string | Yaml[] | YamlMap;
/** A mapping, its keys in the file's order. */
export interface YamlMap {
  [key: string]: Yaml;
}

/** A fact: one statement with its evidence (`SCHEMA.md`, "A fact"). */
export interface Fact {
  value: string | null;
  evidence: string;
  source?: string;
  note?: string;
  /** In a cell column: the type the statement is inherited from (its section's `same_as`). */
  from?: string;
}

/** What a field of a row holds. */
export type FieldValue = string | number | boolean | null | string[];

/** A type's lead picture on its row: the display copy (`<generation>/<folder>/<name>`), its version and size. */
export interface RowPicture {
  src: string;
  v: string;
  w: number | null;
  h: number | null;
}

/** A product type's row: what every page reads, and its other fields by id (`model/fields.ts`) in `cells`. */
export interface ProductRow {
  /** The type designator. */
  id: string;
  /** The model's name, else the designator. */
  model: string;
  generation: string | null;
  family: string | null;
  /** The folder from the catalog's root (`dct4/6610i-rm37`). */
  folder: string;
  /** The year to sort and filter by, and the date shown, each read as `year_basis` and `date_basis` say. */
  year: number | null;
  date: string | null;
  /** The lead picture it shows, its own or its model's; null where there is none. */
  picture: RowPicture | null;
  /** Its model's lead, which it folds under, and the model's types, the lead first. */
  fold: string;
  types: string[];
  /** The lead, where it is a variant of another type. */
  variantOf: string | null;
  /** The type its sections or pictures are read from by `same_as`. */
  sameAs: string | null;
  cells: Record<string, FieldValue>;
}

/** An inventory item's row. */
export interface ItemRow {
  id: string;
  name: string;
  /** Its kind's id (`rf`, `pmic`). */
  kind: string;
  cells: Record<string, FieldValue>;
}

/** A row of a list: a product type's or an inventory item's. */
export type Row = ProductRow | ItemRow;

/** Whether a row is a product type's. */
export const isProduct = (row: Row): row is ProductRow => "folder" in row;

/** A row's name as the lists show it: a product type's model, an inventory item's name. */
export const nameOf = (row: Row): string => (isProduct(row) ? row.model : row.name);

/** A row's field by its id (`model/fields.ts`): a member the row has, else its cell. */
export function cellOf(row: Row, key: string): FieldValue | undefined {
  if (key === "id" || key === "designator") return row.id;
  if (isProduct(row)) {
    switch (key) {
      case "model":
        return row.model;
      case "generation":
        return row.generation;
      case "family":
        return row.family;
      case "folder":
        return row.folder;
      case "year":
        return row.year;
      case "date":
        return row.date;
      case "types":
        return row.types;
      case "variant_of":
        return row.variantOf;
    }
  } else if (key === "name") return row.name;
  else if (key === "kind") return row.kind;
  return row.cells[key];
}

/** A problem found while reading the catalog. */
export interface Problem {
  /** `error`: a file is not shown, or shown in part. `warning`: it is shown but needs a fix; `cargo xtask catalog check`
   *  refuses most of these. */
  level: "error" | "warning";
  kind: "unreadable" | "schema" | "between-files" | "stale-index";
  /** The file, from the catalog's root. */
  file: string;
  /** The key's path in the file, where there is one. */
  at?: string;
  message: string;
}

export interface Family {
  id: string;
  generation: string;
  name: string;
  what: string;
  /** The family's page (`<generation>/family-<id>.md`), or null where the catalog has none. */
  page: string | null;
}

export interface Processor {
  isa: string | null;
  program: string;
  interface: string;
  needed_for: string;
}

export interface HwNode {
  id: string;
  role: string;
  name: string;
  what: string;
  processor?: Processor;
}

export interface Kind {
  id: string;
  title: string;
}

/** An item of the hardware inventory, as `hardware.yaml` holds it. */
export interface Item {
  id: string;
  kind: string;
  name: string;
  names: string[];
  part_numbers: string[];
  what: string;
  processor?: Processor;
  note?: string;
  evidence: string;
  source: string;
  products: string[];
}

/** A public source of `sources.yaml`: what a statement cites by its id (`census:dct4`, `doc:rh30`). */
export interface PublicSource {
  id: string;
  kind: string;
  title: string;
  publisher: string | null;
  url: string | null;
  archived: string | null;
  read: string | null;
  date: string | null;
  designators: string[];
  description: string | null;
}

/** `sources.yaml`: its source kinds and sources, in the file's order. */
export interface PublicSources {
  kinds: { kind: string; description: string }[];
  sources: PublicSource[];
}

/** `corrections.yaml`: its five lists, each row as the file has it. */
export type Corrections = Record<string, YamlMap[]>;

export interface Inventory {
  families: Family[];
  nodes: HwNode[];
  kinds: Kind[];
  items: Item[];
}

/** The index: everything the lists, the facets, the overview and the Problems page need. */
export interface CatalogIndex {
  /** The reading's id: the server's start in base 36 and the reading's number (`m3k1x2a0-2`). */
  reading: string;
  /** The shape of this index; it changes when the page must change with it. */
  format: 1;
  /** When this reading was made (ISO 8601). */
  loaded_at: string;
  /** How long the reading took, in milliseconds. */
  load_ms: number;
  /** The catalog's folder as the server was given it, and resolved. */
  root: string;
  root_path: string;
  /** The schema version `index.yaml` states (`schema: 7`), else the single version all files state; else null. */
  schema_version: number | null;
  /** A row per product type, in the index's order. */
  products: ProductRow[];
  /** A row per inventory item, in the inventory's order. */
  items: ItemRow[];
  inventory: Inventory;
  corrections: Corrections;
  /** `sources.yaml`: what the statements cite by id. */
  sources: PublicSources;
  problems: Problem[];
  /** Files read, by kind, for the overview. */
  files: { facts: number; builds: number; photos: number };
}

/** A display copy in the pictures' folder, and the version its address carries (`/photo/<file>?v=<v>`). */
export interface PictureFile {
  file: string;
  v: string;
  /** Its size in pixels, as its record gives it. */
  w: number | null;
  h: number | null;
}

/** A whole product type: its two files as they are, and what else the page needs. */
export interface ProductDetail {
  id: string;
  /** The folder from the catalog's root (`dct4/6610i-rm37`), and its path on disk. */
  folder: string;
  folder_path: string;
  /** `facts.yaml` as read, or null when it could not be. */
  facts: YamlMap | null;
  /** `builds.yaml` as read, or null when it could not be. */
  builds: YamlMap | null;
  /** The folder's own files by name. */
  files: string[];
  /** The pictures' folder's files for the type (`<generation>/<folder>/<name>`). */
  pictures: PictureFile[];
  /** The designator whose folder holds the pictures shown (its own, or `same_as`'s), or null. */
  photo_of: string | null;
  /** The names (`<name>-original.<ext>`) of this type's originals in the server's originals folder; null when it
   *  serves none (no `--originals`). */
  originals: string[] | null;
}

/** One fact cell of every product type that has it: the cell's statements. */
export type CellColumn = Record<string, Fact[]>;

/** Every statement and note of every product type, lower-cased, for the deep search: `text[designator]`. */
export type DeepText = Record<string, string>;

/** Who carries an inventory item, and by what: a product's `hardware` entry for it. */
export interface Carrier {
  id: string;
  basis: string;
  from: string[];
}

/** An event of `GET /api/events`: `hello` on connecting, `reload` after each new reading. */
export interface Reload {
  reading: string;
}

/** The server's state, for the page's corner and for scripts (`GET /api/status`). */
export interface Status {
  reading: string;
  loaded_at: string;
  load_ms: number;
  root: string;
  products: number;
  items: number;
  problems: number;
}

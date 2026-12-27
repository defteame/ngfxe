// SPDX-License-Identifier: MPL-2.0
// The fields of the two lists (product types and inventory items): what a column shows, a facet counts, the filter
// language names and a group is made by. One catalogue per list, built from the index, so a hardware kind or fact cell
// added to the catalog becomes a field with no change here.
//
// Every field names its `origin`, so the page never passes its own reading off as the catalog's.

import { cellKeys, cellRows, int, rowOf, rowsOf } from "./facts.ts";
import { itemText, productText } from "./rowText.ts";
import { plainDoc } from "./words.ts";
import {
  CATEGORIES,
  CENSUS,
  DECRYPT,
  DEPTH,
  DOCUMENTS,
  FACTS,
  FORM_FACTORS,
  GENERATIONS,
  HARDWARE,
  PICTURE_VIEWS,
  SECTIONS,
  TAGS,
  UNKNOWN_FAMILY,
  type Generation,
  type Section,
} from "./generated/schema.ts";
import { type CatalogIndex, type FieldValue, type Kind, type Row, cellOf, isProduct } from "./wire.ts";

export type FieldType =
  /** Free text: one string. */
  | "text"
  /** One of the values the data holds (a facet). */
  | "enum"
  /** Several strings (a facet over each). */
  | "list"
  /** Inventory items by id, shown by name (a facet over each). */
  | "items"
  /** Product types by designator. */
  | "products"
  | "number"
  | "bool"
  /** A partial date (`model/dates.ts`). */
  | "date";

/** Where a field's values come from: `summary` (the `facts.yaml` summary), `generator` (`index.yaml`, derived by
 *  `cargo xtask catalog gen`), `inventory` (`hardware.yaml`), `builds` (`builds.yaml`), `cell` (a fact cell, fetched on
 *  use) or `browser` (read by this app from the files' text, and labelled so in the column chooser). */
export type Origin = "summary" | "generator" | "inventory" | "builds" | "cell" | "browser";

export interface FieldDef {
  id: string;
  title: string;
  /** Its heading in the column chooser and the facet panel. */
  group: string;
  type: FieldType;
  origin: Origin;
  /** What it is, for a tooltip; empty where the schema has no description. */
  doc: string;
  /** What it holds, in plain words, under its title in the column chooser; none where the title says it all. */
  note?: string;
  /** Other names the filter language takes for it. */
  aliases?: string[];
  /** Offered in the facet panel: a list of values with counts, or a range. */
  facet?: "values" | "range";
  /** A fact cell, its column fetched on first use. */
  lazy?: boolean;
  /** Default column width, in pixels. */
  width?: number;
  mono?: boolean;
  /** A fixed order of its values, where alphabetical order does not fit. */
  order?: readonly string[];
  /** Its groups' order where it is not `order`; the facet keeps its count order. */
  groupOrder?: readonly string[];
  /** Labels for its values (an item's name for its id). */
  labels?: Readonly<Record<string, string>>;
  /** The label for an empty value where it is not "none" (`[U] unknown` for a specification cell). */
  none?: string;
  /** The unit shown after a number on a card (`92 g`). */
  unit?: string;
  /** The decimals a number is shown with (a display's inches: `2.0`). */
  decimals?: number;
}

export interface Catalogue {
  /** Which list it is. */
  list: "products" | "hardware";
  fields: FieldDef[];
  /** A field by its id or one of its aliases. */
  get(name: string): FieldDef | undefined;
  /** The columns a table shows until the user chooses. */
  defaultColumns: string[];
  /** The facets shown open by default, in order. */
  defaultFacets: string[];
  /** The names `has:` takes besides field ids, each with a description and test. */
  has: Map<string, { doc: string; test: (row: Row) => boolean }>;
  /** A row's words that free text is matched against (`model/rowText.ts`), made once a row. */
  text(row: Row): string;
}

/** The account's cells (`about`), in the schema's order. */
export const ACCOUNT_KEYS = cellKeys("about");

/** The specification's cells (`spec`), in the schema's order; `side_keys` alone is optional. */
export const SPEC_KEYS = cellKeys("spec");

/** The generations as the pages name them. */
const GENERATION_NAMES: Readonly<Record<Generation, string>> = { dct3: "DCT-3", dct4: "DCT-4", bb5: "BB5" };

const SUMMARY = rowsOf(FACTS, "summary");
const ABOUT = rowsOf(FACTS, "about");
const SPEC = rowsOf(FACTS, "spec");
const ITEMS = rowsOf(HARDWARE, "items");

/** A facet's label for an unwritten cell: the unknown's evidence tag. */
export const UNKNOWN = "[U] unknown";

/** A key as a title, for where the schema has none: `main_asic` → "Main asic". */
export function humanize(key: string): string {
  const words = key.replace(/[_.-]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** Whether a field's value is there: not null, not an empty list, not `false`, not zero. */
export function present(v: FieldValue | undefined): boolean {
  if (v === null || v === undefined || v === false || v === 0 || v === "") return false;
  return !(Array.isArray(v) && v.length === 0);
}

function finish(
  list: Catalogue["list"],
  fields: FieldDef[],
  defaultColumns: string[],
  defaultFacets: string[],
  has: Catalogue["has"],
  words: (row: Row) => string,
): Catalogue {
  const texts = new WeakMap<Row, string>();
  const byName = new Map<string, FieldDef>();
  // an id always wins over another field's alias
  for (const f of fields) for (const a of f.aliases ?? []) if (!byName.has(a)) byName.set(a, f);
  for (const f of fields) byName.set(f.id, f);
  return {
    list,
    fields,
    get: (name) => byName.get(name.toLowerCase()),
    defaultColumns: defaultColumns.filter((c) => byName.has(c)),
    defaultFacets: defaultFacets.filter((c) => byName.has(c)),
    has,
    text(row) {
      let t = texts.get(row);
      if (t === undefined) {
        t = words(row);
        texts.set(row, t);
      }
      return t;
    },
  };
}

/** The fact cells the schema lists, as `section.key` with title and description. */
export function factCells(): { id: string; section: Section; key: string; title: string; doc: string }[] {
  return SECTIONS.flatMap((section) =>
    cellRows(section).map((r) => ({ id: `${section}.${r.key}`, section, key: r.key, title: r.title, doc: r.doc })),
  );
}

/** A fact cell's note in the column chooser: the first clause of the schema's description, shortened to before its
 *  colon when long. None where that clause is an example, a pattern or refers to another cell. */
export function cellNote(doc: string): string | undefined {
  let first = doc.replace(/^words\b:?\s*/, "").split(/; | — /)[0] ?? "";
  if (first === "" || /^`?\d|[<[]|same_as|the same/.test(first)) return undefined;
  if (first.length > 80 && first.includes(": ")) first = first.slice(0, first.indexOf(": "));
  return plainDoc(first);
}

/** The title of a section of `facts.yaml` ("Memory and media"). */
export const sectionTitle = (section: Section): string => rowOf(FACTS, section).title;

/** The field id of a hardware kind's items on a product row. */
export function kindField(kind: string): string {
  return `hw.${kind}`;
}

/** The catalogue of the product types' list. */
export function productCatalogue(index: Pick<CatalogIndex, "inventory">): Catalogue {
  const sum = (key: (typeof SUMMARY)[number]["key"]) => rowOf(SUMMARY, key).title;
  const sumDoc = (key: (typeof SUMMARY)[number]["key"]) => rowOf(SUMMARY, key).doc;
  const itemNames: Record<string, string> = {};
  for (const i of index.inventory.items) itemNames[i.id] = i.name;
  const kindTitles: Record<string, string> = {};
  for (const k of index.inventory.kinds) kindTitles[k.id] = k.title;
  const familyNames: Record<string, string> = {};
  for (const f of index.inventory.families) familyNames[f.id] = f.name;

  const f: FieldDef[] = [
    // identity
    {
      id: "designator",
      title: sum("designator"),
      group: "Identity",
      type: "text",
      origin: "summary",
      doc: sumDoc("designator"),
      note: "Nokia's code for the product type (RM-417)", // not-a-model-name: an example
      aliases: ["type", "id"],
      width: 124,
      mono: true,
    },
    {
      id: "model",
      title: sum("model"),
      group: "Identity",
      type: "text",
      origin: "summary",
      doc: sumDoc("model"),
      width: 150,
    },
    {
      id: "names",
      title: sum("names"),
      group: "Identity",
      type: "list",
      origin: "summary",
      doc: sumDoc("names"),
      note: "Every name it was sold under",
      aliases: ["name"],
      width: 190,
    },
    {
      id: "aliases",
      title: sum("aliases"),
      group: "Identity",
      type: "list",
      origin: "summary",
      doc: sumDoc("aliases"),
      note: "Other spellings of the type designator",
      aliases: ["alias"],
      width: 130,
      mono: true,
    },
    {
      id: "folder",
      title: "Folder",
      group: "Identity",
      type: "text",
      origin: "summary",
      doc: "the product type's folder in the catalog",
      note: "Its folder in the catalog",
      width: 200,
      mono: true,
    },
    // classification
    {
      id: "generation",
      title: sum("generation"),
      group: "Classification",
      type: "enum",
      origin: "summary",
      doc: sumDoc("generation"),
      note: "DCT-3, DCT-4 or BB5",
      aliases: ["gen"],
      facet: "values",
      width: 96,
      order: GENERATIONS,
      labels: GENERATION_NAMES,
    },
    {
      id: "family",
      title: sum("family"),
      group: "Classification",
      type: "enum",
      origin: "summary",
      doc: sumDoc("family"),
      note: "The family of its main ASIC",
      facet: "values",
      width: 88,
      groupOrder: [...index.inventory.families.map((x) => x.id), UNKNOWN_FAMILY],
      labels: familyNames,
    },
    {
      id: "nodes",
      title: sum("nodes"),
      group: "Classification",
      type: "list",
      origin: "summary",
      doc: sumDoc("nodes"),
      note: "Its processor nodes, the cellular one first",
      aliases: ["node"],
      facet: "values",
      width: 120,
    },
    {
      id: "arrangement",
      title: "Node arrangement",
      group: "Classification",
      type: "enum",
      origin: "browser",
      doc: "the nodes of the board together, the cellular node first (`rap + omap1`): the summary's `nodes`, joined",
      note: "Its processor nodes together (rap + omap1)",
      facet: "values",
      width: 130,
    },
    {
      id: "radio",
      title: sum("radio"),
      group: "Classification",
      type: "list",
      origin: "summary",
      doc: sumDoc("radio"),
      note: "Its radio systems (GSM, WCDMA, …)",
      facet: "values",
      width: 110,
      labels: { gsm: "GSM", wcdma: "WCDMA", cdma: "CDMA", tdma: "TDMA", amps: "AMPS" },
    },
    {
      id: "bands",
      title: "Bands",
      group: "Classification",
      type: "list",
      origin: "browser",
      doc: "the bands the Radio cell's statements name — a system's name followed by band numbers (`GSM 900 / 1800`) — read by this app from the catalog's words; the statements themselves are on the product's page",
      note: "The bands its radio statements name (GSM 900 / 1800)",
      aliases: ["band"],
      facet: "values",
      width: 220,
    },
    {
      id: "category",
      title: sum("category"),
      group: "Classification",
      type: "enum",
      origin: "summary",
      doc: sumDoc("category"),
      note: "Phone, car phone or terminal",
      facet: "values",
      width: 96,
      order: CATEGORIES,
    },
    {
      id: "ui",
      title: sum("ui"),
      group: "Classification",
      type: "enum",
      origin: "summary",
      doc: sumDoc("ui"),
      note: "Its UI platform and edition (S40 1st, …)",
      facet: "values",
      width: 120,
    },
    // dates
    {
      id: "announced",
      title: sum("announced"),
      group: "Dates",
      type: "date",
      origin: "summary",
      doc: sumDoc("announced"),
      note: "When Nokia announced it, as precisely as known",
      facet: "range",
      width: 104,
    },
    {
      id: "released",
      title: sum("released"),
      group: "Dates",
      type: "date",
      origin: "summary",
      doc: sumDoc("released"),
      note: "When it first went on sale",
      facet: "range",
      width: 104,
    },
    {
      id: "announced_year",
      title: "Announced (year)",
      group: "Dates",
      type: "number",
      origin: "browser",
      doc: "the year of the announce date",
      width: 96,
    },
    {
      id: "announced_quarter",
      title: "Announced (quarter)",
      group: "Dates",
      type: "enum",
      origin: "browser",
      doc: "the quarter of the announce date; none where the date is a year alone",
      width: 104,
    },
    {
      id: "released_year",
      title: "Released (year)",
      group: "Dates",
      type: "number",
      origin: "browser",
      doc: "the year of the release date",
      width: 96,
    },
    {
      id: "released_quarter",
      title: "Released (quarter)",
      group: "Dates",
      type: "enum",
      origin: "browser",
      doc: "the quarter of the release date; none where the date is a year alone",
      width: 104,
    },
    {
      id: "date",
      title: "Date",
      group: "Dates",
      type: "date",
      origin: "browser",
      doc: "the release date, as precisely as its source says; where there is none, the announce date, else the first build's date — `Date from` says which (the cards and the rows show it with that word)",
      note: "The release date, else the announce date, else the first build's",
      facet: "range",
      width: 132,
    },
    {
      id: "date_basis",
      title: "Date from",
      group: "Dates",
      type: "enum",
      origin: "browser",
      doc: "what the Date is: the release, the announcement, or the first build the census read",
      note: "Which date the Date column shows",
      facet: "values",
      width: 96,
      order: ["released", "announced", "first build"],
    },
    {
      id: "first_build",
      title: "First build",
      group: "Dates",
      type: "date",
      origin: "builds",
      doc: "the earliest date a build the census read prints (`builds.yaml`)",
      note: "The date of the earliest build read",
      facet: "range",
      width: 104,
    },
    {
      id: "last_build",
      title: "Last build",
      group: "Dates",
      type: "date",
      origin: "builds",
      doc: "the latest date a build the census read prints (`builds.yaml`)",
      note: "The date of the latest build read",
      width: 104,
    },
    {
      id: "year",
      title: "Year",
      group: "Dates",
      type: "number",
      origin: "browser",
      doc: "one year to sort and filter by: of the release date, else of the announce date, else of the earliest build, else the earliest year the Dates cell names — `Year from` says which",
      note: "The release year, else the announce year, else the first build's",
      facet: "range",
      width: 64,
    },
    {
      id: "year_basis",
      title: "Year from",
      group: "Dates",
      type: "enum",
      origin: "browser",
      doc: "what the Year column is read from",
      note: "Which date the Year column comes from",
      width: 96,
      order: ["released", "announced", "first build", "documents"],
    },
    // the specification as sold: summary keys derived from `spec`, and this app's readings of its cells
    {
      id: "form_factor",
      title: sum("form_factor"),
      group: "Specification",
      type: "enum",
      origin: "summary",
      doc: sumDoc("form_factor"),
      note: "Bar, fold, slide, swivel and others",
      aliases: ["form"],
      facet: "values",
      width: 92,
      order: FORM_FACTORS,
      none: UNKNOWN,
    },
    {
      id: "line",
      title: sum("line"),
      group: "Specification",
      type: "enum",
      origin: "summary",
      doc: sumDoc("line"),
      note: "Nokia's line (XpressMusic, Nseries)",
      facet: "values",
      width: 120,
      none: UNKNOWN,
    },
    {
      id: "weight_g",
      title: sum("weight_g"),
      group: "Specification",
      type: "number",
      origin: "summary",
      doc: sumDoc("weight_g"),
      aliases: ["weight"],
      facet: "range",
      width: 84,
      unit: "g",
    },
    {
      id: "size_mm",
      title: sum("size_mm"),
      group: "Specification",
      type: "text",
      origin: "summary",
      doc: sumDoc("size_mm"),
      note: "Height, width and depth",
      aliases: ["size"],
      width: 120,
      unit: "mm",
    },
    {
      id: "volume_cc",
      title: sum("volume_cc"),
      group: "Specification",
      type: "number",
      origin: "summary",
      doc: sumDoc("volume_cc"),
      aliases: ["volume"],
      facet: "range",
      width: 84,
      unit: "cc",
    },
    {
      id: "display_in",
      title: sum("display_in"),
      group: "Specification",
      type: "number",
      origin: "summary",
      doc: sumDoc("display_in"),
      note: "The display's diagonal",
      aliases: ["inches"],
      facet: "range",
      width: 84,
      unit: "in",
      decimals: 1,
    },
    {
      id: "battery_mah",
      title: sum("battery_mah"),
      group: "Specification",
      type: "number",
      origin: "summary",
      doc: sumDoc("battery_mah"),
      note: "The battery's capacity",
      aliases: ["mah"],
      facet: "range",
      width: 96,
      unit: "mAh",
    },
    {
      id: "market",
      title: "Market",
      group: "Specification",
      type: "enum",
      origin: "cell",
      doc: "the first statement of the cell `spec.market` (a variant's own, else its model's through `same_as`): who it was for, and where it was sold first",
      note: "Who it was for, and where it was sold first",
      facet: "values",
      width: 220,
      none: UNKNOWN,
    },
    {
      id: "price",
      title: "Price",
      group: "Specification",
      type: "text",
      origin: "cell",
      doc: "the first statement of the cell `spec.price` (through `same_as`): a currency, an amount and what kind of price",
      note: "A currency, an amount and the kind of price",
      width: 200,
    },
    {
      id: "spec_known",
      title: "Specification known",
      group: "Specification",
      type: "list",
      origin: "browser",
      doc: "the cells of `spec` that hold a known statement (a variant's own and its model's through `same_as`): tick a cell for the phones where it is written, exclude it for those where it is still `[U]`",
      note: "The specification's cells that are known",
      facet: "values",
      width: 260,
      order: SPEC_KEYS,
      labels: Object.fromEntries(SPEC_KEYS.map((k) => [k, rowOf(SPEC, k).title])),
      none: "[U] none known",
    },
    {
      id: "spec_count",
      title: "Specification cells known",
      group: "Specification",
      type: "number",
      origin: "browser",
      doc: `how many of the specification's ${SPEC_KEYS.length} cells hold a known statement (through \`same_as\`)`,
      note: "How many of the specification's cells are known",
      facet: "range",
      width: 84,
    },
    {
      id: "predecessor",
      title: "Predecessor",
      group: "Specification",
      type: "products",
      origin: "browser",
      doc: "the product types the first statement of `spec.predecessor` names by designator (`the 5700 XpressMusic (RM-230)`), read by this app: what the timeline's lineage draws", // not-a-model-name: an example
      note: "The phones this one followed, as its specification names them",
      aliases: ["predecessors"],
      width: 130,
      mono: true,
    },
    {
      id: "successor",
      title: "Successor",
      group: "Specification",
      type: "products",
      origin: "browser",
      doc: "the product types the first statement of `spec.successor` names by designator, read by this app",
      note: "The phones that followed it, as its specification names them",
      aliases: ["successors"],
      width: 130,
      mono: true,
    },
    // the account and the pictures
    {
      id: "account",
      title: "Account written",
      group: "Account and pictures",
      type: "list",
      origin: "browser",
      doc: "the paragraphs of `about` that hold a known statement (through `same_as`), and the notable facts where there is one: tick a paragraph for the phones where it is written",
      note: "The account's paragraphs that are written",
      facet: "values",
      width: 260,
      order: ACCOUNT_KEYS,
      labels: Object.fromEntries(ACCOUNT_KEYS.map((k) => [k, rowOf(ABOUT, k).title])),
      none: "[U] not written",
    },
    {
      id: "notable_count",
      title: "Notable facts",
      group: "Account and pictures",
      type: "number",
      origin: "browser",
      doc: "how many notable facts `about.notable` lists (through `same_as`)",
      note: "How many notable facts the account lists",
      aliases: ["notable"],
      facet: "range",
      width: 76,
    },
    {
      id: "photos",
      title: sum("photos"),
      group: "Account and pictures",
      type: "number",
      origin: "summary",
      doc: sumDoc("photos"),
      note: "How many pictures it shows, its model's included",
      aliases: ["pictures"],
      facet: "range",
      width: 76,
    },
    {
      id: "picture_views",
      title: "Pictures show",
      group: "Account and pictures",
      type: "list",
      origin: "browser",
      doc: "the views its pictures show — its own and, through `same_as`, its model's (`photos[].view`): tick `back` for the phones with a picture of the back",
      note: "The views its pictures show (front, back, …)",
      aliases: ["view", "views"],
      facet: "values",
      width: 200,
      order: PICTURE_VIEWS,
      none: "no picture",
    },
    {
      id: "colours",
      title: "Colours pictured",
      group: "Account and pictures",
      type: "list",
      origin: "browser",
      doc: "the colours its pictures' records name (`photos[].colour`), its own and its model's; the specification's own words are the cell `spec.colours`",
      note: "The colours its pictures show",
      aliases: ["colour", "color", "colors"],
      facet: "values",
      width: 200,
    },
    // the model: its product types folded into one
    {
      id: "types",
      title: "Types of its model",
      group: "Model",
      type: "products",
      origin: "browser",
      doc: "the product types folded with it into one model in the lists: those sold under its model's name, and those that show its account, specification or pictures (`same_as`), the model's own folder first",
      note: "The product types listed together under its model",
      width: 200,
      mono: true,
    },
    {
      id: "model_types",
      title: "Types of the model (count)",
      group: "Model",
      type: "number",
      origin: "browser",
      doc: "how many product types its model has",
      facet: "range",
      width: 76,
    },
    {
      id: "variant_of",
      title: "Folded under",
      group: "Model",
      type: "text",
      origin: "browser",
      doc: "the product type its model is listed under, where that is not this type itself: the model's own folder (the type the others' `same_as` names), else the one with pictures of its own, else the first by designator",
      note: "The product type its model is listed under",
      width: 100,
      mono: true,
    },
    // silicon
    {
      id: "main_asic",
      title: sum("main_asic"),
      group: "Silicon",
      type: "list",
      origin: "summary",
      doc: sumDoc("main_asic"),
      note: "Its main ASIC's dies; several where the documents differ",
      aliases: ["asic", "die"],
      facet: "values",
      width: 190,
    },
    {
      id: "pmic",
      title: sum("pmic"),
      group: "Silicon",
      type: "list",
      origin: "summary",
      doc: sumDoc("pmic"),
      note: "Its energy-management ASICs",
      facet: "values",
      width: 150,
    },
    {
      id: "dsp",
      title: sum("dsp"),
      group: "Silicon",
      type: "enum",
      origin: "summary",
      doc: sumDoc("dsp"),
      note: "Its DSP arrangement and MCU-DSP interface",
      facet: "values",
      width: 220,
    },
    // hardware
    {
      id: "hardware",
      title: "Hardware items",
      group: "Hardware",
      type: "items",
      origin: "summary",
      doc: "every inventory item the product type carries (its `hardware` list)",
      note: "Every inventory item it carries",
      aliases: ["hw", "item", "items"],
      facet: "values",
      width: 320,
      labels: itemNames,
    },
    {
      id: "hardware_count",
      title: "Items",
      group: "Hardware",
      type: "number",
      origin: "browser",
      doc: "how many inventory items it carries",
      note: "How many inventory items it carries",
      width: 64,
    },
    {
      id: "kinds",
      title: "Carries a kind of",
      group: "Hardware",
      type: "list",
      origin: "browser",
      doc: "the kinds of inventory item it carries at least one of: tick a kind for the product types that have it, exclude it for those that have not",
      note: "The kinds of inventory item it carries",
      aliases: ["kind"],
      facet: "values",
      width: 200,
      labels: kindTitles,
    },
  ];
  // a field per kind of hardware: the items of that kind
  const taken = new Set<string>();
  for (const x of f) {
    taken.add(x.id);
    for (const a of x.aliases ?? []) taken.add(a);
  }
  const reserved = new Set(["pmic", "dsp", "has", "no", "text", "any", "builds", "photo", "firmware", "year"]);
  const kindAliases: Record<string, string[]> = {
    fm: ["tuner"],
    bluetooth: ["bt"],
    memory: ["mem", "memories"],
    rf: ["radio_chip"],
  };
  for (const k of index.inventory.kinds) {
    const aliases = [k.id, ...(kindAliases[k.id] ?? [])].filter((a) => !taken.has(a) && !reserved.has(a));
    for (const a of aliases) taken.add(a);
    f.push({
      id: kindField(k.id),
      title: k.title,
      group: "Hardware by kind",
      type: "items",
      origin: "summary",
      doc: `the inventory items of the kind \`${k.id}\` it carries`,
      aliases,
      facet: "values",
      width: 180,
      labels: itemNames,
    });
  }
  f.push(
    // firmware
    {
      id: "census",
      title: sum("census"),
      group: "Firmware",
      type: "enum",
      origin: "summary",
      doc: sumDoc("census"),
      note: "What the firmware census holds for it",
      facet: "values",
      width: 86,
      order: CENSUS,
    },
    {
      id: "firmware",
      title: "Firmware read",
      group: "Firmware",
      type: "bool",
      origin: "browser",
      doc: "the census read at least one build of it (`summary.builds` above zero)",
      note: "At least one of its builds was read",
      aliases: ["fw"],
      facet: "values",
      width: 96,
    },
    {
      id: "builds",
      title: sum("builds"),
      group: "Firmware",
      type: "number",
      origin: "summary",
      doc: sumDoc("builds"),
      note: "How many of its builds were read",
      facet: "range",
      width: 64,
    },
    {
      id: "packages",
      title: sum("packages"),
      group: "Firmware",
      type: "number",
      origin: "summary",
      doc: sumDoc("packages"),
      note: "Its firmware packages in the library",
      facet: "range",
      width: 84,
    },
    {
      id: "mcu_sw_versions",
      title: sum("mcu_sw_versions"),
      group: "Firmware",
      type: "number",
      origin: "summary",
      doc: sumDoc("mcu_sw_versions"),
      note: "How many MCU software versions were read",
      width: 84,
    },
    {
      id: "first_version",
      title: sum("first_version"),
      group: "Firmware",
      type: "text",
      origin: "summary",
      doc: sumDoc("first_version"),
      note: "The lowest version read",
      width: 96,
      mono: true,
    },
    {
      id: "last_version",
      title: sum("last_version"),
      group: "Firmware",
      type: "text",
      origin: "summary",
      doc: sumDoc("last_version"),
      note: "The highest version read",
      width: 96,
      mono: true,
    },
    {
      id: "depth",
      title: sum("depth"),
      group: "Firmware",
      type: "enum",
      origin: "summary",
      doc: sumDoc("depth"),
      note: "How much of its firmware was read: full, sampled or listed",
      facet: "values",
      width: 86,
      order: DEPTH,
    },
    {
      id: "decrypt",
      title: "Decryption outcomes",
      group: "Firmware",
      type: "list",
      origin: "builds",
      doc: "the outcomes among its builds' software images: plain, supported, partial, refused, not-attempted",
      note: "How its builds' images decrypted",
      facet: "values",
      width: 140,
      order: DECRYPT,
    },
    {
      id: "asic_ids",
      title: "ASIC ids",
      group: "Firmware",
      type: "list",
      origin: "builds",
      doc: "every ASIC id the containers of its builds accept",
      note: "The ASIC ids its builds accept",
      aliases: ["asic_id"],
      facet: "values",
      width: 120,
      mono: true,
    },
    {
      id: "flash_ids",
      title: "Flash ids",
      group: "Firmware",
      type: "list",
      origin: "builds",
      doc: "every JEDEC manufacturer:device pair the flash drivers of its builds list",
      note: "The flash chips its builds' drivers know",
      aliases: ["flash_id"],
      width: 200,
      mono: true,
    },
    // documents and photo
    {
      id: "documents",
      title: sum("documents"),
      group: "Documents and photo",
      type: "enum",
      origin: "summary",
      doc: sumDoc("documents"),
      note: "How fully its service documents were read",
      aliases: ["docs"],
      facet: "values",
      width: 92,
      order: DOCUMENTS,
    },
    {
      id: "readings",
      title: "Readings",
      group: "Documents and photo",
      type: "list",
      origin: "summary",
      doc: "the readings of the documents and the census whose cells the file holds (`sources.readings`)",
      note: "The readings its facts come from",
      aliases: ["reading"],
      facet: "values",
      width: 110,
    },
    {
      id: "photo",
      title: "Photo",
      group: "Documents and photo",
      type: "enum",
      origin: "browser",
      doc: "`own`: a picture in its folder; `shared`: it shows a related type's picture (`same_as`); `none`",
      note: "Its own picture, a related type's, or none",
      facet: "values",
      width: 76,
      order: ["own", "shared", "none"],
    },
    {
      id: "photo_of",
      title: "Photo of",
      group: "Documents and photo",
      type: "text",
      origin: "browser",
      doc: "the product type whose picture is shown",
      note: "The product type whose picture it shows",
      width: 96,
      mono: true,
    },
    {
      id: "photo_kind",
      title: "Photo kind",
      group: "Documents and photo",
      type: "enum",
      origin: "summary",
      doc: "where the lead picture comes from (`photos[0].kind`)",
      note: "Where its lead picture comes from",
      facet: "values",
      width: 170,
    },
    {
      id: "photo_view",
      title: "Photo view",
      group: "Documents and photo",
      type: "enum",
      origin: "summary",
      doc: "what the lead picture shows (`photos[0].view`)",
      note: "What its lead picture shows",
      width: 130,
    },
    // open questions
    {
      id: "conflicts",
      title: "Conflicts",
      group: "Questions and conflicts",
      type: "number",
      origin: "browser",
      doc: "conflicts of all three kinds together",
      note: "Conflicts of every kind",
      facet: "range",
      width: 76,
    },
    {
      id: "conflicts_with_the_record",
      title: "Conflicts with the record",
      group: "Questions and conflicts",
      type: "number",
      origin: "generator",
      doc: "the documents against the research record: the catalog's corrections to the record",
      note: "Where the documents correct the research record",
      width: 84,
    },
    {
      id: "conflicts_with_the_firmware",
      title: "Conflicts with the firmware",
      group: "Questions and conflicts",
      type: "number",
      origin: "generator",
      doc: "the images against the record or the documents",
      note: "Where the images disagree with the record or the documents",
      width: 84,
    },
    {
      id: "conflicts_in_the_documents",
      title: "Conflicts in the documents",
      group: "Questions and conflicts",
      type: "number",
      origin: "generator",
      doc: "Nokia's documents against each other",
      note: "Where Nokia's documents disagree",
      width: 84,
    },
    {
      id: "questions",
      title: "Open questions",
      group: "Questions and conflicts",
      type: "number",
      origin: "generator",
      doc: "questions not yet answered",
      facet: "range",
      width: 76,
    },
    {
      id: "unknown_cells",
      title: "Unknown cells",
      group: "Questions and conflicts",
      type: "list",
      origin: "generator",
      doc: "the cells that hold nothing but unknowns",
      note: "The cells that hold only unknowns",
      aliases: ["unknown"],
      facet: "values",
      width: 240,
      mono: true,
    },
    {
      id: "unknown_count",
      title: "Unknown cells (count)",
      group: "Questions and conflicts",
      type: "number",
      origin: "browser",
      doc: "how many cells hold nothing but unknowns",
      note: "How many cells hold only unknowns",
      width: 76,
    },
    {
      id: "statements",
      title: "Statements",
      group: "Questions and conflicts",
      type: "number",
      origin: "browser",
      doc: "how many statements its fact cells hold",
      note: "How many statements its facts hold",
      width: 84,
    },
    {
      id: "evidence",
      title: "Evidence tags",
      group: "Questions and conflicts",
      type: "list",
      origin: "browser",
      doc: "the evidence tags its statements carry",
      note: "The evidence tags its statements carry",
      facet: "values",
      width: 180,
      mono: true,
      order: TAGS,
    },
    // similarity to a reference product type (set from a product's page)
    {
      id: "shared",
      title: "Shared items",
      group: "Against the reference",
      type: "number",
      origin: "browser",
      doc: "how many inventory items it has in common with the reference product type",
      note: "Items in common with the reference product type",
      width: 84,
    },
    {
      id: "similarity",
      title: "Similarity %",
      group: "Against the reference",
      type: "number",
      origin: "browser",
      doc: "the items in common as a share of the items either carries (Jaccard), in per cent",
      note: "Items in common, as a share of all the items of both",
      width: 84,
    },
  );
  // the whole account and specification, for the filter language (`about~music`) and the Sentences view
  for (const [section, words, note] of [
    [
      "about",
      "the account: every paragraph, the variant's own and the notable facts",
      "Every paragraph of the account, and the notable facts",
    ],
    ["spec", "the specification: every cell", "Every cell of the specification"],
  ] as const) {
    f.push({
      id: section,
      title: `${sectionTitle(section)} (every cell)`,
      group: `Cells: ${sectionTitle(section)}`,
      type: "text",
      origin: "cell",
      doc: `the statements of ${words} — a variant's own and its model's through \`same_as\`: \`${section}~word\``,
      note,
      lazy: true,
      width: 320,
    });
  }
  // every fact cell, as a lazy column
  for (const c of factCells()) {
    const note = cellNote(c.doc);
    f.push({
      id: c.id,
      title: c.title,
      group: `Cells: ${sectionTitle(c.section)}`,
      type: "text",
      origin: "cell",
      doc: `the statements of the cell \`${c.id}\`: ${c.doc}`,
      ...(note === undefined ? {} : { note }),
      lazy: true,
      width: 320,
    });
  }

  const has: Catalogue["has"] = new Map();
  const items = new Map(index.inventory.items.map((i) => [i.id, i]));
  has.set("photo", { doc: "shows a picture, its own or a related type's", test: (r) => cellOf(r, "photo") !== "none" });
  has.set("firmware", { doc: "the census read at least one build", test: (r) => cellOf(r, "firmware") === true });
  has.set("builds", { doc: "the census read at least one build", test: (r) => present(cellOf(r, "builds")) });
  has.set("documents", { doc: "a service document was read", test: (r) => cellOf(r, "documents") !== "none" });
  has.set("conflicts", { doc: "a conflict of any kind is recorded", test: (r) => present(cellOf(r, "conflicts")) });
  has.set("date", {
    doc: "an announce or a release date is recorded",
    test: (r) => present(cellOf(r, "announced")) || present(cellOf(r, "released")),
  });
  const listed = (r: Row, field: string, value: string) => {
    const v = cellOf(r, field);
    return Array.isArray(v) && v.includes(value);
  };
  has.set("account", { doc: "a paragraph of the account is written", test: (r) => present(cellOf(r, "account")) });
  has.set("spec", { doc: "a cell of the specification is known", test: (r) => present(cellOf(r, "spec_known")) });
  has.set("price", { doc: "the specification's price is known", test: (r) => listed(r, "spec_known", "price") });
  has.set("lineage", {
    doc: "a predecessor or a successor is named by designator",
    test: (r) => present(cellOf(r, "predecessor")) || present(cellOf(r, "successor")),
  });
  has.set("variants", {
    doc: "its model has more than one product type",
    test: (r) => (int(cellOf(r, "model_types")) ?? 0) > 1,
  });
  for (const k of index.inventory.kinds) {
    if (has.has(k.id)) continue;
    has.set(k.id, {
      doc: `carries an inventory item of the kind \`${k.id}\` (${k.title})`,
      test: (r) => present(cellOf(r, kindField(k.id))),
    });
  }
  return finish(
    "products",
    f,
    ["designator", "model", "generation", "family", "main_asic", "pmic", "hw.rf", "date", "builds", "category", "ui"],
    [
      "form_factor",
      "line",
      "weight_g",
      "picture_views",
      "account",
      "generation",
      "family",
      "category",
      "census",
      "firmware",
      "photo",
      "arrangement",
      "radio",
      "year",
      "kinds",
      "hw.soc",
      "hw.pmic",
      "hw.rf",
    ],
    has,
    (row) => (isProduct(row) ? productText(row, items) : ""),
  );
}

/** The catalogue of the inventory's list. */
export function hardwareCatalogue(index: Pick<CatalogIndex, "inventory">): Catalogue {
  const it = (key: (typeof ITEMS)[number]["key"]) => rowOf(ITEMS, key).title;
  const itDoc = (key: (typeof ITEMS)[number]["key"]) => rowOf(ITEMS, key).doc;
  const kindTitles: Record<string, string> = {};
  for (const k of index.inventory.kinds) kindTitles[k.id] = k.title;
  const f: FieldDef[] = [
    {
      id: "id",
      title: it("id"),
      group: "Item",
      type: "text",
      origin: "inventory",
      doc: itDoc("id"),
      note: "The key a product type's hardware list uses",
      aliases: ["item"],
      width: 190,
      mono: true,
    },
    {
      id: "name",
      title: it("name"),
      group: "Item",
      type: "text",
      origin: "inventory",
      doc: itDoc("name"),
      note: "The chip, part or class",
      width: 260,
    },
    {
      id: "kind",
      title: it("kind"),
      group: "Item",
      type: "enum",
      origin: "inventory",
      doc: itDoc("kind"),
      facet: "values",
      width: 130,
      order: index.inventory.kinds.map((k: Kind) => k.id),
      labels: kindTitles,
    },
    {
      id: "what",
      title: it("what"),
      group: "Item",
      type: "text",
      origin: "inventory",
      doc: itDoc("what"),
      note: "What it is",
      width: 380,
    },
    {
      id: "names",
      title: it("names"),
      group: "Item",
      type: "list",
      origin: "inventory",
      doc: itDoc("names"),
      note: "Other names and markings",
      aliases: ["alias"],
      width: 240,
    },
    {
      id: "part_numbers",
      title: it("part_numbers"),
      group: "Item",
      type: "list",
      origin: "inventory",
      doc: itDoc("part_numbers"),
      note: "Nokia's codes for it",
      aliases: ["part", "code_no"],
      width: 160,
      mono: true,
    },
    {
      id: "note",
      title: it("note"),
      group: "Item",
      type: "text",
      origin: "inventory",
      doc: itDoc("note"),
      width: 320,
    },
    {
      id: "evidence",
      title: it("evidence"),
      group: "Item",
      type: "enum",
      origin: "inventory",
      doc: itDoc("evidence"),
      note: "The evidence tag for its being there",
      facet: "values",
      width: 84,
      mono: true,
    },
    {
      id: "source",
      title: it("source"),
      group: "Item",
      type: "text",
      origin: "inventory",
      doc: itDoc("source"),
      note: "Where it was read",
      width: 320,
    },
    // processor
    {
      id: "processor",
      title: "Has a processor",
      group: "Processor",
      type: "bool",
      origin: "inventory",
      doc: "a part with a program of its own (its `processor` block)",
      note: "Runs a program of its own",
      facet: "values",
      width: 96,
    },
    {
      id: "processor_isa",
      title: "ISA",
      group: "Processor",
      type: "enum",
      origin: "inventory",
      doc: "the instruction set of its core, where a source names it",
      note: "The instruction set of its core",
      aliases: ["isa"],
      width: 96,
    },
    {
      id: "processor_program",
      title: "Its program",
      group: "Processor",
      type: "enum",
      origin: "inventory",
      doc: "where its code comes from: in-package, host-loaded, on-chip, unknown",
      note: "Where its code comes from",
      aliases: ["program"],
      facet: "values",
      width: 110,
    },
    // who carries it
    {
      id: "product_count",
      title: "Product types",
      group: "Carried by",
      type: "number",
      origin: "inventory",
      doc: "how many product types carry it",
      note: "How many product types carry it",
      aliases: ["count", "n"],
      facet: "range",
      width: 96,
    },
    {
      id: "products",
      title: it("products"),
      group: "Carried by",
      type: "products",
      origin: "inventory",
      doc: itDoc("products"),
      note: "The product types that carry it",
      aliases: ["product"],
      width: 320,
      mono: true,
    },
    {
      id: "generations",
      title: "Generations",
      group: "Carried by",
      type: "list",
      origin: "browser",
      doc: "the generations of the product types that carry it",
      note: "The generations of the product types that carry it",
      aliases: ["generation", "gen"],
      facet: "values",
      width: 120,
      order: GENERATIONS,
      labels: GENERATION_NAMES,
    },
    {
      id: "families",
      title: "Families",
      group: "Carried by",
      type: "list",
      origin: "browser",
      doc: "the families of the product types that carry it",
      note: "The families of the product types that carry it",
      aliases: ["family"],
      facet: "values",
      width: 120,
    },
  ];
  const has: Catalogue["has"] = new Map();
  const kinds = new Map(index.inventory.kinds.map((k) => [k.id, k]));
  has.set("products", {
    doc: "at least one product type carries it",
    test: (r) => present(cellOf(r, "product_count")),
  });
  return finish(
    "hardware",
    f,
    ["id", "name", "kind", "product_count", "generations", "what"],
    ["kind", "generations", "families", "processor", "processor_program", "evidence", "product_count"],
    has,
    (row) => (isProduct(row) ? "" : itemText(row, kinds)),
  );
}

// SPDX-License-Identifier: MPL-2.0
// The product types' rows, made from the parsed YAML (`model/fields.ts` names the fields): the summary, what the
// generator derived, the app's readings of the catalog's words (the bands, a year), the lead picture and the model a
// type is folded under.
//
// Each field's `origin` keeps three kinds of value apart: the catalog's own (summary and inventory keys), the
// generator's (`index.yaml`'s derived keys, copied, never derived again), and this app's readings of the catalog's
// words, each a rule stated below.

import {
  type PictureSource,
  type ShownSection,
  inheritsFrom,
  known,
  picturesOf,
  picturesSameAs,
  sectionOf,
} from "../../src/model/account.ts";
import { buildDate, comparePartialDates, parsePartialDate, quarterOf, yearOf } from "../../src/model/dates.ts";
import { cellsOf, factsOf, int, isMap, map, maps, str, strs, text } from "../../src/model/facts.ts";
import { ACCOUNT_KEYS, SPEC_KEYS, kindField } from "../../src/model/fields.ts";
import { modelsOf } from "../../src/model/fold.ts";
import type { FieldValue, Inventory, PictureFile, ProductRow, YamlMap } from "../../src/model/wire.ts";
import { bandsOf, earliestYear } from "./statements.ts";
import type { Scan } from "./walk.ts";

/** A product folder as read. */
export interface ProductEntry {
  id: string;
  folder: string;
  facts: YamlMap | null;
  builds: YamlMap | null;
  /** The folder's own files by name. */
  files: string[];
  /** The pictures' folder's files for the type (`<generation>/<folder>/<name>`). */
  pictures: PictureFile[];
  /** The originals folder's files for the type, by name. */
  originals: string[];
  /** The designator whose lead picture is shown (its own or its `same_as` target). */
  photoOf: string | null;
  /** The display copies its `photos` list records, the lead first. */
  shown: string[];
}

/** The display copies a product's `photos` list names, the lead first. */
export const pictureFiles = (facts: YamlMap | null): string[] =>
  maps(facts?.photos)
    .map((e) => str(e.file))
    .filter((f): f is string => f !== null);

/** What a product type's row is made from. */
interface ProductSources {
  /** The folder from the catalog's root: `dct4/6610i-rm37`. */
  folder: string;
  /** Its `index.yaml` entry, if any. */
  index: YamlMap | null;
  /** Its `facts.yaml` and `builds.yaml`, null where unread. */
  facts: YamlMap | null;
  builds: YamlMap | null;
}

/** The keys of an `index.yaml` entry that the generator derives; the others copy the summary. */
const GENERATED = [
  "conflicts_with_the_record",
  "conflicts_with_the_firmware",
  "conflicts_in_the_documents",
  "questions",
  "unknown_cells",
] as const;

function unique(values: string[]): string[] {
  return [...new Set(values)];
}

/** A product type's row, without the fields that need other folders (pictures, `same_as` sections, the model fold:
 *  `reading.ts` adds them) or a reference (`shared`, `similarity`: the page's). */
export function productRow(src: ProductSources, inventory: Inventory): ProductRow {
  // the summary from facts.yaml, else index.yaml's copy of it
  const summary = isMap(src.facts?.summary) ? map(src.facts.summary) : map(src.index);
  const index = map(src.index);
  const facts = map(src.facts);
  const identity = map(facts.identity);
  const id = text(summary.designator) || src.folder;
  const c: Record<string, FieldValue> = {};

  c.aliases = strs(summary.aliases);
  c.names = strs(summary.names);
  const nodes = strs(summary.nodes);
  c.nodes = nodes;
  c.arrangement = nodes.length === 0 ? null : nodes.join(" + ");
  c.radio = strs(summary.radio);
  c.category = str(summary.category);
  c.main_asic = strs(summary.main_asic);
  c.pmic = strs(summary.pmic);
  c.dsp = str(summary.dsp);
  c.ui = str(summary.ui);
  c.packages = int(summary.packages);
  c.mcu_sw_versions = int(summary.mcu_sw_versions);
  c.first_version = str(summary.first_version);
  c.last_version = str(summary.last_version);
  c.census = str(summary.census);
  const builds = int(summary.builds);
  c.builds = builds;
  c.firmware = builds !== null && builds > 0;
  c.depth = str(summary.depth);
  c.documents = str(summary.documents);
  c.readings = strs(map(facts.sources).readings);

  // written by the generator from `spec` through `same_as`; null while unknown
  c.form_factor = str(summary.form_factor);
  c.line = str(summary.line);
  c.weight_g = int(summary.weight_g);
  c.size_mm = str(summary.size_mm);
  c.volume_cc = int(summary.volume_cc);
  // the summary's inches (`2.0`) as a number, to sort and filter by
  const inches = Number.parseFloat(text(summary.display_in));
  c.display_in = Number.isFinite(inches) ? inches : null;
  c.battery_mah = int(summary.battery_mah);
  c.photos = int(summary.photos);

  // the dates: partial dates at their sources' precision; null when unknown
  const date = (key: string): string | null => {
    const v = str(summary[key]);
    return v !== null && parsePartialDate(v) !== null ? v : null;
  };
  const announced = date("announced");
  const released = date("released");
  c.announced = announced;
  c.released = released;
  c.announced_year = yearOf(announced);
  c.announced_quarter = quarterOf(announced);
  c.released_year = yearOf(released);
  c.released_quarter = quarterOf(released);

  // what the generator derived (index.yaml), copied
  for (const key of GENERATED) {
    const v = index[key];
    c[key] = Array.isArray(v) ? strs(v) : typeof v === "object" ? null : (v ?? null);
  }
  // a list even where the index has no entry
  c.unknown_cells = strs(index.unknown_cells);
  c.unknown_count = strs(index.unknown_cells).length;
  const n = (key: string) => int(c[key]) ?? 0;
  c.conflicts =
    src.index === null
      ? null
      : n("conflicts_with_the_record") + n("conflicts_with_the_firmware") + n("conflicts_in_the_documents");

  // the hardware list, whole and by kind
  const carried = src.facts === null ? strs(index.hardware) : maps(facts.hardware).map((h) => text(h.item));
  const hardware = unique(carried.filter((x) => x !== ""));
  c.hardware = hardware;
  c.hardware_count = hardware.length;
  const kindOf = new Map(inventory.items.map((i) => [i.id, i.kind]));
  const kinds: string[] = [];
  for (const k of inventory.kinds) {
    const of = hardware.filter((item) => kindOf.get(item) === k.id);
    c[kindField(k.id)] = of;
    if (of.length > 0) kinds.push(k.id);
  }
  c.kinds = kinds;

  const list = maps(src.builds?.builds);
  const dates = list
    .map((b) => buildDate(text(b.date)))
    .filter((d): d is string => d !== null)
    .sort(comparePartialDates);
  const firstBuild = dates[0] ?? null;
  c.first_build = firstBuild;
  c.last_build = dates.at(-1) ?? null;
  c.decrypt = unique(list.map((b) => text(b.decrypt)).filter((x) => x !== ""));
  c.asic_ids = unique(list.flatMap((b) => strs(b.asic_ids))).sort();
  c.flash_ids = strs(src.builds?.flash_ids);

  const radio = factsOf(identity.radio);
  c.bands = unique(radio.flatMap((s) => bandsOf(s.value ?? "")));
  // the lead picture's record (the first `photos` entry), where the type has its own
  const lead = maps(facts.photos)[0] ?? {};
  c.photo_kind = str(lead.kind);
  c.photo_view = str(lead.view);

  // one year to sort and filter by, and what it is read from
  const fromDocuments = earliestYear(factsOf(identity.dates));
  const years: [number | null, string][] = [
    [yearOf(released), "released"],
    [yearOf(announced), "announced"],
    [yearOf(firstBuild), "first build"],
    [fromDocuments, "documents"],
  ];
  const year = years.find(([y]) => y !== null);
  c.year_basis = year?.[1] ?? null;

  // one date to show and sort by: the release, else the announcement, else the first build, each at its precision
  const known: [string | null, string][] = [
    [released, "released"],
    [announced, "announced"],
    [firstBuild, "first build"],
  ];
  const best = known.find(([d]) => d !== null);
  c.date_basis = best?.[1] ?? null;

  let statements = 0;
  const tags: string[] = [];
  for (const [key, cell] of cellsOf(facts)) {
    // the fact sections' statements only (a reading's `open_questions.remarks` are not facts of the product)
    if (!key.startsWith("open_questions.")) statements += cell.length;
    for (const s of cell)
      for (const tag of s.evidence.split(" ")) if (tag !== "" && !tags.includes(tag)) tags.push(tag);
  }
  c.statements = statements;
  c.evidence = tags;

  return {
    id,
    model: str(summary.model) ?? id,
    generation: str(summary.generation) ?? src.folder.split("/")[0] ?? null,
    family: str(summary.family),
    folder: src.folder,
    year: year?.[0] ?? null,
    date: best?.[0] ?? null,
    picture: null,
    fold: id,
    types: [id],
    variantOf: null,
    sameAs: null,
    cells: c,
  };
}

/** A type designator in running text: `RM-409`, `NHL-4J`, `RH-3DNG`. */
const DESIGNATOR = /\b[A-Z]{2,4}-[0-9A-Z]+\b/g;

/** The product types a statement names by designator, each once in the order named, `self` excluded. `designators`
 *  maps every upper-cased spelling the catalog lists to its designator. */
function designatorsNamed(statement: string | null, designators: ReadonlyMap<string, string>, self: string): string[] {
  const out: string[] = [];
  for (const [word] of (statement ?? "").matchAll(DESIGNATOR)) {
    const id = designators.get(word.toUpperCase());
    if (id !== undefined && id !== self && !out.includes(id)) out.push(id);
  }
  return out;
}

/** The list fields read from a product type's account, specification and pictures, through `same_as` where they name
 *  a model (`targets`, by designator). */
function phoneFields(
  own: PictureSource,
  targets: ReadonlyMap<string, PictureSource>,
  designators: ReadonlyMap<string, string>,
): Record<string, FieldValue> {
  const facts = own.facts;
  const target = (sameAs: string | null) => (sameAs === null ? null : (targets.get(sameAs) ?? null));
  const about = sectionOf(facts?.about, target(str(map(facts?.about).same_as))?.facts?.about, ACCOUNT_KEYS);
  const spec = sectionOf(facts?.spec, target(str(map(facts?.spec).same_as))?.facts?.spec, SPEC_KEYS);
  const cell = (section: ShownSection, key: string) => section.cells.find((c) => c.key === key);
  const first = (key: string) => cell(spec, key)?.statements[0]?.value ?? null;
  const written = ACCOUNT_KEYS.filter((k) => known(cell(about, k)));
  const specKnown = SPEC_KEYS.filter((k) => known(cell(spec, k)));
  const pictures = picturesOf(own, target(picturesSameAs(facts)));
  const views: string[] = [];
  const colours: string[] = [];
  for (const p of pictures) {
    if (p.view !== null && !views.includes(p.view)) views.push(p.view);
    if (p.colour !== null && !colours.includes(p.colour)) colours.push(p.colour);
  }
  return {
    account: written,
    notable_count: (cell(about, "notable")?.statements ?? []).filter((s) => s.value !== null).length,
    spec_known: specKnown,
    spec_count: specKnown.length,
    market: first("market"),
    price: first("price"),
    predecessor: designatorsNamed(first("predecessor"), designators, own.id),
    successor: designatorsNamed(first("successor"), designators, own.id),
    picture_views: views,
    colours,
  };
}

/** A type's lead record, where the pictures' folder holds its display copy. */
function leadRecord(p: ProductEntry): YamlMap | null {
  const first = maps(p.facts?.photos)[0];
  const file = str(first?.file);
  return first !== undefined && file !== null && p.pictures.some((x) => x.file === file) ? first : null;
}

/** The type whose lead picture a type shows: its own, or the one its first `photos` entry names by `same_as`; null
 *  where that type has no lead picture. */
export function pictureOwner(p: ProductEntry, products: ReadonlyMap<string, ProductEntry>): ProductEntry | null {
  const lead = maps(p.facts?.photos)[0];
  if (str(lead?.file) !== null) return leadRecord(p) === null ? null : p;
  const sameAs = str(lead?.same_as);
  const other = sameAs === null ? undefined : products.get(sameAs);
  return other === undefined || leadRecord(other) === null ? null : other;
}

/** The pictures' folder's files for a type, each with the version its address carries: its record's digest, else its
 *  size and time. While a picture keeps its version, a browser may keep it for good. */
export function picturesIn(files: readonly string[], facts: YamlMap | null, scan: Scan): PictureFile[] {
  const records = maps(facts?.photos);
  return files.map((file) => {
    const record = records.find((r) => r.file === file);
    const stamp = scan.pictures.get(file);
    const digest = str(record?.file_sha256) ?? "";
    return {
      file,
      v: digest.slice(0, 12) || `${stamp?.size ?? 0}-${Math.round(stamp?.mtimeMs ?? 0)}`,
      w: int(record?.file_width),
      h: int(record?.file_height),
    };
  });
}

/** Sets a type's row's lead picture, shown from `shown`: itself, the type it names by `same_as`, or none. */
export function setPicture(row: ProductRow, p: ProductEntry, shown: ProductEntry | null): void {
  const file = str((shown === null ? null : leadRecord(shown))?.file);
  const picture = shown?.pictures.find((x) => x.file === file);
  row.picture = picture === undefined ? null : { src: picture.file, v: picture.v, w: picture.w, h: picture.h };
  row.cells.photo = shown === null ? "none" : shown === p ? "own" : "shared";
  row.cells.photo_of = shown?.id ?? null;
}

/** The account, specification and picture fields of each row, read through their `same_as`. */
export function addPhoneFields(rows: readonly ProductRow[], products: ReadonlyMap<string, ProductEntry>): void {
  const designators = new Map<string, string>();
  for (const row of rows) designators.set(row.id.toUpperCase(), row.id);
  for (const row of rows)
    for (const alias of strs(row.cells.aliases))
      if (!designators.has(alias.toUpperCase())) designators.set(alias.toUpperCase(), row.id);
  const sources = new Map<string, PictureSource>(
    [...products].map(([id, p]) => [id, { id, folder: p.folder, facts: p.facts, pictures: p.pictures }]),
  );
  for (const row of rows) {
    const source = sources.get(row.id);
    if (source !== undefined) Object.assign(row.cells, phoneFields(source, sources, designators));
  }
}

/** Each type's `same_as` source, and the model's lead it folds under (`model/fold.ts`). */
export function addModels(rows: readonly ProductRow[], products: ReadonlyMap<string, ProductEntry>): void {
  for (const row of rows)
    row.sameAs = inheritsFrom(products.get(row.id)?.facts ?? null).find((t) => products.has(t)) ?? null;
  const models = modelsOf(
    rows.map((row) => ({
      id: row.id,
      generation: row.generation,
      model: row.model,
      sameAs: row.sameAs,
      ownPictures: row.cells.photo === "own",
    })),
  );
  for (const row of rows) {
    const model = models.get(row.id);
    row.fold = model?.lead ?? row.id;
    row.types = model?.types ?? [row.id];
    row.cells.model_types = model?.types.length ?? 1;
    row.variantOf = model === undefined || model.lead === row.id ? null : model.lead;
  }
}

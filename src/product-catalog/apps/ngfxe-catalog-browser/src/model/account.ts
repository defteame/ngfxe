// SPDX-License-Identifier: MPL-2.0
// A product type's page as data: its account, specification and pictures, each resolved through `same_as` (a
// variant's own cells over its model's), and its citations, numbered and linked to the Sources tab.
//
// Pure functions over the catalog's YAML, so the page's logic is tested without a page.

import { SPEC_KEYS } from "./fields.ts";
import { cellRows, factsOf, int, map, maps, str } from "./facts.ts";
import { FACTS, PICTURE_VIEWS, POSES } from "./generated/schema.ts";
import type { Fact, PictureFile, ProductDetail, Yaml, YamlMap } from "./wire.ts";

/** The account's paragraphs (`about`) every type has unless it names a `same_as`, in the schema's order. */
export const ABOUT_PARAGRAPHS = cellRows("about")
  .filter((r) => r.ty.kind === "paragraph" && r.req === "own")
  .map((r) => r.key);

// ---- a section through its `same_as` ----

/** A cell as the page shows it. */
export interface ShownCell {
  key: string;
  statements: Fact[];
  /** The type it is inherited from (the section's `same_as`); null for the type's own. */
  from: string | null;
}

/** A section of `facts.yaml` as the page shows it. */
export interface ShownSection {
  /** The product type whose cells this section shows, or null. */
  sameAs: string | null;
  /** The keys of `keys` in order, then any other; the type's own cell over the inherited one. */
  cells: ShownCell[];
}

/** A section (`own`) resolved against its `same_as` type's section (`target`): a cell written beside `same_as` is the
 *  type's own, every other the target's. `variant` is never inherited. */
export function sectionOf(own: Yaml | undefined, target: Yaml | undefined, keys: readonly string[]): ShownSection {
  const mine = map(own);
  const sameAs = str(mine.same_as);
  const theirs = sameAs === null ? {} : map(target);
  const order = [...keys];
  for (const k of [...Object.keys(mine), ...Object.keys(theirs)])
    if (k !== "same_as" && !order.includes(k)) order.push(k);
  const cells: ShownCell[] = [];
  for (const key of order) {
    if (Object.hasOwn(mine, key)) cells.push({ key, statements: factsOf(mine[key]), from: null });
    else if (key !== "variant" && Object.hasOwn(theirs, key))
      cells.push({ key, statements: factsOf(theirs[key]), from: sameAs });
  }
  return { sameAs, cells };
}

/** Whether a cell holds a statement whose value is not null. */
export const known = (cell: ShownCell | undefined): boolean => cell?.statements.some((s) => s.value !== null) ?? false;

/** The first sentence: up to `.`, `!` or `?` before a space and a capital, digit, quotation mark or bracket. */
export function firstSentence(text: string): string {
  const m = /^(.+?[.!?])(?=\s+[A-Z0-9"'(‘“]|$)/s.exec(text.trim());
  return m?.[1] ?? text.trim();
}

// ---- citations ----

/** An entry of a folder's `sources.web`. */
export interface WebSource {
  key: string;
  kind: string;
  publisher: string;
  title: string;
  date: string | null;
  url: string;
  archived: string | null;
  read: string;
  /** The type whose list it is in, when not the page's own (a variant cites its model's). */
  from: string | null;
}

export function webSources(facts: YamlMap | null, from: string | null = null): WebSource[] {
  return maps(map(facts?.sources).web).map((w) => ({
    key: str(w.key) ?? "",
    kind: str(w.kind) ?? "",
    publisher: str(w.publisher) ?? "",
    title: str(w.title) ?? "",
    date: str(w.date),
    url: str(w.url) ?? "",
    archived: str(w.archived),
    read: str(w.read) ?? "",
    from,
  }));
}

/** One `;`-separated part of a statement's `source`. */
export type SourcePart =
  | { kind: "web"; key: string; text: string }
  | { kind: "catalog"; cells: string[]; text: string }
  | { kind: "other"; text: string };

/** A key of `sources.web`: runs of lower-case letters and digits joined by at least one `-`. */
const KEY = /^[a-z0-9]+(?:-[a-z0-9]+)+$/;
/** A cell of `facts.yaml` named in a source: `section.key`. */
const CELL = /\b([a-z_]+)\.([a-z_]+)\b/g;
const CELL_SECTIONS: readonly string[] = FACTS.filter((r) => r.ty.kind === "map" || r.ty.kind === "maps").map(
  (r) => r.key,
);

/** A statement's `source` split into a web key the page lists (`keys`), catalog cells (`the catalog: parts.keypad`)
 *  or other text. A `;` inside brackets does not split. */
export function sourceParts(source: string, keys: ReadonlySet<string>): SourcePart[] {
  const parts: string[] = [];
  let depth = 0;
  let at = 0;
  for (let i = 0; i < source.length; i++) {
    const c = source[i];
    if (c === "(") depth++;
    else if (c === ")") depth = Math.max(0, depth - 1);
    else if (c === ";" && depth === 0) {
      parts.push(source.slice(at, i));
      at = i + 1;
    }
  }
  parts.push(source.slice(at));
  return parts
    .map((p) => p.trim())
    .filter((p) => p !== "")
    .map((text): SourcePart => {
      if (/^the catalog\b/i.test(text)) {
        const cells: string[] = [];
        for (const [whole, section = ""] of text.matchAll(CELL))
          if (CELL_SECTIONS.includes(section) && !cells.includes(whole)) cells.push(whole);
        return { kind: "catalog", cells, text };
      }
      const word = text.split(/[\s(]/)[0] ?? "";
      if (KEY.test(word) && keys.has(word)) return { kind: "web", key: word, text };
      return { kind: "other", text };
    });
}

/** A citation marker, written after the statement. */
export interface Marker {
  /** `1`, `2`, … for a numbered source; `C` for catalog cells. */
  label: string;
  /** The web key, the first catalog cell cited, or the source's text. */
  target: string;
  kind: SourcePart["kind"];
  /** The source as text, for the title and screen readers. */
  words: string;
}

/** The page's numbered sources: web sources in list order (own, then the model's), then the others as first cited. */
export interface Citations {
  web: WebSource[];
  others: string[];
  /** The catalog cells cited, in the order first cited. */
  cells: string[];
  markers: (source: string | undefined) => Marker[];
}

/** Numbers the sources the statements cite; pass the statements in the page's order. */
export function citationsOf(web: readonly WebSource[], statements: Iterable<Fact>): Citations {
  const list: WebSource[] = [];
  for (const w of web) if (w.key !== "" && !list.some((x) => x.key === w.key)) list.push(w);
  const keys = new Set(list.map((w) => w.key));
  const others: string[] = [];
  const cells: string[] = [];
  const otherWords = (text: string) => text.replace(/\s+/g, " ").trim();
  for (const s of statements) {
    for (const part of sourceParts(s.source ?? "", keys)) {
      if (part.kind === "other" && !others.includes(otherWords(part.text))) others.push(otherWords(part.text));
      if (part.kind === "catalog") for (const c of part.cells) if (!cells.includes(c)) cells.push(c);
    }
  }
  const markers = (source: string | undefined): Marker[] => {
    const out: Marker[] = [];
    for (const part of sourceParts(source ?? "", keys)) {
      let m: Marker;
      if (part.kind === "web") {
        const i = list.findIndex((w) => w.key === part.key);
        const w = list[i];
        m = {
          label: String(i + 1),
          target: part.key,
          kind: "web",
          words:
            w === undefined
              ? part.text
              : `${w.publisher}, ${w.title}${part.text === part.key ? "" : ` — ${part.text.slice(part.key.length).trim()}`}`,
        };
      } else if (part.kind === "catalog") {
        m = { label: "C", target: part.cells[0] ?? "", kind: "catalog", words: part.text };
      } else {
        const i = others.indexOf(otherWords(part.text));
        m = {
          label: String(list.length + (i < 0 ? others.length : i) + 1),
          target: otherWords(part.text),
          kind: "other",
          words: part.text,
        };
      }
      if (!out.some((x) => x.label === m.label)) out.push(m);
    }
    return out;
  };
  return { web: list, others, cells, markers };
}

// ---- the pictures ----

/** The views and the poses in the schema's order; its first six views are the sides. */
const VIEWS: readonly string[] = PICTURE_VIEWS;
const SIDES = VIEWS.slice(0, 6);
const POSE_ORDER: readonly string[] = POSES;

/** A picture as the page shows it. */
export interface Picture {
  /** Its record in the type's `photos` list, and its index there. */
  record: YamlMap;
  index: number;
  /** The display copy (`<generation>/<folder>/<name>.webp` in the pictures' folder), the version its address
   *  carries, and its type's folder. */
  file: string;
  v: string;
  folder: string;
  /** The type whose list records it. */
  owner: string;
  /** The type it is inherited from (a `same_as` entry); null for the type's own. */
  from: string | null;
  view: string | null;
  pose: string | null;
  colour: string | null;
  cover: string | null;
  /** The original's name in the originals folder, outside the repository (`<name>-original.<ext>`); null where the
   *  record gives none. */
  held: string | null;
  /** Whether the server serves that original; null when it serves no originals. */
  heldServed: boolean | null;
}

/** What the page needs to show a type's pictures. */
export interface PictureSource {
  id: string;
  folder: string;
  facts: YamlMap | null;
  /** The pictures' folder's files for the type. */
  pictures: readonly PictureFile[];
  /** The originals the server serves for this type; null or absent when none. */
  originals?: readonly string[] | null;
}

/** The original's name in the originals folder: the display copy's stem, `-original` and the recorded format
 *  (`back-pink-original.tif`); null without a format or a display copy named `<generation>/<folder>/<stem>.webp`
 *  (or `.jpg`). */
export function heldOriginalName(record: YamlMap): string | null {
  const file = str(record.file);
  const format = str(record.original_format);
  if (file === null || format === null) return null;
  const stem = /^[a-z0-9][a-z0-9-]*\/[a-z0-9][a-z0-9-]*\/([A-Za-z0-9][A-Za-z0-9._-]*)\.(?:webp|jpg)$/.exec(file)?.[1];
  return stem === undefined || !/^[a-z0-9]+$/.test(format) ? null : `${stem}-original.${format}`;
}

/** A type's pictures in list order, a `same_as` entry giving the target's. A record whose display copy is missing is
 *  left out (the Problems page reports it). */
export function picturesOf(own: PictureSource, target: PictureSource | null): Picture[] {
  const out: Picture[] = [];
  const of = (src: PictureSource, from: string | null) => {
    maps(src.facts?.photos).forEach((record, index) => {
      const file = str(record.file);
      const copy = file === null ? undefined : src.pictures.find((p) => p.file === file);
      if (file === null || copy === undefined) return;
      const held = heldOriginalName(record);
      const served = src.originals ?? null;
      out.push({
        record,
        index,
        file,
        v: copy.v,
        folder: src.folder,
        owner: src.id,
        from,
        view: str(record.view),
        pose: str(record.pose),
        colour: str(record.colour),
        cover: str(record.cover),
        held,
        heldServed: held === null || served === null ? null : served.includes(held),
      });
    });
  };
  for (const entry of maps(own.facts?.photos)) {
    const sameAs = str(entry.same_as);
    if (sameAs !== null) {
      if (target !== null && target.id === sameAs && !out.some((p) => p.owner === sameAs)) of(target, sameAs);
    } else if (!out.some((p) => p.owner === own.id)) {
      of(own, null);
    }
  }
  return out;
}

/** The `same_as` entry of a type's pictures, where it has one. */
export function picturesSameAs(facts: YamlMap | null): string | null {
  for (const entry of maps(facts?.photos)) {
    const s = str(entry.same_as);
    if (s !== null) return s;
  }
  return null;
}

/** A picture's short caption: `front · dark grey`, `front · open · blue`. */
export function pictureWords(p: Pick<Picture, "view" | "pose" | "colour">): string {
  return [p.view ?? "a picture", p.pose, p.colour].filter((x): x is string => x !== null).join(" · ");
}

/** The pictures of a view and a colour; null matches any. */
export function filterPictures(pictures: readonly Picture[], view: string | null, colour: string | null): Picture[] {
  return pictures.filter((p) => (view === null || p.view === view) && (colour === null || p.colour === colour));
}

/** The distinct views (in the page's order) and colours (in the order first seen) of the pictures. */
export function pictureFacets(pictures: readonly Picture[]): { views: string[]; colours: string[] } {
  const views: string[] = [];
  const colours: string[] = [];
  for (const p of pictures) {
    if (p.view !== null && !views.includes(p.view)) views.push(p.view);
    if (p.colour !== null && !colours.includes(p.colour)) colours.push(p.colour);
  }
  const rank = (v: string) => {
    const i = VIEWS.indexOf(v);
    return i < 0 ? VIEWS.length : i;
  };
  views.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
  return { views, colours };
}

/** The sides missing from a model's minimum set (the back and one side); none when it has no pictures. */
export function missingSides(pictures: readonly Picture[]): string[] {
  if (pictures.length === 0) return [];
  const has = (v: string) => pictures.some((p) => p.view === v);
  const out: string[] = [];
  if (!has("back")) out.push("back");
  if (!has("left") && !has("right")) out.push("side");
  return out;
}

/** A column of the pictures' grid: a view, and a pose where the phone opens. */
export interface GridColumn {
  view: string;
  pose: string | null;
  words: string;
}

/** The pictures by view (columns) and colour (rows). Columns: the six sides always, split by pose where there are
 *  poses, then the other views present. Rows: each colour as first seen, then the pictures with none. */
export function pictureGrid(pictures: readonly Picture[]): {
  columns: GridColumn[];
  rows: (string | null)[];
  at: (colour: string | null, column: GridColumn) => Picture[];
} {
  const columns: GridColumn[] = [];
  const add = (view: string, pose: string | null) => {
    if (!columns.some((c) => c.view === view && c.pose === pose))
      columns.push({ view, pose, words: pose === null ? view : `${view} · ${pose}` });
  };
  const posesOf = (view: string) =>
    [...new Set(pictures.flatMap((p) => (p.view === view && p.pose !== null ? [p.pose] : [])))].sort(
      (a, b) => POSE_ORDER.indexOf(a) - POSE_ORDER.indexOf(b),
    );
  const others = pictureFacets(pictures).views.filter((v) => !SIDES.includes(v));
  for (const view of [...SIDES, ...others]) {
    const poses = posesOf(view);
    if (poses.length === 0 || pictures.some((p) => p.view === view && p.pose === null)) add(view, null);
    for (const pose of poses) add(view, pose);
  }
  const rows: (string | null)[] = [];
  for (const p of pictures) if (!rows.includes(p.colour)) rows.push(p.colour);
  const at = (colour: string | null, column: GridColumn) =>
    pictures.filter((p) => p.colour === colour && p.view === column.view && p.pose === column.pose);
  return { columns, rows, at };
}

/** A picture's sizes and its original's format, as display text. */
export function pictureSizes(p: Picture): { copy: string | null; original: string | null; format: string | null } {
  const r = p.record;
  const px = (w: Yaml | undefined, h: Yaml | undefined) => {
    const a = int(w);
    const b = int(h);
    return a !== null && b !== null ? `${a} × ${b} px` : null;
  };
  const ext = str(r.original_format)?.toLowerCase();
  const FORMATS: Record<string, string> = {
    jpg: "JPEG",
    jpeg: "JPEG",
    tif: "TIFF",
    tiff: "TIFF",
    png: "PNG",
    eps: "EPS",
    gif: "GIF",
    webp: "WebP",
    bmp: "BMP",
  };
  return {
    copy: px(r.file_width, r.file_height),
    original: px(r.width, r.height),
    format: ext === undefined ? null : (FORMATS[ext] ?? ext.toUpperCase()),
  };
}

// ---- the phone whole ----

/** A product type as its page shows it, resolved through `same_as`; `web` lists its own sources, then its model's. */
export interface Phone {
  id: string;
  about: ShownSection;
  spec: ShownSection;
  pictures: Picture[];
  web: WebSource[];
  citations: Citations;
  /** The types it inherits from (`inheritsFrom`). */
  inherits: string[];
  /** Those not read yet or missing; their cells are not shown. */
  missing: string[];
}

/** The product types a type's sections and pictures name by `same_as`, each once. */
export function inheritsFrom(facts: YamlMap | null): string[] {
  const out: string[] = [];
  for (const s of [str(map(facts?.about).same_as), str(map(facts?.spec).same_as), picturesSameAs(facts)])
    if (s !== null && !out.includes(s)) out.push(s);
  return out;
}

/** The account's keys in the page's order. */
export const ABOUT_KEYS: readonly string[] = ["variant", ...ABOUT_PARAGRAPHS, "notable"];

/** A product type's page from its detail and the details it inherits from (`targets`, by designator; null while
 *  being read or missing). */
export function phoneOf(detail: ProductDetail, targets: ReadonlyMap<string, ProductDetail | null>): Phone {
  const facts = detail.facts;
  const target = (sameAs: string | null) => (sameAs === null ? null : (targets.get(sameAs) ?? null));
  const aboutOf = target(str(map(facts?.about).same_as));
  const specOf = target(str(map(facts?.spec).same_as));
  const about = sectionOf(facts?.about, aboutOf?.facts?.about, ABOUT_KEYS);
  const spec = sectionOf(facts?.spec, specOf?.facts?.spec, SPEC_KEYS);
  const pictureOf = target(picturesSameAs(facts));
  const pictures = picturesOf(
    {
      id: detail.id,
      folder: detail.folder,
      facts,
      pictures: detail.pictures,
      originals: detail.originals,
    },
    pictureOf === null
      ? null
      : {
          id: pictureOf.id,
          folder: pictureOf.folder,
          facts: pictureOf.facts,
          pictures: pictureOf.pictures,
          originals: pictureOf.originals,
        },
  );
  const inherits = inheritsFrom(facts);
  const web = [
    ...webSources(facts),
    ...inherits.flatMap((t) => {
      const d = targets.get(t) ?? null;
      return d === null ? [] : webSources(d.facts, t);
    }),
  ];
  const cited: Fact[] = [...spec.cells.flatMap((c) => c.statements), ...about.cells.flatMap((c) => c.statements)];
  return {
    id: detail.id,
    about,
    spec,
    pictures,
    web,
    citations: citationsOf(web, cited),
    inherits,
    missing: inherits.filter((t) => (targets.get(t) ?? null) === null),
  };
}

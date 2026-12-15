// SPDX-License-Identifier: MPL-2.0
// A skin's pictures as the editor handles them: views' names and keys, whether the skin may be exported (the core's
// rule, `Folder::check_to_export`, held by `@ngfxe/core/skin-cases.json`'s `export` and `svgSize`; the words are the
// core's), an SVG drawing's size, and a picture replaced (`docs/formats/skin.md`, Pictures).

import {
  posesOf,
  SKIN5,
  viewKey,
  type Skin5Package,
  type Skin5Picture,
  type Skin5Source,
  type Skin5View,
} from "@ngfxe/core";

import { lookAt, setField, viewAt, type NewPicture, type PictureFormat, type SkinDoc, type ViewRef } from "./document";

/** The licences the editor offers for a picture, as SPDX identifiers. */
export const OFFERED_LICENCES = ["CC-BY-4.0", "CC-BY-SA-4.0", "CC0-1.0"] as const;

/** Every licence a picture may leave under: the offered ones, and the earlier versions older pictures carry. */
export const EXPORT_LICENCES: readonly string[] = SKIN5.shipLicences;

/** A word with its first letter upper case. */
const upper = (w: string): string => (w.length === 0 ? w : (w[0] ?? "").toUpperCase() + w.slice(1));

export { posesOf, viewKey };

/** A view's name as the editor shows it: its side (`Front`), with its poses first on a phone with several (`Open ·
 *  Front`, `Closed, open · Back`). */
export function viewName(v: {
  readonly side: Skin5View["side"];
  readonly pose?: string | readonly string[] | undefined;
}): string {
  const poses = typeof v.pose === "string" ? [v.pose] : (v.pose ?? []);
  const side = upper(v.side);
  return poses.length === 0 ? side : `${upper(poses.join(", "))} · ${side}`;
}

/** Whether a picture is a press picture: its publisher's terms and no licence. */
export function isPress(p: Pick<Skin5Picture, "terms" | "licence">): boolean {
  return p.terms !== undefined && p.licence === undefined;
}

/** Whether `licence` is one a picture may leave under. */
export function licenceAllowed(licence: string): boolean {
  return EXPORT_LICENCES.includes(licence.trim());
}

/** A view's pictures: its own, then its lights' (`docs/formats/skin.md#lights`, `lit`), each with the light it is. */
function picturesOf(
  v: Skin5View,
): { readonly picture: Omit<Skin5Picture, "original" | "cutout">; readonly light?: string }[] {
  const lit = (v.lights ?? []).flatMap((l) => (l.lit === undefined ? [] : [{ picture: l.lit, light: l.light }]));
  return [{ picture: v.picture }, ...lit];
}

/** The files a view's pictures are: its own, then its lights'. */
export function pictureFiles(v: Skin5View): string[] {
  return picturesOf(v).map((p) => p.picture.file);
}

/** Why a picture may not be exported: the view, file, field and words (`rule` without the view; `name` the view's
 *  key; `of` its look's id where the skin has several picture looks). */
export interface ExportFinding {
  readonly view: ViewRef;
  readonly file: string;
  readonly field: "credit" | "licence" | "sources";
  readonly words: string;
  readonly name: string;
  readonly of: string | null;
  readonly rule: string;
}

/** Whether a field's words say something (not missing, not blank). */
const said = (s: string | undefined) => s !== undefined && s.trim() !== "";

/** Why the skin may not be exported: a finding per field; none: it may. */
export function exportFindings(doc: SkinDoc): ExportFinding[] {
  const out: ExportFinding[] = [];
  const looks = doc.manifest.looks;
  const several = looks.filter((l) => l.kind === "picture").length > 1;
  const list = EXPORT_LICENCES.join(", ");
  looks.forEach((l, look) => {
    if (l.kind !== "picture") return;
    l.views.forEach((v, view) => {
      const name = viewKey(v);
      const of = several ? l.id : null;
      const at = of === null ? `view \`${name}\`: ` : `view \`${name}\` of \`${of}\`: `;
      for (const { picture: p, light } of picturesOf(v)) {
        const whose = light === undefined ? "" : `the light \`${light}\`'s picture: `;
        const find = (field: ExportFinding["field"], why: string) => {
          const rule = whose + why;
          out.push({ view: { look, view }, file: p.file, field, words: at + rule, name, of, rule });
        };
        if (!said(p.credit)) find("credit", "`credit` is empty: say whose it is, with its year");
        const licence = p.licence?.trim();
        if (licence === undefined) {
          // a built-in skin's picture, as a duplicate brought it, is exported as its bytes on its publisher's terms
          if (doc.builtin.has(p.file)) continue;
          find(
            "licence",
            isPress(p)
              ? `a press picture is exported only in a built-in skin: give it a licence that allows redistribution, one of ${list}`
              : `no licence: give it one that allows redistribution, one of ${list}`,
          );
          continue;
        }
        if (!licenceAllowed(licence)) {
          find("licence", `\`${licence}\` is not one of the licences a picture is exported under: use one of ${list}`);
          continue;
        }
        if ((p.sources ?? []).length === 0) {
          find("sources", `under ${licence}: give at least one of its \`sources\`, where it was published`);
        }
      }
    });
  });
  return out;
}

/** The findings as lines: those saying the same of several views of a look joined ("views `front`, `back`: …"). */
export function exportLines(findings: readonly ExportFinding[]): string[] {
  const groups: { of: string | null; rule: string; names: string[] }[] = [];
  for (const f of findings) {
    const g = groups.find((x) => x.of === f.of && x.rule === f.rule);
    if (g === undefined) groups.push({ of: f.of, rule: f.rule, names: [f.name] });
    else if (!g.names.includes(f.name)) g.names.push(f.name);
  }
  return groups.map((g) => {
    const views = g.names.map((n) => `\`${n}\``).join(", ");
    const look = g.of === null ? "" : ` of \`${g.of}\``;
    return `${g.names.length === 1 ? "view" : "views"} ${views}${look}: ${g.rule}`;
  });
}

/** Every file the package's views and models name: each view's pictures and its original, each model look's model. */
export function filesNamed(manifest: Pick<Skin5Package, "looks">): Set<string> {
  const used = new Set<string>();
  for (const l of manifest.looks) {
    if (l.kind === "picture") {
      for (const v of l.views) {
        for (const f of pictureFiles(v)) used.add(f);
        if (v.picture.original !== undefined) used.add(v.picture.original.file);
      }
    } else if (l.kind === "model") {
      used.add(l.model.file);
    }
  }
  return used;
}

/** Each picture format's media type. */
export const MEDIA_TYPES: Readonly<Record<PictureFormat, string>> = {
  webp: "image/webp",
  png: "image/png",
  jpeg: "image/jpeg",
  svg: "image/svg+xml",
};

/** The largest picture a view takes, a side, pixels (a raster picture's, an SVG's `viewBox`'s). */
export const MAX_PICTURE_PX = SKIN5.maxSidePixels;

/** A picture file's format by its name's extension (or its media type): WebP, PNG, JPEG or an SVG drawing; none for
 *  any other. */
export function pictureFormatOf(name: string, type = ""): PictureFormat | undefined {
  const ext = /\.([a-z0-9]+)$/i.exec(name)?.[1]?.toLowerCase();
  if (ext === "webp" || type === "image/webp") return "webp";
  if (ext === "png" || type === "image/png") return "png";
  if (ext === "jpg" || ext === "jpeg" || type === "image/jpeg") return "jpeg";
  if (ext === "svg" || type === "image/svg+xml") return "svg";
  return undefined;
}

/** An SVG drawing's size by its root's `viewBox="0 0 W H"`, whole numbers from 1 to 16,384, or why not. */
export function svgViewBox(text: string): { readonly size: readonly [number, number] } | { readonly error: string } {
  const root = /<svg\b[^>]*>/i.exec(text)?.[0];
  if (root === undefined) return { error: "the file holds no <svg> element" };
  const box = /\bviewBox\s*=\s*["']([^"']*)["']/.exec(root)?.[1];
  if (box === undefined) return { error: 'the drawing gives no viewBox: its root needs viewBox="0 0 width height"' };
  const n = svgNumbers(box) ?? [];
  const [x, y, w, h] = n;
  const whole = (v: number | undefined): v is number =>
    v !== undefined && Number.isInteger(v) && v >= 1 && v <= MAX_PICTURE_PX;
  if (n.length !== 4 || x !== 0 || y !== 0 || !whole(w) || !whole(h)) {
    return {
      error: `the drawing's viewBox is "${box}": it is "0 0 width height", whole numbers from 1 to ${String(MAX_PICTURE_PX)}`,
    };
  }
  return { size: [w, h] };
}

/** The numbers of an SVG list as the core reads them (`1-2`, `.5.5` split too); undefined where one is not a number. */
function svgNumbers(s: string): number[] | undefined {
  const digit = (c: string) => c >= "0" && c <= "9";
  const out: number[] = [];
  let i = 0;
  for (;;) {
    while (i < s.length && " \t\n\f\r,".includes(s.charAt(i))) i++;
    if (i >= s.length) return out;
    const start = i;
    if (s.charAt(i) === "+" || s.charAt(i) === "-") i++;
    let [digits, point] = [false, false];
    while (i < s.length && (digit(s.charAt(i)) || (s.charAt(i) === "." && !point))) {
      digits ||= digit(s.charAt(i));
      point ||= s.charAt(i) === ".";
      i++;
    }
    if (!digits) return undefined;
    if (s.charAt(i) === "e" || s.charAt(i) === "E") {
      const save = i++;
      if (s.charAt(i) === "+" || s.charAt(i) === "-") i++;
      const exp = i;
      while (i < s.length && digit(s.charAt(i))) i++;
      if (i === exp) i = save;
    }
    const v = Number(s.slice(start, i));
    if (!Number.isFinite(v)) return undefined;
    out.push(v);
  }
}

/** A number as SVG writes it (`624`, `-0.5`, `.5`, `1e3`), where `t` is one. */
function svgNumber(t: string): number | undefined {
  if (t === "" || !/^[0-9+\-.eE]+$/.test(t)) return undefined;
  const v = Number(t);
  return Number.isFinite(v) ? v : undefined;
}

/** What to do where a drawing's root's width or height is not its viewBox's. */
const SIZE_FIX = "give the drawing a width and height equal to its viewBox";

/** An SVG drawing's size as a picture takes it: its root's `width` and `height` equal to its viewBox's (`624` or
 *  `624px`), or why not and the fix. */
export function svgSize(text: string): { readonly size: readonly [number, number] } | { readonly error: string } {
  const read = svgViewBox(text);
  if ("error" in read) return read;
  const [w, h] = read.size;
  const root = /<svg\b[^>]*>/i.exec(text)?.[0] ?? "";
  for (const [attr, want] of [
    ["width", w],
    ["height", h],
  ] as const) {
    const v = new RegExp(`\\s${attr}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`).exec(root);
    const given = v?.[1] ?? v?.[2];
    if (given === undefined) {
      return {
        error: `the drawing gives its root no \`${attr}\`: an SVG picture's width and height are its viewBox's, ${String(w)} and ${String(h)}; ${SIZE_FIX}`,
      };
    }
    const t = given.trim();
    if (svgNumber(t.endsWith("px") ? t.slice(0, -2) : t) !== want) {
      return {
        error: `the drawing gives its root the ${attr} \`${given}\`: an SVG picture's ${attr} is its viewBox's, ${String(want)} (or \`${String(want)}px\`); ${SIZE_FIX}`,
      };
    }
  }
  return read;
}

/** A free file name for a picture from `wanted`: ASCII letters, digits, `.`, `_` and `-`, at most 64 characters, its
 *  extension `format`'s in lower case. */
export function pictureFile(doc: SkinDoc, wanted: string, format?: PictureFormat): string {
  const dot = wanted.lastIndexOf(".");
  const [base, own] = dot > 0 ? [wanted.slice(0, dot), wanted.slice(dot + 1)] : [wanted, ""];
  const ext = format === undefined ? own.toLowerCase() : format === "jpeg" ? "jpg" : format;
  const stem =
    base
      .replace(/[^A-Za-z0-9._-]+/g, "-")
      .replace(/^[.-]+/, "")
      .slice(0, 52) || "picture";
  const held = filesNamed(doc.manifest);
  for (const f of doc.pictures.keys()) held.add(f);
  for (const f of doc.copies.keys()) held.add(f);
  for (let k = 1; ; k++) {
    const name = `${stem}${k === 1 ? "" : `-${String(k)}`}${ext === "" ? "" : `.${ext}`}`;
    if (!held.has(name)) return name;
  }
}

/** A file name for a new picture of the view `view` in `format`: the look's id and the view's key (`grey-front.svg`,
 *  `grey-front-open.webp`), as `pictureFile` makes it. */
export function newPictureFile(doc: SkinDoc, view: ViewRef, format: PictureFormat): string {
  const look = lookAt(doc, view.look);
  const v = viewAt(doc, view);
  return pictureFile(doc, `${look?.id ?? "look"}-${v === undefined ? "view" : viewKey(v)}`, format);
}

/** The rights a person gives a new picture: its credit, and its licence, sources and terms where given. */
export interface Rights {
  readonly credit: string;
  readonly licence?: string;
  readonly sources?: readonly Skin5Source[];
  readonly terms?: string;
}

/** The view `view`'s picture replaced by `file` with the rights given: the old picture's credit, terms, licence,
 *  sources, original and cutout are removed, so nothing of a press picture's is inherited. The shapes stay; a light's
 *  own picture, which lay over the old one, goes with it. */
export function replacePicture(
  doc: SkinDoc,
  view: ViewRef,
  file: string,
  picture: NewPicture,
  rights: Rights,
): SkinDoc {
  const v = viewAt(doc, view);
  if (v === undefined || lookAt(doc, view.look)?.kind !== "picture") {
    throw new Error(`the look ${String(view.look)} has no view ${String(view.view)}`);
  }
  const next: Skin5Picture = {
    file,
    credit: rights.credit,
    ...(rights.terms === undefined || rights.terms.trim() === "" ? {} : { terms: rights.terms }),
    ...(rights.licence === undefined || rights.licence.trim() === "" ? {} : { licence: rights.licence.trim() }),
    ...(rights.sources === undefined || rights.sources.length === 0
      ? {}
      : { sources: rights.sources.map((s) => ({ ...s })) }),
  };
  const at = ["looks", view.look, "views", view.view];
  let changed = setField(doc, [...at, "picture"], next);
  (v.lights ?? []).forEach((l, i) => {
    if (l.lit !== undefined) changed = setField(changed, [...at, "lights", i, "lit"], undefined);
  });
  const gone = [...pictureFiles(v), v.picture.original?.file].filter((f): f is string => f !== undefined && f !== file);
  const pictures = new Map(doc.pictures);
  for (const f of gone) pictures.delete(f);
  pictures.set(file, picture);
  const builtin = new Set(doc.builtin);
  for (const f of [...gone, file]) builtin.delete(f);
  // a copied picture replaced: its copy's name holds the new bytes now
  const copies = new Map(doc.copies);
  for (const f of [...gone, file]) copies.delete(f);
  return { ...changed, pictures, builtin, copies };
}

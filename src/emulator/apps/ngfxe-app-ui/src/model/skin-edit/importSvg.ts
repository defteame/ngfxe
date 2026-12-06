// SPDX-License-Identifier: MPL-2.0
// Outlines imported from an SVG drawing (`docs/formats/skin.md#outlines-from-svg`): the core's answer for
// a drawing, as the editor shows it and applies it. The core reads the SVG against the document as the editor holds it
// — its names, units, transforms and shapes, each ring checked — and answers with the manifest's canonical text, the
// import applied, and a row for each named shape: **replaced** or **added**, with its new outline (a ring, a screen's
// box); **left alone**; or **refused**, with the reason in words ("key-11: the RH-20 has no key 11", "key-4 crosses
// itself near (233.1, 512.4)"); and the shapes of no known kind, each by its element and line. Nothing links the skin to
// the SVG afterwards, and no mirror is involved.
//
// The editor shows the rows and the imported outlines over the view's own before anything changes (`importLines`),
// and applies the core's manifest as one change (`importedDoc`): the core's text is the import, so the page writes no
// outline of its own.

import type { Skin5Package, SkinSvgImported } from "@ngfxe/core";

import { notJson } from "../../shared/lib/text";
import {
  docOf,
  outlineOf,
  SCHEMA,
  shapesOf,
  type Box,
  type Outline,
  type Ring,
  type SkinDoc,
  type ViewRef,
} from "./document";

/** What the import does with a shape, as the editor's list groups it. */
export type ImportStatus = "replaced" | "added" | "left" | "refused";

/** A line of the editor's list: a shape's status, its name, the reason, and its new outline where it has one. */
export interface ImportLine {
  readonly status: ImportStatus;
  readonly name: string;
  readonly reason: string;
  readonly outline?: Outline;
}

/** A ring's JSON text read, where it reads as a list of points. */
function ringOf(text: string | null | undefined): Ring | undefined {
  if (text === null || text === undefined) return undefined;
  try {
    const v: unknown = JSON.parse(text);
    return Array.isArray(v) ? (v as Ring) : undefined;
  } catch {
    return undefined;
  }
}

/** The answer as the editor's list: each row by its status, its outline read; then each shape of no
 *  known kind, left alone. */
export function importLines(a: SkinSvgImported): ImportLine[] {
  const out: ImportLine[] = a.rows.map((r) => {
    const status: ImportStatus = r.outcome === "left_alone" ? "left" : r.outcome;
    const ring = ringOf(r.outline);
    const box: Box | undefined = r.rect ?? undefined;
    const outline: Outline | undefined =
      ring !== undefined ? { kind: "ring", ring } : box !== undefined ? { kind: "box", box } : undefined;
    return { status, name: r.name, reason: r.reason, ...(outline === undefined ? {} : { outline }) };
  });
  for (const u of a.unknown) {
    out.push({
      status: "left",
      name: u.name,
      reason: `a ${u.element} of no known kind (line ${String(u.line)})`,
    });
  }
  return out;
}

/** How many lines of each status the list holds. */
export function importCounts(lines: readonly ImportLine[]): Readonly<Record<ImportStatus, number>> {
  const out = { replaced: 0, added: 0, left: 0, refused: 0 };
  for (const l of lines) out[l.status] += 1;
  return out;
}

/** The outlines the import writes: what the preview draws over the view's own. */
export function importedOutlines(lines: readonly ImportLine[]): Outline[] {
  return lines.flatMap((l) =>
    (l.status === "replaced" || l.status === "added") && l.outline !== undefined ? [l.outline] : [],
  );
}

/** The view's own outlines the preview draws under the imported ones (its frame apart). */
export function currentOutlines(doc: SkinDoc, view: ViewRef): Outline[] {
  return shapesOf(doc, view).flatMap((r) => {
    if (r.kind === "frame") return [];
    const o = outlineOf(doc, r);
    return o === undefined ? [] : [o];
  });
}

/** The document with the import applied: the core's manifest in place of the document's, its new
 *  pictures and its built-in ones as they were; or why not, where the core's text is no manifest of this format. */
export function importedDoc(doc: SkinDoc, a: SkinSvgImported): SkinDoc | { readonly error: string } {
  let v: unknown;
  try {
    v = JSON.parse(a.manifest);
  } catch (e) {
    return { error: notJson("the import's manifest", e) };
  }
  const ok =
    typeof v === "object" &&
    v !== null &&
    (v as { schema?: unknown }).schema === SCHEMA &&
    Array.isArray((v as { looks?: unknown }).looks);
  return ok
    ? docOf(v as Skin5Package, doc.pictures, doc.builtin, doc.copies)
    : { error: `the import's manifest is not one of ${SCHEMA}` };
}

// SPDX-License-Identifier: MPL-2.0
// A view's outlines to and from an SVG drawing, through the core (`Core.skinImportSvg`, `Core.skinExportSvg`: the
// format's one reader, `docs/formats/skin.md#outlines-from-svg`): the view named as the core names
// it (`<look>/<side>[@<pose>]`), its picture's size in pixels (the drawing's units are held to it) as the session
// measured it (`./pictureSizes.ts`), the drawing read against the document as the editor holds it, and the view's
// outlines exported as a file to save.

import type { SkinSvgImported } from "@ngfxe/core";

import type { Core } from "../../core/types";
import { saveDownload } from "@ngfxe/host-web/download";
import { viewAt, type SkinDoc, type ViewRef } from "../../model/skin-edit/document";
import { viewKey } from "../../model/skin-edit/pictures";
import type { Size } from "./pictureSizes";
import { pictureSize } from "./shapes";

/** The view `view` as the core names it: its look's id, `/`, its side and poses (`grey/front@open`); none where the
 *  document has no such view. */
export function svgViewOf(doc: SkinDoc, view: ViewRef): string | undefined {
  const look = doc.manifest.looks[view.look];
  const v = viewAt(doc, view);
  return look === undefined || v === undefined ? undefined : `${look.id}/${viewKey(v)}`;
}

/** The view's picture's size in pixels: as the session measured it (`./pictureSizes.ts`), a picture
 *  the person added by its own (`./shapes.ts`'s `pictureSize`). */
function viewPictureSize(doc: SkinDoc, view: ViewRef, sizes: Readonly<Record<string, Size>>): [number, number] {
  const v = viewAt(doc, view);
  return v === undefined ? [0, 0] : pictureSize(doc, v, sizes);
}

/** A drawing read into the view `view` by the core: its answer, the manifest as the import leaves it and its list. */
export async function readSvg(
  core: Pick<Core, "skinImportSvg">,
  doc: SkinDoc,
  view: ViewRef,
  sizes: Readonly<Record<string, Size>>,
  svg: string,
): Promise<SkinSvgImported> {
  const name = svgViewOf(doc, view);
  if (name === undefined) throw new Error("this view has no picture: no outlines to import");
  return core.skinImportSvg(JSON.stringify(doc.manifest), name, svg, viewPictureSize(doc, view, sizes));
}

/** What an export of outlines did: the items the core left out, in its words (none: an empty list), and where the file
 *  went on a host with its own save dialog (null: the dialog cancelled, nothing saved); a browser's download says no
 *  `to`. */
export interface SvgExported {
  notes: readonly string[];
  to?: string | null;
}

/** The view's outlines exported as an SVG drawing and saved as a file (`<package>-<look>-<side>.svg`): a browser's
 *  download, or where the host's save dialog says (`asks`: `host_dialogs`, through `Core.saveText`). */
export async function exportSvg(
  core: Pick<Core, "skinExportSvg" | "saveText">,
  doc: SkinDoc,
  view: ViewRef,
  sizes: Readonly<Record<string, Size>>,
  asks = false,
): Promise<SvgExported> {
  const name = svgViewOf(doc, view);
  if (name === undefined) throw new Error("this view has no picture: no outlines to export");
  const out = await core.skinExportSvg(JSON.stringify(doc.manifest), name, viewPictureSize(doc, view, sizes));
  const file = `${doc.manifest.id}-${name.replace(/[/@+]/g, "-")}.svg`;
  if (asks && core.saveText) return { notes: out.notes, to: await core.saveText(file, out.svg) };
  saveDownload(file, new Blob([out.svg], { type: "image/svg+xml" }));
  return { notes: out.notes };
}

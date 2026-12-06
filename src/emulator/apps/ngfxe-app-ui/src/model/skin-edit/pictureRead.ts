// SPDX-License-Identifier: MPL-2.0
// A picture file picked by the person, read as a new picture of a skin: its format from its name and type (a photo,
// WebP, PNG or JPEG, or an SVG drawing), its bytes, and its size — a raster picture's pixels as the browser decodes it,
// an SVG's `viewBox` (one user unit a picture pixel, its root's width and height the viewBox's, as the core takes a
// picture on saving) — at most 16,384 a side; or why it is none, in words. The editor's dialogs that add or replace a
// picture read their file so (`../../features/skin-editor/pictureFile.ts`), and so does the Skins page's *New skin…*.

import type { NewPicture } from "./document";
import { MAX_PICTURE_PX, pictureFormatOf, svgSize } from "./pictures";

/** A raster picture's size in pixels, as the browser decodes it. */
export async function decodedSize(file: File): Promise<readonly [number, number]> {
  const bitmap = await createImageBitmap(file);
  const size = [bitmap.width, bitmap.height] as const;
  bitmap.close();
  return size;
}

/** The picture picked, read: its file's name, and the new picture; or why it is refused, in words. */
export type Picked =
  { readonly name: string; readonly picture: NewPicture } | { readonly name: string; readonly error: string };

/** The file `file` read as a new picture, or why it is none (`rasterSize`: how a photo's size is read). */
export async function pictureOf(
  file: File,
  rasterSize: (f: File) => Promise<readonly [number, number]> = decodedSize,
): Promise<Picked> {
  const format = pictureFormatOf(file.name, file.type);
  if (format === undefined)
    return { name: file.name, error: "a picture is a WebP, PNG or JPEG photo, or an SVG drawing" };
  const bytes = new Uint8Array(await file.arrayBuffer());
  let size: readonly [number, number];
  if (format === "svg") {
    const s = svgSize(new TextDecoder().decode(bytes));
    if ("error" in s) return { name: file.name, error: s.error };
    size = s.size;
  } else {
    try {
      size = await rasterSize(file);
    } catch {
      return { name: file.name, error: "the picture cannot be decoded" };
    }
    if (size[0] < 1 || size[1] < 1 || size[0] > MAX_PICTURE_PX || size[1] > MAX_PICTURE_PX) {
      return {
        name: file.name,
        error: `the picture is ${String(size[0])} × ${String(size[1])} pixels: at most ${String(MAX_PICTURE_PX)} per side`,
      };
    }
  }
  return { name: file.name, picture: { bytes, format, size } };
}

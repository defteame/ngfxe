// SPDX-License-Identifier: MPL-2.0
// The sizes of a package's pictures, in pixels, measured as they load: a package never writes them (they
// are its files'), and the outlines are drawn over the picture in its own pixels, so the canvas needs each picture's
// size before it draws a view — an SVG drawing's by its root's `viewBox` (a data URL's text read, else the file
// fetched), a raster picture's as the browser decodes it. A picture that does not load within its time is left out
// (the canvas then has no picture to put the outlines in register with). A draft's new pictures, read back, are read
// whole (`newPicturesOf`): their bytes, which its save brings again, and their sizes.

import type { NewPicture } from "../../model/skin-edit/document";
import { pictureFormatOf, svgViewBox } from "../../model/skin-edit/pictures";
import { dataUrlBytes, dataUrlText } from "../../shared/lib/dataUrl";
import { within } from "../../shared/lib/deadline";
import { loadImage } from "../../shared/lib/image";

/** How long a picture is waited for, milliseconds. */
export const MEASURE_MS = 15_000;

/** A picture's size, `[width, height]` in pixels. */
export type Size = readonly [number, number];

/** An SVG drawing's text's size by its `viewBox`, where it gives one. */
function svgTextSize(text: string): Size | undefined {
  const s = svgViewBox(text);
  return "size" in s ? [s.size[0], s.size[1]] : undefined;
}

/** Whether a picture at `url` named `file` is an SVG drawing. */
function isSvg(file: string, url: string): boolean {
  return /\.svg$/i.test(file) || url.startsWith("data:image/svg+xml");
}

/** A raster picture's size as the browser decodes it. */
async function decodedSize(url: string): Promise<Size | undefined> {
  const img = await loadImage(url);
  return img !== null && img.naturalWidth > 0 && img.naturalHeight > 0
    ? [img.naturalWidth, img.naturalHeight]
    : undefined;
}

/** One picture's size, none where it does not load in time. */
export async function measurePicture(file: string, url: string, ms = MEASURE_MS): Promise<Size | undefined> {
  if (isSvg(file, url)) {
    if (url.startsWith("data:")) {
      const text = dataUrlText(url);
      return text === null ? undefined : svgTextSize(text);
    }
    if (typeof fetch === "function") {
      const text = await within(
        fetch(url).then((r) => (r.ok ? r.text() : undefined)),
        ms,
        undefined,
      );
      return text === undefined ? undefined : svgTextSize(text);
    }
    return undefined;
  }
  return within(decodedSize(url), ms, undefined);
}

/** The sizes of the pictures `pictures` (their URLs by their files), each measured at once; those that do not load in
 *  time left out. */
export async function measurePictures(
  pictures: Readonly<Record<string, string>>,
  ms = MEASURE_MS,
): Promise<Readonly<Record<string, Size>>> {
  const out: Record<string, Size> = {};
  await Promise.all(
    Object.entries(pictures).map(async ([file, url]) => {
      const size = await measurePicture(file, url, ms);
      if (size !== undefined) out[file] = size;
    }),
  );
  return out;
}

/** The bytes at `url`: a data URL's its own, else fetched (an object URL's); none where they do not come in time. */
async function bytesAt(url: string, ms: number): Promise<Uint8Array | undefined> {
  if (url.startsWith("data:")) return dataUrlBytes(url) ?? undefined;
  if (typeof fetch !== "function") return undefined;
  return within(
    fetch(url).then(async (r) => (r.ok ? new Uint8Array(await r.arrayBuffer()) : undefined)),
    ms,
    undefined,
  );
}

/** The pictures `pictures` (their URLs by their files) read as new pictures: each one's bytes, its format
 *  by its name and its size; one of no format a view takes, or that does not read in time, left out. */
export async function newPicturesOf(
  pictures: Readonly<Record<string, string>>,
  ms = MEASURE_MS,
): Promise<Map<string, NewPicture>> {
  const out = new Map<string, NewPicture>();
  await Promise.all(
    Object.entries(pictures).map(async ([file, url]) => {
      const format = pictureFormatOf(file);
      if (format === undefined) return;
      const bytes = await bytesAt(url, ms);
      if (bytes === undefined) return;
      const size =
        format === "svg" ? svgTextSize(new TextDecoder().decode(bytes)) : await measurePicture(file, url, ms);
      if (size !== undefined) out.set(file, { bytes, format, size });
    }),
  );
  return out;
}

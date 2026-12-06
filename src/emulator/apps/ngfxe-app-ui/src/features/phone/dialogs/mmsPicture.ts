// SPDX-License-Identifier: MPL-2.0
// A picture for *Incoming multimedia message…*, fitted in the page before it goes to the core: drawn on a canvas
// within 640 × 480 (its shape kept), as a JPEG of quality 0.85 — then, while its octets are more than the core takes
// (`ngfxe_app_model::mms::PICTURE_MAX`, 290 KB), a lower quality, then a smaller size. The emulated operator's MMSC
// fits it to the phone after that (160 × 120, 30 KB), as a real one does; the page only keeps the message within what
// the core carries. The arithmetic is pure (`fitWithin`, `dataUrlOctets`, `fitPicture` with the drawing given), the
// drawing the browser's (`pictureOf`).

import { PICTURE_MAX } from "../../../model/messages/mms";
import { dataUrlParts } from "../../../shared/lib/dataUrl";

export { PICTURE_MAX };

/** The box a picture is drawn within before it is sent, pixels. */
export const PICTURE_BOX = { width: 640, height: 480 } as const;

/** The tries, in order: the JPEG's quality lowered at the size that fits the box, then the picture made smaller. */
export const ATTEMPTS: readonly { scale: number; quality: number }[] = [
  { scale: 1, quality: 0.85 },
  { scale: 1, quality: 0.7 },
  { scale: 1, quality: 0.55 },
  { scale: 0.75, quality: 0.55 },
  { scale: 0.5, quality: 0.55 },
  { scale: 0.35, quality: 0.5 },
  { scale: 0.25, quality: 0.5 },
];

/** A picture as it goes to the phone: its `data:` URL, its size and its octets. */
export interface Fitted {
  url: string;
  width: number;
  height: number;
  octets: number;
}

/** A picture `width` × `height` drawn within `box`, its shape kept: never larger than it is, at least a pixel each
 *  way (none for a picture with no size). */
export function fitWithin(
  width: number,
  height: number,
  box: { width: number; height: number } = PICTURE_BOX,
): { width: number; height: number } {
  if (!(width > 0 && height > 0)) return { width: 0, height: 0 };
  const s = Math.min(1, box.width / width, box.height / height);
  return { width: Math.max(1, Math.round(width * s)), height: Math.max(1, Math.round(height * s)) };
}

/** The octets a `data:` URL carries: its base64's (RFC 4648 §4, its padding not counted), else its text's length. */
export function dataUrlOctets(url: string): number {
  const p = dataUrlParts(url);
  if (p === null) return 0;
  if (!p.base64) return p.data.length;
  const pad = p.data.endsWith("==") ? 2 : p.data.endsWith("=") ? 1 : 0;
  return Math.floor((p.data.length * 3) / 4) - pad;
}

/** A picture `width` × `height` fitted to go (the module's head): `encode` draws it at a size and a JPEG quality and
 *  answers its `data:` URL; the first try whose octets are within `max` is the one — none, when even the last is not. */
export async function fitPicture(
  width: number,
  height: number,
  encode: (width: number, height: number, quality: number) => string | Promise<string>,
  max: number = PICTURE_MAX,
): Promise<Fitted | null> {
  const box = fitWithin(width, height);
  if (box.width === 0) return null;
  for (const a of ATTEMPTS) {
    const w = Math.max(1, Math.round(box.width * a.scale));
    const h = Math.max(1, Math.round(box.height * a.scale));
    const url = await encode(w, h, a.quality);
    const octets = dataUrlOctets(url);
    if (octets <= max) return { url, width: w, height: h, octets };
  }
  return null;
}

/** A picture file read by the browser: what a canvas draws, its size, and what to let go once drawn. */
interface Decoded {
  source: CanvasImageSource;
  width: number;
  height: number;
  close: () => void;
}

const UNREADABLE = "Not a readable picture";

async function decode(file: Blob): Promise<Decoded> {
  try {
    const b = await createImageBitmap(file);
    return {
      source: b,
      width: b.width,
      height: b.height,
      close: () => {
        b.close();
      },
    };
  } catch {
    // no bitmaps here, or a kind they do not take (an SVG): the page's own image element
  }
  const url = URL.createObjectURL(file);
  const img = new Image();
  try {
    img.src = url;
    await img.decode();
  } catch {
    URL.revokeObjectURL(url);
    throw new Error(UNREADABLE);
  }
  return {
    source: img,
    width: img.naturalWidth,
    height: img.naturalHeight,
    close: () => {
      URL.revokeObjectURL(url);
    },
  };
}

/** A picture file fitted to go (the module's head), drawn on white — a JPEG keeps no transparency; rejects with why,
 *  in words. */
export async function pictureOf(file: Blob): Promise<Fitted> {
  const image = await decode(file);
  try {
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Can't resize here");
    const fitted = await fitPicture(image.width, image.height, (w, h, quality) => {
      canvas.width = w;
      canvas.height = h;
      ctx.fillStyle = "#ffffff";
      ctx.fillRect(0, 0, w, h);
      ctx.drawImage(image.source, 0, 0, w, h);
      return canvas.toDataURL("image/jpeg", quality);
    });
    if (fitted === null) {
      throw new Error(image.width > 0 && image.height > 0 ? "Too large: choose another picture" : UNREADABLE);
    }
    return fitted;
  } finally {
    image.close();
  }
}

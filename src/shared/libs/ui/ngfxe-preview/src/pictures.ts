// SPDX-License-Identifier: MPL-2.0
// Pictures decoded by the page itself: JPEG, PNG, BMP and a GIF's first frame go to the browser's own decoder, for a
// preview and a thumbnail alike, and nothing of them is read here. What comes out is bounded (a frame's pixels, the time
// taken), and what cannot be shown is refused in a sentence. A host may give another decoder (`Decoder`) for the kinds
// the browser has none for; the page's is the one used where it gives none.

import type { Refused } from "./messages";
import type { FileKind } from "./types";

/** A picture's one frame as it is drawn, and how long it stands, ms (a still's 0). */
export interface Frame {
  image: ImageBitmap;
  ms: number;
}

/** A picture ready to draw. */
export interface Picture {
  width: number;
  height: number;
  frames: readonly Frame[];
  /** How often an animation runs (0: without end). */
  loops: number;
  /** A photo: shown edge to edge, with no ground of its own. */
  photo: boolean;
  /** It stands on a white ground, as the phone's light screen showed it: a picture with transparency, or of one bit. */
  ground: boolean;
  /** The file ends in the middle: the frames before it are shown. */
  cut: boolean;
}

/** Decodes a picture of a kind it knows (`null`: not this kind); rejects with a `PictureProblem`. */
export type Decoder = (kind: FileKind, bytes: Blob) => Promise<Picture> | null;

/** Why a picture is not shown, in a sentence. */
export class PictureProblem extends Error {}

/** The most pixels a frame may have. */
export const MAX_PIXELS = 16 * 1024 * 1024;
/** How long a picture may take, ms. */
export const MAX_MS = 5000;

export const TOO_SLOW = "This file took too long to show.";
export const TOO_LARGE = "This picture is too large to show.";
export const DAMAGED = "This picture can't be shown. It may be damaged.";
export const NO_PREVIEW = "No preview for this kind.";

const REFUSED: Record<Exclude<Refused, "failed">, string> = {
  kind: NO_PREVIEW,
  "too-large": TOO_LARGE,
  damaged: DAMAGED,
};

/** The sentence of a decoder's word for why it refused a file. */
export const refusedWords = (why: Refused): string => (why === "failed" ? DAMAGED : REFUSED[why]);

/** The kinds the browser decodes, and the type each is handed over as (the phone's names say nothing). */
const PAGE_TYPES: Partial<Record<FileKind, string>> = {
  jpeg: "image/jpeg",
  png: "image/png",
  gif: "image/gif",
  bmp: "image/bmp",
};

/** Whether the page decodes `kind` itself. */
export function pageDecodes(kind: FileKind): boolean {
  return PAGE_TYPES[kind] !== undefined;
}

/** `work`, or a refusal once it has taken too long; what comes later is let go (`late`). */
export async function inTime<T>(work: Promise<T>, late: (value: T) => void, ms = MAX_MS): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gaveUp = false;
  void work.then(
    (v) => {
      if (gaveUp) late(v);
    },
    () => undefined,
  );
  try {
    return await Promise.race([
      work,
      new Promise<never>((_, no) => {
        timer = setTimeout(() => {
          gaveUp = true;
          no(new PictureProblem(TOO_SLOW));
        }, ms);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

/** The side a picture is drawn at to look for transparency. */
const LOOK_PX = 128;

/** Whether a decoded picture lets its ground through anywhere (looked for at a small size; a photo never does). */
function seeThrough(image: ImageBitmap): boolean {
  const by = Math.min(1, LOOK_PX / Math.max(image.width, image.height));
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(image.width * by));
  c.height = Math.max(1, Math.round(image.height * by));
  const on = c.getContext("2d", { willReadFrequently: true });
  if (on === null) return false;
  on.drawImage(image, 0, 0, c.width, c.height);
  const { data } = on.getImageData(0, 0, c.width, c.height);
  for (let i = 3; i < data.length; i += 4) if ((data[i] ?? 255) < 250) return true;
  return false;
}

/** The page's own decoder. */
export const pageDecoder: Decoder = (kind, bytes) => {
  const type = PAGE_TYPES[kind];
  if (type === undefined) return null;
  return (async () => {
    let image: ImageBitmap;
    try {
      image = await inTime(createImageBitmap(new Blob([bytes], { type })), (late) => {
        late.close();
      });
    } catch (e) {
      if (e instanceof PictureProblem) throw e;
      throw new PictureProblem(DAMAGED);
    }
    if (image.width * image.height > MAX_PIXELS) {
      image.close();
      throw new PictureProblem(TOO_LARGE);
    }
    return {
      width: image.width,
      height: image.height,
      frames: [{ image, ms: 0 }],
      loops: 0,
      photo: kind === "jpeg",
      ground: kind !== "jpeg" && seeThrough(image),
      cut: false,
    };
  })();
};

/** Lets a picture's frames go. */
export function letGo(picture: Picture): void {
  for (const f of picture.frames) f.image.close();
}

/** Decodes with the host's decoder where it knows the kind, else the page's; rejects with a `PictureProblem`. */
export async function decode(kind: FileKind, bytes: Blob, host: Decoder | null = null): Promise<Picture> {
  const work = host?.(kind, bytes) ?? pageDecoder(kind, bytes);
  if (work === null) throw new PictureProblem(NO_PREVIEW);
  return work;
}

/** Whether `kind` is shown as a picture: the page's kinds, and those a host's decoder answers for (`more`). */
export function shownAsPicture(kind: FileKind, more: readonly FileKind[] = []): boolean {
  return pageDecodes(kind) || more.includes(kind);
}

/** How large a picture is drawn in a box, CSS pixels: whole steps of the screen's own pixels where it fits (crisp, at
 *  most `MAX_STEP` times), else shrunk to fit (smooth). A photo fills the box, smooth up to twice its size; past that it
 *  would only blur, and goes by whole steps too. `density`: the screen's pixels to a CSS pixel. */
export function fit(
  picture: { width: number; height: number; photo?: boolean },
  box: { width: number; height: number },
  density: number,
): { width: number; height: number; crisp: boolean } {
  const room = Math.min((box.width * density) / picture.width, (box.height * density) / picture.height);
  const step = Math.min(Math.floor(room), Math.round(MAX_STEP * density));
  const crisp = step >= 1 && !(picture.photo === true && room < SMOOTH * density);
  const by = (crisp ? step : room) / density;
  return { width: picture.width * by, height: picture.height * by, crisp };
}

/** How far a photo is enlarged smoothly. */
const SMOOTH = 2;

/** The most a small picture is enlarged. */
export const MAX_STEP = 8;

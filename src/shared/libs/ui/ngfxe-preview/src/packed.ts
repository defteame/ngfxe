// SPDX-License-Identifier: MPL-2.0
// Pictures a host decodes itself (a desktop program, whose page runs no module of its own): the host gives a picture as
// bytes (`ngfxe_media_image`'s `Picture::pack`), or refuses it with a word, and the page draws it. Where the host cannot,
// the page's own decoder is what is left.

import { WORKER_KINDS } from "./kinds";
import type { Refused } from "./messages";
import {
  pageDecoder,
  PictureProblem,
  refusedWords,
  NO_PREVIEW,
  type Decoder,
  type Frame,
  type Picture,
} from "./pictures";

/** The numbers before a picture's pixels: its width, height, loops, flags and how many frames. */
const HEAD = 5;

/** The picture packed in `bytes`. */
export async function unpack(bytes: ArrayBuffer): Promise<Picture> {
  const view = new DataView(bytes);
  const word = (i: number) => view.getUint32(i * 4, true);
  const [width, height, loops, flags, count] = [word(0), word(1), word(2), word(3), word(4)];
  const size = width * height * 4;
  const frames: Frame[] = [];
  for (let i = 0; i < count; i++) {
    const pixels = new Uint8ClampedArray(bytes, (HEAD + count) * 4 + i * size, size);
    frames.push({ image: await createImageBitmap(new ImageData(pixels, width, height)), ms: word(HEAD + i) });
  }
  return { width, height, loops, frames, photo: false, cut: (flags & 1) !== 0, ground: (flags & 2) !== 0 };
}

const REFUSED: readonly Refused[] = ["kind", "too-large", "damaged"];

/** A decoder over a host's: `packed` gives a file's picture, rejects with the word it was refused with, or is null for a
 *  file the host does not have. */
export function hostDecoder(packed: (bytes: Blob) => Promise<Blob> | null): Decoder {
  return (kind, bytes) => {
    const asked = WORKER_KINDS.includes(kind) ? packed(bytes) : null;
    if (asked === null) return null;
    return asked
      .then((b) => b.arrayBuffer())
      .then(unpack)
      .catch((e: unknown) => {
        const why = REFUSED.find((r) => e instanceof Error && e.message === r);
        if (why !== undefined) throw new PictureProblem(refusedWords(why));
        const left = pageDecoder(kind, bytes);
        if (left === null) throw new PictureProblem(NO_PREVIEW);
        return left;
      });
  };
}

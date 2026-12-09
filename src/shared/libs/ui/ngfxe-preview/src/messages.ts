// SPDX-License-Identifier: MPL-2.0
// What the page and the preview worker say to each other: the module once, then a file at a time.

import type { FileKind } from "./types";

/** The page to the worker: the module's bytes as it starts, then each file to decode. */
export type ToWorker = { type: "start"; module: ArrayBuffer } | { type: "decode"; kind: FileKind; bytes: ArrayBuffer };

/** Why the module refuses a file (`ngfxe_web_preview`'s words), or `failed`: the worker has no module, or it trapped. */
export type Refused = "kind" | "too-large" | "damaged" | "failed";

/** The worker's answer to a file: its picture, the frames' bitmaps transferred, or why there is none. */
export type FromWorker =
  | {
      type: "picture";
      width: number;
      height: number;
      loops: number;
      cut: boolean;
      ground: boolean;
      frames: { image: ImageBitmap; ms: number }[];
    }
  | { type: "refused"; why: Refused };

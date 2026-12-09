// SPDX-License-Identifier: MPL-2.0
// The decoders of the pictures the page has none for (`Core.pictures`): in a browser a worker of the page's own
// (`@ngfxe/preview/decoder`), started at the first one shown; on the desktop the core's host, whose files helper has the
// file already and is asked for its picture by its id.

import { hostDecoder, WORKER_KINDS } from "@ngfxe/preview";
import { browserDecoder } from "@ngfxe/preview/decoder";
import type { NgfxeCore } from "@ngfxe/core";

import type { Core } from "./types";

export function browserPictures(): NonNullable<Core["pictures"]> {
  return { kinds: WORKER_KINDS, decode: browserDecoder() };
}

/** The host's decoder, and the files' bytes as they are to be asked for, so that it knows whose each is. */
export function hostPictures(
  ng: Pick<NgfxeCore, "fileBytes" | "filePicture">,
): Required<Pick<Core, "pictures" | "fileBytes">> {
  const whose = new WeakMap<Blob, { key: string; id: string }>();
  return {
    fileBytes: async (key, id) => {
      const blob = await ng.fileBytes(key, id);
      whose.set(blob, { key, id });
      return blob;
    },
    pictures: {
      kinds: WORKER_KINDS,
      decode: hostDecoder((bytes) => {
        const f = whose.get(bytes);
        return f === undefined ? null : ng.filePicture(f.key, f.id);
      }),
    },
  };
}

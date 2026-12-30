// SPDX-License-Identifier: MPL-2.0
// A blob that gives no more than a block at once, for the tests: what Safari's engine does from 128 MiB on (it refuses
// the read with `NotReadableError`; 27.3 on macOS, measured), at a size a test's own files are over.

import { BLOCK } from "../src/blob-bytes.ts";

/** From now on every read of more than a block of a `Blob` or a `File` in this process is refused: the sizes refused,
 *  and the read as it was (a test's own), and an end to it. */
export function refuseLargeReads(): { refused: number[]; whole: (b: Blob) => Promise<ArrayBuffer>; end: () => void } {
  const read = Object.getOwnPropertyDescriptor(Blob.prototype, "arrayBuffer");
  if (read === undefined) throw new Error("a Blob without arrayBuffer()");
  const as = read.value as (this: Blob) => Promise<ArrayBuffer>;
  const refused: number[] = [];
  Object.defineProperty(Blob.prototype, "arrayBuffer", {
    ...read,
    value(this: Blob): Promise<ArrayBuffer> {
      if (this.size <= BLOCK) return as.call(this);
      refused.push(this.size);
      return Promise.reject(new DOMException("The I/O read operation failed.", "NotReadableError"));
    },
  });
  return {
    refused,
    whole: (b) => as.call(b),
    end: () => {
      Object.defineProperty(Blob.prototype, "arrayBuffer", read);
    },
  };
}

// SPDX-License-Identifier: MPL-2.0
// All the bytes of a blob, whatever its size: a memory card's file, an image or a firmware file a person picked.
// Safari's engine refuses to read 128 MiB or more at once (`NotReadableError`; 27.3 on macOS, measured), so a large one
// is read a block at a time, as the core reads its own (`whole`, ngfxe-app-shell's src/web/files.rs).

/** The most asked of a blob at once, bytes (the core's `BLOCK`). */
export const BLOCK = 1 << 20;

/** `b`'s bytes. */
export async function blobBytes(b: Blob): Promise<Uint8Array<ArrayBuffer>> {
  if (b.size <= BLOCK) return new Uint8Array(await b.arrayBuffer());
  const all = new Uint8Array(b.size);
  for (let at = 0; at < b.size; at += BLOCK) {
    all.set(new Uint8Array(await b.slice(at, at + BLOCK).arrayBuffer()), at);
  }
  return all;
}

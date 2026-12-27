// SPDX-License-Identifier: MPL-2.0
// One append to a file in the origin-private file system. The core reserves the file until the
// worker has released its handle. Only failure to open can be a reason to try again.

import { errorText } from "@ngfxe/host-web/text";

interface Handle {
  getSize(): number;
  write(bytes: Uint8Array<ArrayBuffer>, options: { at: number }): number;
  flush(): void;
  close(): void;
}

export interface Append {
  id: number;
  file: { createSyncAccessHandle(): Promise<Handle> };
  bytes: Uint8Array<ArrayBuffer>;
}

export interface Answer {
  id: number;
  error?: { message: string; opening: boolean; held: boolean };
}

/** The names of a refusal to open a file another context has open: the specification's, which Chrome gives, and
 *  WebKit's (the core's store, `store.rs`, knows the same two). */
const HELD = ["NoModificationAllowedError", "InvalidStateError"];

/** Keep the file handle referenced until the browser grants the request. Close even on a partial write. */
export async function append(request: Append): Promise<Answer> {
  const { id, bytes } = request;
  let opening = true;
  try {
    const handle = await request.file.createSyncAccessHandle();
    opening = false;
    try {
      const n = handle.write(bytes, { at: handle.getSize() });
      if (n !== bytes.length) throw new Error(`wrote ${n} of ${bytes.length} bytes (the origin's quota?)`);
      handle.flush();
    } finally {
      handle.close();
    }
    return { id };
  } catch (e) {
    const held = opening && e instanceof DOMException && HELD.includes(e.name);
    return { id, error: { message: errorText(e), opening, held } };
  }
}

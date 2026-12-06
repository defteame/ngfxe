// SPDX-License-Identifier: MPL-2.0
// The built-in sounds as the browser has them (./layer.ts): the sounds module by a dynamic import, which the app's
// bundler splits into its own chunk with its .wasm beside (`cargo xtask web` builds it into ../../wasm,
// src/emulator/apps/ngfxe-web-sounds), loaded the first time the machine asks for a decoding; the files from the sounds
// folder beside the page (`<base>/<file>`, the site's copy of `modules/ngfxe-assets/sounds/`), kept in the browser's
// private storage (OPFS) under their SHA-256. A file's answer that stalls (no headers, or no new byte, for the stall's
// time: ../worker/stall.ts) is aborted and asked once more; a second stall fails.

import { sha256Of } from "../worker/layer.ts";
import { STALL_MS, fetchWhole } from "../worker/stall.ts";
import type { LoadSounds, SoundFiles } from "./layer.ts";

/** Loads and instantiates the sounds module (fetching `ngfxe_web_sounds_bg.wasm` beside its glue). */
export const browserSounds: LoadSounds = async () => {
  const m = await import("../../wasm/ngfxe_web_sounds.js");
  await m.default();
  return m;
};

/** The folder the sounds are kept in, in the origin's private file system. */
const KEPT = "ngfxe-sounds";

async function keptDir(): Promise<FileSystemDirectoryHandle | null> {
  try {
    const root = await navigator.storage.getDirectory();
    return await root.getDirectoryHandle(KEPT, { create: true });
  } catch {
    // no private file system here (a scope or a browser without it): fetched each time
    return null;
  }
}

/** The files at `base` (an absolute URL ending in `/`), kept in OPFS; asked with `fetchFn` (the scope's own; a test's)
 *  within `stallMs` of silence. */
export function browserSoundFiles(
  base: string,
  fetchFn: typeof fetch = (input, init) => globalThis.fetch(input, init),
  stallMs: number = STALL_MS,
): SoundFiles {
  return {
    async kept(sha256) {
      const dir = await keptDir();
      if (dir === null) {
        return null;
      }
      try {
        const f = await (await dir.getFileHandle(sha256)).getFile();
        return new Uint8Array(await f.arrayBuffer());
      } catch {
        return null;
      }
    },
    async keep(sha256, bytes) {
      const dir = await keptDir();
      if (dir === null) {
        return;
      }
      const h = await dir.getFileHandle(sha256, { create: true });
      const w = await h.createWritable();
      try {
        await w.write(bytes as Uint8Array<ArrayBuffer>);
        await w.close();
      } catch (e) {
        // a write refused (a full storage): its swap file let go, the file as it was
        await w.abort().catch(() => undefined);
        throw e;
      }
    },
    async fetch(path) {
      const url = new URL(path, base);
      return fetchWhole(fetchFn, url.href, {}, stallMs, (r) => {
        if (!r.ok) {
          throw new Error(`${url.pathname}: ${r.status} ${r.statusText}`.trim());
        }
      });
    },
    // an insecure page's worker has no `crypto.subtle`: none
    sha256: (bytes) => sha256Of(bytes),
  };
}

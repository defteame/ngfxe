// SPDX-License-Identifier: MPL-2.0
// Whether phones' folders are gone from this browser's files, looked at by the page itself: a listing that could not
// read the files lists no phones either, and says nothing of it.

/** The part of a folder of the browser's files (`navigator.storage.getDirectory()`) the page looks at. */
export interface Folder {
  getDirectoryHandle(name: string): Promise<Folder>;
}

/** The top folder of this browser's files; null where it keeps none. */
async function browserFiles(): Promise<Folder | null> {
  const nav = (globalThis as { navigator?: { storage?: { getDirectory?: () => Promise<Folder> } } }).navigator;
  return (await nav?.storage?.getDirectory?.()) ?? null;
}

/** Whether every phone of `keys` (`phone:<folder>`, the core's `phones/<folder>`) has lost its folder. `false` where one
 *  is there, where the browser's files could not be read, and for a key that names no folder. */
export async function foldersGone(
  keys: readonly string[],
  files: () => Promise<Folder | null> = browserFiles,
): Promise<boolean> {
  try {
    const top = await files();
    if (top === null) return false;
    for (const key of keys) {
      if (!key.startsWith("phone:") || (await there(top, ["phones", key.slice("phone:".length)]))) return false;
    }
    return true;
  } catch {
    return false;
  }
}

/** Whether the folder at `path` is there; throws where the browser cannot say. */
async function there(top: Folder, path: readonly string[]): Promise<boolean> {
  try {
    let at = top;
    for (const name of path) at = await at.getDirectoryHandle(name);
    return true;
  } catch (e) {
    if (e instanceof DOMException && e.name === "NotFoundError") return false;
    throw e;
  }
}

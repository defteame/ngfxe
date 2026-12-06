// SPDX-License-Identifier: MPL-2.0
// Files for the core: the page hands the core `File` handles with their paths relative to what was picked or dropped,
// and never reads a byte itself. A folder picker (`<input type=file webkitdirectory>`) names each file's path; a drop
// needs its folders walked (`DataTransferItem.webkitGetAsEntry()`): `dropEntries` in the event, `walkEntries` after.

import { asError } from "@ngfxe/host-web/text";

import type { ImportFile } from "./api.ts";

/** A picker's or a list's files as the core takes them: each with its path (`webkitRelativePath`, else its name). */
export function importFiles(files: FileList | Iterable<File | ImportFile>): ImportFile[] {
  const out: ImportFile[] = [];
  for (const f of Array.from(files as Iterable<File | ImportFile>)) {
    if (typeof Blob !== "undefined" && f instanceof Blob) {
      const file = f;
      // a `Blob` that is no `File` has neither (what a caller without the types may hand in)
      const named = file as { webkitRelativePath?: string; name?: string };
      const rel = named.webkitRelativePath;
      out.push({ file, path: rel && rel.length > 0 ? rel : (named.name ?? "file") });
    } else {
      out.push(f as ImportFile);
    }
  }
  return out;
}

/** A callback API as a promise (an entry that cannot be read ends its walk instead of hanging it). */
function promised<T>(f: (ok: (v: T) => void, fail: (e: unknown) => void) => void): Promise<T> {
  return new Promise<T>((ok, fail) => {
    try {
      f(ok, fail);
    } catch (e) {
      fail(asError(e));
    }
  });
}

/** A dropped file with its path relative to the drop. */
export interface DroppedFile extends ImportFile {
  file: File;
}

/** The entries of a drop, taken while its event lasts (folders included); the loose files where there are none. */
export function dropEntries(dt: DataTransfer): { entries: FileSystemEntry[]; loose: DroppedFile[] } {
  const entries: FileSystemEntry[] = [];
  for (const item of Array.from(dt.items)) {
    if (item.kind !== "file") {
      continue;
    }
    const e = item.webkitGetAsEntry();
    if (e) {
      entries.push(e);
    }
  }
  return { entries, loose: entries.length > 0 ? [] : Array.from(dt.files, (file) => ({ file, path: file.name })) };
}

/** Every file under the dropped entries, with its path relative to the drop, in each folder's own order; an entry the
 *  browser will not read is left out. */
export async function walkEntries(entries: readonly FileSystemEntry[]): Promise<DroppedFile[]> {
  const out: DroppedFile[] = [];
  const todo = [...entries];
  for (let e = todo.shift(); e !== undefined; e = todo.shift()) {
    const path = e.fullPath.replace(/^\/+/, "");
    if (e.isFile) {
      const fe = e as FileSystemFileEntry;
      try {
        out.push({ file: await promised<File>((ok, fail) => fe.file(ok, fail)), path });
      } catch {
        // a file the browser will not read: left out
      }
    } else if (e.isDirectory) {
      const reader = (e as FileSystemDirectoryEntry).createReader();
      for (;;) {
        let batch: FileSystemEntry[];
        try {
          batch = await promised<FileSystemEntry[]>((ok, fail) => reader.readEntries(ok, fail));
        } catch {
          break;
        }
        if (batch.length === 0) {
          break;
        }
        todo.push(...batch);
      }
    }
  }
  return out;
}

/** A drop's files, its folders walked (`webkitGetAsEntry`): the items taken within the `drop` event, walked after. */
export async function filesOfDrop(dt: DataTransfer): Promise<DroppedFile[]> {
  const { entries, loose } = dropEntries(dt);
  return entries.length === 0 ? loose : walkEntries(entries);
}

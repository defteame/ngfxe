// SPDX-License-Identifier: MPL-2.0
// The browser's count of the origin's file system put right, as the core's worker starts (./worker-run.ts), where an
// earlier core left it below zero: Chrome never counts what a synchronous access handle writes, yet took each removed
// file's size off (the store and the download parts now empty a file through its handle first), and it reads a count
// below zero back, after a restart, as 2^32 plus it: nearly 4 GiB with nothing there (`[C]` Chrome 153 and 158).
//
// Nothing is removed to mend it. Where the count stands between 2^31 and 2^32 and far above every file there is, the
// missing bytes (2^32 less the count, the built-in sounds' bytes, which the count holds rightly, and a mebibyte to
// spare) are written into a file of its own through a writable, which the count takes in, then the file is emptied
// through its handle, which the count leaves as it is, and removed, which takes nothing off. The count is then a
// mebibyte above the sounds; the browser shows it after its next restart, and until then an empty file says it was
// mended, so a page loaded meanwhile does not mend it again. One tab at a time (a Web Lock); a file left by a repair
// cut off is emptied and removed the same way. Elsewhere (no `usageDetails`, no handles) nothing.

/** The file a repair writes, at the top of the origin's file system. */
export const REPAIR_FILE = "ngfxe-count-repair";
/** An empty file that says the count was mended: until the browser restarts it still shows the old count, which must not
 *  be mended twice. Removed once the count holds. */
export const MENDED_FILE = "ngfxe-count-mended";
/** The built-in sounds' folder (./sounds/load.ts): written through writable streams, so counted. */
const SOUNDS = "ngfxe-sounds";
/** 2^32: a count below zero reads back just under it. */
const WRAP = 2 ** 32;
/** How far the count may stand above the files there before it is taken for one below zero, bytes. */
const GAP = 64 * 1024 * 1024;
/** What the repair leaves the count above the sounds, bytes: a margin for what this session writes meanwhile. */
const SPARE = 1024 * 1024;
/** The bytes written at a time. */
const CHUNK = 8 * 1024 * 1024;

interface SyncHandle {
  truncate(n: number): void;
  flush(): void;
  close(): void;
}
interface Writable {
  write(b: Uint8Array): Promise<void>;
  close(): Promise<void>;
  abort(): Promise<void>;
}
interface FileH {
  readonly kind: "file";
  readonly name: string;
  getFile(): Promise<{ size: number }>;
  createWritable?(): Promise<Writable>;
  createSyncAccessHandle?(): Promise<SyncHandle>;
}
interface DirH {
  readonly kind: "directory";
  readonly name: string;
  values(): AsyncIterable<FileH | DirH>;
  getFileHandle(name: string, o?: { create?: boolean }): Promise<FileH>;
  removeEntry(name: string): Promise<void>;
}
interface Scope {
  navigator?: {
    storage?: {
      estimate?: () => Promise<{ usage?: number; quota?: number; usageDetails?: Record<string, number> }>;
      getDirectory?: () => Promise<unknown>;
    };
    locks?: {
      request(name: string, o: { ifAvailable: boolean }, f: (l: unknown) => Promise<unknown>): Promise<unknown>;
    };
  };
}

/** The bytes of every file under `d`, and of those in the sounds' folder at its top. */
async function sizes(d: DirH, top = true): Promise<{ all: number; sounds: number }> {
  let all = 0;
  let sounds = 0;
  for await (const h of d.values()) {
    const n =
      h.kind === "directory"
        ? (await sizes(h, false)).all
        : await h.getFile().then(
            (f) => f.size,
            () => 0,
          );
    all += n;
    if (top && h.name === SOUNDS) sounds += n;
  }
  return { all, sounds };
}

/** Empties `name` at `root` through its handle and removes it (taking nothing off the count): the bytes it held. */
async function emptyAndRemove(root: DirH, name: string): Promise<number> {
  const f = await root.getFileHandle(name);
  const size = (await f.getFile()).size;
  const h = await f.createSyncAccessHandle?.();
  if (!h) return 0;
  h.truncate(0);
  h.flush();
  h.close();
  await root.removeEntry(name);
  return size;
}

/** Whether `name` is at `root`. */
function has(root: DirH, name: string): Promise<boolean> {
  return root.getFileHandle(name).then(
    () => true,
    () => false,
  );
}

/** What the count needs adding (module head), or null where it holds: from the count of the file system (`fs`), every
 *  file's bytes there (`all`) and the sounds' (`sounds`). */
export function missing(fs: number, all: number, sounds: number): number | null {
  if (fs <= WRAP / 2 || fs >= WRAP || fs - all <= GAP) return null;
  return WRAP - fs + sounds + SPARE;
}

/** Puts the count right where it went below zero (module head): the bytes added, 0 where nothing needed it, null
 *  where this scope cannot (or another tab is at it). Never throws. */
export async function mendCount(scope: Scope = globalThis): Promise<number | null> {
  try {
    const st = scope.navigator?.storage;
    if (!st?.estimate || !st.getDirectory) return null;
    // the count read first, before this session's core writes anything (what it grows meanwhile would hide in it)
    const e = await st.estimate();
    const fs = e.usageDetails?.fileSystem;
    if (fs === undefined) return null;
    const run = async (): Promise<number | null> => {
      const root = (await st.getDirectory?.()) as DirH;
      // a repair cut off after its write: its bytes are counted already, so its file goes without taking them off, and
      // the count is mended
      const cut = await emptyAndRemove(root, REPAIR_FILE).catch(() => 0);
      if (cut > 0) await root.getFileHandle(MENDED_FILE, { create: true });
      if (missing(fs, 0, 0) === null) {
        // the count holds (the browser restarted since it was mended): the mark goes
        await root.removeEntry(MENDED_FILE).catch(() => undefined);
        return 0;
      }
      // mended already: the browser shows it after its next restart
      if (await has(root, MENDED_FILE)) return 0;
      const { all, sounds } = await sizes(root);
      const add = missing(fs, all, sounds);
      if (add === null) return 0;
      if (e.quota !== undefined && (e.usage ?? 0) + add > e.quota) return null;
      const f = await root.getFileHandle(REPAIR_FILE, { create: true });
      const w = await f.createWritable?.();
      if (!w) return null;
      try {
        const zero = new Uint8Array(CHUNK);
        for (let done = 0; done < add; done += CHUNK) await w.write(zero.subarray(0, Math.min(CHUNK, add - done)));
        await w.close();
      } catch {
        await w.abort().catch(() => undefined);
        await root.removeEntry(REPAIR_FILE).catch(() => undefined);
        return null;
      }
      await emptyAndRemove(root, REPAIR_FILE);
      await root.getFileHandle(MENDED_FILE, { create: true });
      return add;
    };
    const locks = scope.navigator?.locks;
    if (!locks) return await run();
    // one tab at a time: another at it, this one leaves it
    return (await locks.request("ngfxe-count-repair", { ifAvailable: true }, (l) =>
      l === null ? Promise.resolve(null) : run(),
    )) as number | null;
  } catch {
    return null;
  }
}

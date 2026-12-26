// SPDX-License-Identifier: MPL-2.0
// Where a pre-built image's file waits while it comes down: the core's own folder of the origin-private file system
// (`ngfxe/dies/.partial/<id>.nor.gz.part`, beside the dies the core keeps under its storage root `ngfxe/`), written
// chunk by chunk through a synchronous access handle (a dedicated worker's), so a tab closed mid-download leaves what
// came and the next download resumes it. Without such handles (Node, an engine without them, a page that is not a
// secure context), memory: what came lasts as long as the worker. The dies themselves never pass here: they are
// installed through the core's `import` (./layer.ts).

/** An open partial file. */
export interface PartialFile {
  /** Its size, bytes. */
  size(): number;
  /** Writes `bytes` at `at`. */
  write(at: number, bytes: Uint8Array): void;
  /** Cuts it to `n` bytes. */
  truncate(n: number): void;
  /** What it holds. */
  readAll(): Uint8Array;
  /** Lets it go (flushed first). */
  close(): Promise<void>;
}

/** Where partial files are kept. */
export interface Partials {
  /** For people: `OPFS`, `memory`. */
  readonly kind: string;
  /** A file by its path below the core's root (`dies/.partial/x.nor.gz.part`), made when missing. */
  open(path: string): Promise<PartialFile>;
  /** Removes a file (none: nothing). */
  remove(path: string): Promise<void>;
}

/** The synchronous access handle's calls this uses (a dedicated worker's `FileSystemSyncAccessHandle`). */
interface SyncHandle {
  getSize(): number;
  write(buffer: Uint8Array, options: { at: number }): number;
  read(buffer: Uint8Array, options: { at: number }): number;
  truncate(n: number): void;
  flush(): void;
  close(): void;
}

interface FileHandle {
  createSyncAccessHandle?(): Promise<SyncHandle>;
  getFile(): Promise<unknown>;
}

interface DirHandle {
  getDirectoryHandle(name: string, options?: { create?: boolean }): Promise<DirHandle>;
  getFileHandle(name: string, options?: { create?: boolean }): Promise<FileHandle>;
  removeEntry(name: string): Promise<void>;
}

/** The core's storage root in the origin-private file system (`store.rs`'s `ROOT`). */
const ROOT = "ngfxe";

const split = (path: string): string[] => path.split("/").filter((p) => p !== "");

class OpfsPartials implements Partials {
  readonly kind = "OPFS";
  private readonly root: DirHandle;

  constructor(root: DirHandle) {
    this.root = root;
  }

  private async dir(parts: string[], create: boolean): Promise<DirHandle> {
    let d = this.root;
    for (const p of parts) {
      d = await d.getDirectoryHandle(p, { create });
    }
    return d;
  }

  async open(path: string): Promise<PartialFile> {
    const parts = split(path);
    const name = parts.pop() ?? "";
    const fh = await (await this.dir(parts, true)).getFileHandle(name, { create: true });
    if (!fh.createSyncAccessHandle) {
      throw new Error("no synchronous access handles here");
    }
    const h = await fh.createSyncAccessHandle();
    // `fh` stays referenced while its request waits and its access handle is open — `close` below names it, so it lives
    // in this function's context from the start, not in a register the wait may drop: a request whose file handle is
    // collected before the answer may never be answered, and the download would wait for good (measured in Chrome 153;
    // the web core keeps its own the same way)
    return {
      size: () => h.getSize(),
      write: (at, bytes) => {
        let done = 0;
        while (done < bytes.length) {
          const n = h.write(bytes.subarray(done), { at: at + done });
          if (n <= 0) {
            throw new Error("the browser's storage took no more bytes (is it full?)");
          }
          done += n;
        }
      },
      truncate: (n) => h.truncate(n),
      readAll: () => {
        const out = new Uint8Array(h.getSize());
        let done = 0;
        while (done < out.length) {
          const n = h.read(out.subarray(done), { at: done });
          if (n <= 0) {
            break;
          }
          done += n;
        }
        return out.subarray(0, done);
      },
      // Chrome never comes back from closing a file it has deleted meanwhile (a full disk, the site's data cleared): it
      // is asked for the file first, and one that is gone is left as it is (the web core does the same)
      close: async () => {
        h.flush();
        const gone = await fh.getFile().then(
          () => false,
          (e: unknown) => (e as { name?: string } | null)?.name === "NotFoundError",
        );
        if (!gone) h.close();
      },
    };
  }

  /** Empties the file through its own handle, then removes it. Chrome never counts the bytes a synchronous access
   *  handle writes in the usage it keeps, yet subtracts a file's size when it is removed: a part removed whole leaves
   *  that usage below zero, read back after a restart as nearly 4 GiB (the core's store, `store.rs`, does the same). */
  async remove(path: string): Promise<void> {
    const parts = split(path);
    const name = parts.pop() ?? "";
    let dir: DirHandle;
    try {
      dir = await this.dir(parts, false);
      await dir.getFileHandle(name);
      const f = await this.open(path);
      f.truncate(0);
      await f.close();
    } catch {
      // gone already, or held elsewhere (its removal would be refused alike)
      return;
    }
    for (let left = 40; ; left--) {
      try {
        await dir.removeEntry(name);
        return;
      } catch (e) {
        // refused a moment after the handle was let go: asked again
        if ((e as { name?: string } | null)?.name !== "NoModificationAllowedError" || left === 0) return;
        await new Promise((ok) => setTimeout(ok, 25));
      }
    }
  }
}

/** Whether a synchronous handle opens at `root` (a worker of a secure context), tried on a scratch file, as the core's
 *  storage tries. The file is this worker's own: under a name all tabs share, one tab removes the file another is
 *  opening. It is among the core's temporaries (`store.rs`'s `WRITING`), so one a closed page left goes at a later
 *  start. */
async function opensAt(root: DirHandle, p: OpfsPartials): Promise<boolean> {
  const folder = ".writing";
  const name = `${Date.now().toString(16)}-${Math.floor(Math.random() * 2 ** 32).toString(16)}-part`;
  try {
    const f = await p.open(`${folder}/${name}`);
    await f.close();
    await p.remove(`${folder}/${name}`);
    return true;
  } catch {
    // the file is made by then, and empty: removed as it is, since no handle opens to empty it through
    await root
      .getDirectoryHandle(folder)
      .then((d) => d.removeEntry(name))
      .catch(() => undefined);
    return false;
  }
}

class MemoryPartials implements Partials {
  readonly kind = "memory";
  private readonly files = new Map<string, Uint8Array>();

  open(path: string): Promise<PartialFile> {
    const key = split(path).join("/");
    const get = () => this.files.get(key) ?? new Uint8Array(0);
    const put = (b: Uint8Array) => this.files.set(key, b);
    put(get());
    return Promise.resolve({
      size: () => get().length,
      write: (at, bytes) => {
        const old = get();
        const end = Math.max(old.length, at + bytes.length);
        const next = end > old.length ? new Uint8Array(end) : old;
        if (next !== old) {
          next.set(old);
        }
        next.set(bytes, at);
        put(next);
      },
      truncate: (n) => put(get().slice(0, n)),
      readAll: () => get().slice(),
      close: () => Promise.resolve(),
    });
  }

  remove(path: string): Promise<void> {
    this.files.delete(split(path).join("/"));
    return Promise.resolve();
  }
}

/** Partial files in memory. */
export function memoryPartials(): Partials {
  return new MemoryPartials();
}

/** Partial files in the origin-private file system when a synchronous handle opens here, else in memory. */
export async function partials(): Promise<Partials> {
  const storage = (globalThis as { navigator?: { storage?: { getDirectory?: () => Promise<unknown> } } }).navigator
    ?.storage;
  if (storage?.getDirectory) {
    try {
      const top = (await storage.getDirectory()) as DirHandle;
      const root = await top.getDirectoryHandle(ROOT, { create: true });
      const p = new OpfsPartials(root);
      if (await opensAt(root, p)) return p;
    } catch {
      // no file system here: memory
    }
  }
  return new MemoryPartials();
}

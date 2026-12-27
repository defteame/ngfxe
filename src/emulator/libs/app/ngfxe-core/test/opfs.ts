// SPDX-License-Identifier: MPL-2.0
// An origin-private file system for Node: the part of the File System Standard the web core uses (its `store`:
// directories, files, synchronous access handles), in memory, with the browsers' locking rule and timing — so the
// core's storage discipline is testable where there is no browser.
//
// The rule, as Chrome 153 keeps it in a dedicated worker ([C], measured): a file has at most one open access handle.
// Of two `createSyncAccessHandle()` requests in flight at once, one is refused with `NoModificationAllowedError`
// ("Access Handles cannot be created if there is another open Access Handle or Writable stream associated with the
// same file"), even when the other is closed as soon as it arrives; a request after `close()` never is: `close()` lets
// go at once. `removeEntry()` of a file with an open handle is refused the same way. The timing: a request is taken on
// a later turn of the event loop (the storage thread's), granted or refused there, and answered on the turn after,
// the window in which a second request for the same file meets the first's lock. A request whose
// `FileSystemFileHandle` is collected before its answer is never answered ([C], Chrome 153: with the file handle let
// go at once, a request stayed unanswered for good; with it kept, none did): here the request holds the file, not its
// handle, and a `FinalizationRegistry` loses it when the handle is collected (run Node with `--expose-gc` and collect
// often to see it).
//
// A file moves as Chrome 153 moves one (`FileSystemFileHandle.move`, [C] measured: over a file that exists, from another
// folder; refused while it or the file it replaces has an access handle open) — how the core writes a whole file.
//
// It keeps the usage Chrome keeps for the origin across restarts as Chrome 153 and 158 keep it ([C], measured): a write
// or a truncation through an access handle never changes it, yet a file removed, or replaced by a move, takes its size
// off. A file written through a handle and removed whole leaves it below zero, which Chrome reads back after a restart
// as nearly 4 GiB (the tally's `saved`). A writable (`createWritable`) is counted: its `close()` takes the new size in
// and the old one off; its `abort()` changes nothing ([C] measured). `estimate()` reads the count as Chrome reads it back
// after a restart: below zero, 2^32 plus it.
//
// `installOpfs()` puts it where the core looks (`navigator.storage.getDirectory()`, and the handle classes as globals
// for wasm-bindgen's `instanceof` checks) and returns its tally: every handle opened, every refusal (the measure of a
// core that asks for two handles on one file), every request lost (of a core that lets a file handle go too soon).
// Given `refuse`, it refuses the writes it names, as a browser whose storage is full does (`QuotaExceededError`): a
// move over a file (the last step of the core's whole-file write), or a write through an access handle, named by its
// path and bytes (a temporary's: Chrome refuses a full storage's write there, before any move; or the file's own, which
// the core writes in place when the move is refused), leaving the file as it was. Given `hold`, it never answers the
// requests it names (a folder or a file looked up, a file's access handle or its `File`, a folder's listing, a move),
// as a browser whose storage has stopped answering: how a test holds back a stage of the core's work; each request held
// is in the tally. Given `slow`, a move or a file's access handle is answered only after the time it names, or once the
// promise it gives settles (a storage slow to answer), and given `slowLookup`, so is a file's look-up. Given
// `unreadable`, a file it names is there and gives neither an access handle nor its bytes, and with `"lookup"` is not
// even looked up (`NotReadableError`, `UnknownError`: a storage that fails for a moment). With `webkit` it is WebKit's
// in two things, as its source has them (`FileSystemStorageHandle`, read 26 December 2026): a second access handle is
// refused with `InvalidStateError`, and a file moves over one that has a handle open, which goes on with the file it
// opened. Two cores on one stand-in are two tabs of one browser: what `getDirectory()` gives belongs to the tab named
// last (`asTab`), every request says whose it is, and `changed` is told of each change and its tab. `bytesRead` is told
// of each read through an access handle. `askedOpen` answers for the `File` of a file that has an access handle open:
// it is given once that settles, and what it throws is the browser's refusal.
//
// `clearOpfs()` deletes the whole of it with files open, as Chrome does when the disk is full or a person clears the
// site's data ([C], Chrome 159, measured): what is open can still be read and written, no folder or file asked of the
// folders given before is found, and `close()` of an open file never comes back. A test's `close()` has to, so it says
// so in the tally (`stuck`).

/** What the stand-in saw. */
export interface OpfsTally {
  /** Access handles opened. */
  opened: number;
  /** Access handles asked for while another was open on the same file: the file and the refusal. */
  refused: { path: string; error: string }[];
  /** Entries whose removal was refused because a handle was open under them. */
  removeRefused: string[];
  /** Requests lost: their file handle collected before the answer (never answered). */
  lost: string[];
  /** Writes refused (`installOpfs`'s `refuse`): the file's path (a move's, the file it would replace). */
  writesRefused: string[];
  /** Requests never answered (`installOpfs`'s `hold`): what was asked and its path (a move's, where to). */
  held: string[];
  /** Files closed after the browser had deleted them: Chrome never comes back from such a `close()`. */
  stuck: string[];
  /** The usage Chrome keeps for the origin, bytes (module head): below zero when a file written through a handle was
   *  removed or replaced whole. */
  saved: number;
}

/** A request of the stand-in's, by what it asks (`installOpfs`'s `hold`): a folder looked up, a file looked up, a
 *  file's access handle, a file's `File`, a folder's listing (each entry asked for), a file moved. */
export type OpfsRequest = "folder" | "file" | "handle" | "read" | "list" | "move";

/** A change of the stand-in's (`installOpfs`'s `changed`): bytes written through a handle, a file cut through one, a
 *  file moved (its path where it went), a file or a folder removed, a writable closed. */
export type OpfsChange = "write" | "truncate" | "move" | "remove" | "writable";

/** What a browser whose storage is full says of a write ([C], Chrome). */
const QUOTA = "The operation failed because it would cause the application to exceed its storage quota.";

/** The writes the stand-in refuses (`installOpfs`): by the file's path from the root, and the bytes for a write through
 *  an access handle (none for a move). */
let refuseWrite: (path: string, bytes?: Uint8Array) => boolean = () => false;

/** The tab the next root folder handed out belongs to (`asTab`). */
let nextTab = "";

/** Told of every change of a file or a folder, once it is made (`installOpfs`'s `changed`). */
let changed: (tab: string, what: OpfsChange, path: string) => void = () => undefined;

/** Told of every read through an access handle, by the path and how many bytes (`installOpfs`'s `bytesRead`). */
let bytesRead: (path: string, bytes: number) => void = () => undefined;

/** Answers for the `File` of a file with an access handle open (`installOpfs`'s `askedOpen`), by the path. */
let askedOpen: (path: string, tab: string) => Promise<void> = () => Promise.resolve();

/** The requests the stand-in never answers (`installOpfs`): by the path from the root and what is asked. */
let holdRequest: (path: string, what: OpfsRequest, tab: string) => boolean = () => false;

/** When a slow storage answers: after so many ms, or once this settles. */
type Late = number | Promise<unknown>;

/** Waits for a slow answer. */
const lateness = (late: Late): Promise<unknown> =>
  typeof late === "number" ? new Promise((ok) => setTimeout(ok, late)) : late;

/** When the stand-in answers a move or an access handle (`installOpfs`'s `slow`), by the path (a move's, where to). */
let slowRequest: (path: string, what: "move" | "handle", tab: string) => Late = () => 0;

/** When the stand-in answers a file's look-up (`installOpfs`'s `slowLookup`), by the path and whether it is to be made. */
let slowLook: (path: string, create: boolean, tab: string) => Late = () => 0;

/** The files that do not read (`installOpfs`'s `unreadable`): by the path from the root, and whether it is the lookup. */
let unread: (path: string, lookup: boolean, tab: string) => boolean = () => false;

/** What a file that does not read answers, or its lookup. */
function checkRead(path: string, lookup: boolean, tab: string): void {
  if (unread(path, lookup, tab)) {
    throw lookup
      ? new DOMException("An unknown error occurred.", "UnknownError")
      : new DOMException("The requested file could not be read.", "NotReadableError");
  }
}

/** Whether `hold` names this request (then noted in the tally, and never answered). */
function held(tally: OpfsTally, path: string, what: OpfsRequest, tab: string): boolean {
  if (!holdRequest(path, what, tab)) {
    return false;
  }
  tally.held.push(`${what} ${path}`);
  return true;
}

/** An answer that never comes. */
const never = <T>(): Promise<T> => new Promise<T>(() => undefined);

/** One turn of the event loop later (the storage thread's). */
const turn = (): Promise<void> => new Promise((ok) => setImmediate(ok));

/** `b` with its bytes, and those of its parts, given on a later turn of the event loop, as a browser gives them. Node
 *  gives them on the same turn: a core that reads a file a part at a time would take no message between two of them. */
function readLater<B extends Blob>(b: B): B {
  const bytes = b.arrayBuffer.bind(b);
  const part = b.slice.bind(b);
  return Object.assign(b, {
    arrayBuffer: async () => {
      await turn();
      return bytes();
    },
    slice: (from?: number, to?: number, type?: string) => readLater(part(from, to, type)),
  });
}

const LOCKED =
  "Failed to execute 'createSyncAccessHandle' on 'FileSystemFileHandle': Access Handles cannot be created if there is " +
  "another open Access Handle or Writable stream associated with the same file.";

/** Whether it answers as WebKit's storage does (`installOpfs`'s `webkit`). */
let asWebkit = false;

class FileNode {
  data = new Uint8Array(0);
  size = 0;
  /** When it was last written (`Date.now()`). */
  modified = Date.now();
  /** The open access handle, if any. */
  handle: FileSystemSyncAccessHandle | null = null;
  /** Detached from its folder (removed). */
  gone = false;
}

class DirNode {
  readonly entries = new Map<string, FileNode | DirNode>();
  gone = false;
}

function locked(n: FileNode | DirNode): boolean {
  if (n instanceof FileNode) {
    return n.handle !== null;
  }
  return [...n.entries.values()].some(locked);
}

function detach(n: FileNode | DirNode): void {
  n.gone = true;
  if (n instanceof DirNode) {
    n.entries.forEach(detach);
  }
}

/** The bytes of every file at `n` (a file, or a folder and all in it). */
function sizeOf(n: FileNode | DirNode): number {
  if (n instanceof FileNode) {
    return n.size;
  }
  return [...n.entries.values()].reduce((a, c) => a + sizeOf(c), 0);
}

/** A file or a folder of the stand-in (the standard's `FileSystemHandle`). */
export class FileSystemHandle {
  readonly name: string;
  readonly kind: "file" | "directory";
  /** Its path from the root, for the tally. */
  readonly path: string;
  /** The tab whose root it came from (`asTab`). */
  readonly tab: string;

  constructor(name: string, kind: "file" | "directory", path: string, tab: string) {
    this.name = name;
    this.kind = kind;
    this.path = path;
    this.tab = tab;
  }
}

/** A file's open access handle: read and written synchronously until `close()`. */
export class FileSystemSyncAccessHandle {
  #node: FileNode | null;
  #path: string;
  #tally: OpfsTally;
  #tab: string;

  constructor(node: FileNode, path: string, tally: OpfsTally, tab: string) {
    this.#node = node;
    this.#path = path;
    this.#tally = tally;
    this.#tab = tab;
  }

  #open(): FileNode {
    if (!this.#node) {
      throw new DOMException("The access handle was closed.", "InvalidStateError");
    }
    return this.#node;
  }

  getSize(): number {
    return this.#open().size;
  }

  read(buffer: Uint8Array, options: { at?: number } = {}): number {
    const n = this.#open();
    const at = options.at ?? 0;
    const len = Math.max(0, Math.min(buffer.length, n.size - at));
    buffer.set(n.data.subarray(at, at + len));
    bytesRead(this.#path, len);
    return len;
  }

  write(buffer: Uint8Array, options: { at?: number } = {}): number {
    const n = this.#open();
    if (refuseWrite(this.#path, buffer)) {
      this.#tally.writesRefused.push(this.#path);
      throw new DOMException(QUOTA, "QuotaExceededError");
    }
    const at = options.at ?? 0;
    const end = at + buffer.length;
    if (end > n.data.length) {
      const grown = new Uint8Array(Math.max(end, n.data.length * 2));
      grown.set(n.data.subarray(0, n.size));
      n.data = grown;
    }
    if (at > n.size) {
      n.data.fill(0, n.size, at);
    }
    n.data.set(buffer, at);
    n.size = Math.max(n.size, end);
    n.modified = Date.now();
    changed(this.#tab, "write", this.#path);
    return buffer.length;
  }

  truncate(size: number): void {
    const n = this.#open();
    if (size > n.data.length) {
      const grown = new Uint8Array(size);
      grown.set(n.data.subarray(0, n.size));
      n.data = grown;
    } else if (size > n.size) {
      n.data.fill(0, n.size, size);
    }
    n.size = size;
    n.modified = Date.now();
    changed(this.#tab, "truncate", this.#path);
  }

  flush(): void {
    this.#open();
  }

  close(): void {
    if (this.#node?.gone) {
      this.#tally.stuck.push(this.#path);
    }
    if (this.#node && this.#node.handle === this) {
      this.#node.handle = null;
    }
    this.#node = null;
  }
}

/** A request for an access handle whose file handle was collected before its answer: never answered (Chrome's). */
const lost = new FinalizationRegistry<{ lost: boolean }>((request) => {
  request.lost = true;
});

/** A folder's node, for a move into it (a `FileSystemDirectoryHandle`'s own, kept off its public face). */
const dirNodes = new WeakMap<object, DirNode>();

/** A file (the standard's `FileSystemFileHandle`). */
export class FileSystemFileHandle extends FileSystemHandle {
  #node: FileNode;
  #tally: OpfsTally;
  /** The folder it is in now (a move changes it). */
  #parent: DirNode;
  #name: string;

  constructor(name: string, path: string, node: FileNode, tally: OpfsTally, parent: DirNode, tab: string) {
    super(name, "file", path, tab);
    this.#node = node;
    this.#tally = tally;
    this.#parent = parent;
    this.#name = name;
  }

  /** What it holds now, as a `File` (its time the last write's). */
  async getFile(): Promise<File> {
    if (held(this.#tally, this.path, "read", this.tab)) {
      return never();
    }
    await turn();
    checkRead(this.path, false, this.tab);
    const n = this.#node;
    if (n.handle) {
      await askedOpen(this.path, this.tab);
    }
    if (n.gone) {
      throw new DOMException("A requested file or directory could not be found.", "NotFoundError");
    }
    return readLater(new File([n.data.slice(0, n.size)], this.#name, { lastModified: n.modified }));
  }

  /** Moves the file over `name` in `dir` (or renames it in its folder: `move(name)`), as Chrome 153 does ([C],
   *  measured): a file there is replaced; refused with `NoModificationAllowedError` while it or the file there has an
   *  access handle open. */
  async move(dir: FileSystemDirectoryHandle | string, name?: string): Promise<void> {
    await turn();
    const to = typeof dir === "string" ? this.#parent : dirNodes.get(dir);
    const newName = typeof dir === "string" ? dir : name;
    if (!to || newName === undefined || to.gone || this.#node.gone) {
      throw new DOMException("A requested file or directory could not be found.", "NotFoundError");
    }
    const toPath =
      typeof dir === "string"
        ? `${this.path.slice(0, this.path.lastIndexOf("/") + 1)}${newName}`
        : dir.path === ""
          ? newName
          : `${dir.path}/${newName}`;
    if (held(this.#tally, toPath, "move", this.tab)) {
      return never();
    }
    const late = slowRequest(toPath, "move", this.tab);
    if (late !== 0) {
      await lateness(late);
    }
    if (refuseWrite(toPath)) {
      this.#tally.writesRefused.push(toPath);
      throw new DOMException(QUOTA, "QuotaExceededError");
    }
    const there = to.entries.get(newName);
    if (there instanceof DirNode) {
      throw new DOMException("The path supplied exists, but was not an entry of requested type.", "TypeMismatchError");
    }
    if (asWebkit && this.#node.handle) {
      throw new DOMException("Some AccessHandle is active", "InvalidStateError");
    }
    if (this.#node.handle || (!asWebkit && there && there !== this.#node && there.handle)) {
      throw new DOMException(
        "Failed to execute 'move' on 'FileSystemHandle': An attempt was made to modify an object where modifications are " +
          "not allowed.",
        "NoModificationAllowedError",
      );
    }
    if (there && there !== this.#node) {
      // the file replaced: its size off the kept usage (module head)
      this.#tally.saved -= there.size;
      detach(there);
    }
    if (this.#parent.entries.get(this.#name) === this.#node) {
      this.#parent.entries.delete(this.#name);
    }
    to.entries.set(newName, this.#node);
    this.#parent = to;
    this.#name = newName;
    changed(this.tab, "move", toPath);
  }

  /** A writable: what it is given becomes the file at `close()`, counted (module head); `abort()` leaves the file as it
   *  was. Refused while the file has an access handle open. */
  async createWritable(): Promise<{
    write(b: Uint8Array): Promise<void>;
    close(): Promise<void>;
    abort(): Promise<void>;
  }> {
    await turn();
    const n = this.#node;
    if (n.handle) {
      throw new DOMException(LOCKED, "NoModificationAllowedError");
    }
    const parts: Uint8Array[] = [];
    const tally = this.#tally;
    return {
      write: (b) => {
        parts.push(b.slice());
        return turn();
      },
      close: async () => {
        await turn();
        const data = new Uint8Array(parts.reduce((a, p) => a + p.length, 0));
        let at = 0;
        for (const p of parts) {
          data.set(p, at);
          at += p.length;
        }
        tally.saved += data.length - n.size;
        n.data = data;
        n.size = data.length;
        n.modified = Date.now();
        changed(this.tab, "writable", this.path);
      },
      abort: () => turn(),
    };
  }

  /** The request holds its file, the node, not this handle: a caller that lets the handle go before the answer may
   *  see it collected, and the request then lost, as Chrome loses it (module head). */
  createSyncAccessHandle(): Promise<FileSystemSyncAccessHandle> {
    if (held(this.#tally, this.path, "handle", this.tab)) {
      return never();
    }
    const request = { lost: false };
    lost.register(this, request, request);
    const late = slowRequest(this.path, "handle", this.tab);
    const asked = late === 0 ? Promise.resolve() : lateness(late);
    return asked
      .then(() => {
        checkRead(this.path, false, this.tab);
        return accessHandle(this.#node, this.#tally, this.path, request, this.tab);
      })
      .finally(() => lost.unregister(request));
  }
}

/** An access handle's request (`FileSystemFileHandle.createSyncAccessHandle`), taken on the storage thread's turn:
 *  granted or refused there, answered on the turn after — unless its file handle was collected meanwhile. */
async function accessHandle(
  n: FileNode,
  tally: OpfsTally,
  path: string,
  request: { lost: boolean },
  tab: string,
): Promise<FileSystemSyncAccessHandle> {
  // asked anew each time: the file handle may be collected while a turn waits
  const lost = () => request.lost;
  await turn();
  if (lost()) {
    tally.lost.push(path);
    return never();
  }
  let granted: FileSystemSyncAccessHandle | null = null;
  let error: DOMException | null = null;
  if (n.gone) {
    error = new DOMException("A requested file or directory could not be found.", "NotFoundError");
  } else if (n.handle) {
    error = asWebkit
      ? new DOMException("The object is in an invalid state.", "InvalidStateError")
      : new DOMException(LOCKED, "NoModificationAllowedError");
    tally.refused.push({ path, error: `${error.name}: ${error.message}` });
  } else {
    granted = new FileSystemSyncAccessHandle(n, path, tally, tab);
    n.handle = granted;
    tally.opened++;
  }
  await turn();
  if (lost()) {
    // the answer is lost; the lock is not kept (a new request opens the file: Chrome's, measured)
    granted?.close();
    tally.lost.push(path);
    return never();
  }
  if (granted === null) {
    throw error ?? new Error(`${path}: neither granted nor refused`);
  }
  return granted;
}

/** A folder (the standard's `FileSystemDirectoryHandle`). */
export class FileSystemDirectoryHandle extends FileSystemHandle {
  #node: DirNode;
  #tally: OpfsTally;

  constructor(name: string, path: string, node: DirNode, tally: OpfsTally, tab: string) {
    super(name, "directory", path, tab);
    this.#node = node;
    this.#tally = tally;
    dirNodes.set(this, node);
  }

  #child(name: string): string {
    return this.path === "" ? name : `${this.path}/${name}`;
  }

  #check(): void {
    if (this.#node.gone) {
      throw new DOMException("A requested file or directory could not be found.", "NotFoundError");
    }
  }

  async getDirectoryHandle(name: string, options: { create?: boolean } = {}): Promise<FileSystemDirectoryHandle> {
    if (held(this.#tally, this.#child(name), "folder", this.tab)) {
      return never();
    }
    await turn();
    this.#check();
    checkRead(this.#child(name), true, this.tab);
    let n = this.#node.entries.get(name);
    if (!n) {
      if (!options.create) {
        throw new DOMException("A requested file or directory could not be found.", "NotFoundError");
      }
      n = new DirNode();
      this.#node.entries.set(name, n);
    }
    if (!(n instanceof DirNode)) {
      throw new DOMException("The path supplied exists, but was not an entry of requested type.", "TypeMismatchError");
    }
    return new FileSystemDirectoryHandle(name, this.#child(name), n, this.#tally, this.tab);
  }

  async getFileHandle(name: string, options: { create?: boolean } = {}): Promise<FileSystemFileHandle> {
    if (held(this.#tally, this.#child(name), "file", this.tab)) {
      return never();
    }
    const late = slowLook(this.#child(name), options.create === true, this.tab);
    if (late !== 0) {
      await lateness(late);
    }
    await turn();
    checkRead(this.#child(name), true, this.tab);
    this.#check();
    let n = this.#node.entries.get(name);
    if (!n) {
      if (!options.create) {
        throw new DOMException("A requested file or directory could not be found.", "NotFoundError");
      }
      n = new FileNode();
      this.#node.entries.set(name, n);
    }
    if (!(n instanceof FileNode)) {
      throw new DOMException("The path supplied exists, but was not an entry of requested type.", "TypeMismatchError");
    }
    return new FileSystemFileHandle(name, this.#child(name), n, this.#tally, this.#node, this.tab);
  }

  async removeEntry(name: string, options: { recursive?: boolean } = {}): Promise<void> {
    await turn();
    this.#check();
    const n = this.#node.entries.get(name);
    if (!n) {
      throw new DOMException("A requested file or directory could not be found.", "NotFoundError");
    }
    if (n instanceof DirNode && n.entries.size > 0 && !options.recursive) {
      throw new DOMException("The directory is not empty.", "InvalidModificationError");
    }
    if (locked(n)) {
      this.#tally.removeRefused.push(this.#child(name));
      throw new DOMException(
        "Failed to execute 'removeEntry' on 'FileSystemDirectoryHandle': An attempt was made to modify an object where " +
          "modifications are not allowed.",
        "NoModificationAllowedError",
      );
    }
    this.#node.entries.delete(name);
    // what is removed: its size off the kept usage (module head)
    this.#tally.saved -= sizeOf(n);
    detach(n);
    changed(this.tab, "remove", this.#child(name));
  }

  /** The entries' handles, in name order (an async iterator, as the standard's). */
  values(): AsyncIterableIterator<FileSystemHandle> {
    const names = [...this.#node.entries.keys()].sort();
    let i = 0;
    return {
      next: async (): Promise<IteratorResult<FileSystemHandle>> => {
        if (held(this.#tally, this.path, "list", this.tab)) {
          return never();
        }
        await turn();
        while (i < names.length) {
          const name = names[i++];
          if (name === undefined) continue;
          const n = this.#node.entries.get(name);
          if (n instanceof DirNode) {
            return {
              done: false,
              value: new FileSystemDirectoryHandle(name, this.#child(name), n, this.#tally, this.tab),
            };
          }
          if (n instanceof FileNode) {
            return {
              done: false,
              value: new FileSystemFileHandle(name, this.#child(name), n, this.#tally, this.#node, this.tab),
            };
          }
        }
        return { done: true, value: undefined };
      },
      [Symbol.asyncIterator]() {
        return this;
      },
    };
  }
}

/** The stand-in's root folder, once installed. */
let installed: DirNode | null = null;

/** Every file of the stand-in now, by its path from the root, with its bytes: what a browser keeps of an origin's
 *  storage when a page goes away that moment (a write done is there, one not yet made is not). `only`: those it names. */
export function opfsFiles(only: (path: string) => boolean = () => true): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  const walk = (d: DirNode, at: string) => {
    for (const [name, n] of d.entries) {
      if (n instanceof DirNode) walk(n, `${at}${name}/`);
      else if (only(`${at}${name}`)) out.set(`${at}${name}`, n.data.slice(0, n.size));
    }
  };
  if (installed) walk(installed, "");
  return out;
}

/** Every file and folder deleted, open or not (module head). */
export function clearOpfs(): void {
  if (installed) detach(installed);
  installed = new DirNode();
}

/** The tab whose storage the root folders handed out from now on are: a core asks for its own once, as it starts. */
export function asTab(tab: string): void {
  nextTab = tab;
}

/** Installs the stand-in as the global scope's origin-private file system (module head), holding `files` (by their
 *  paths from the root: what `opfsFiles` gave in another process — a browser's storage after a page went away),
 *  refusing the writes `refuse` names (asked at each write — a move with the path alone, a write through an access
 *  handle with its bytes too —: a test may turn it on later), and never answering the requests `hold` names (asked at
 *  each request, with its path and what it asks): its tally. */
export function installOpfs(
  files: ReadonlyMap<string, Uint8Array> = new Map(),
  {
    refuse = () => false,
    hold = () => false,
    slow = () => 0,
    slowLookup = () => 0,
    unreadable = () => false,
    changed: told = () => undefined,
    bytesRead: toldOfRead = () => undefined,
    askedOpen: answer = () => Promise.resolve(),
    aged = false,
    quota = 2 ** 34,
    webkit = false,
  }: {
    unreadable?: (path: string, lookup: boolean, tab: string) => boolean;
    refuse?: (path: string, bytes?: Uint8Array) => boolean;
    hold?: (path: string, what: OpfsRequest, tab: string) => boolean;
    /** Told of every change, once it is made, and the tab that made it. */
    changed?: (tab: string, what: OpfsChange, path: string) => void;
    /** Told of every read through an access handle: the file's path and how many bytes were read. */
    bytesRead?: (path: string, bytes: number) => void;
    /** Answers for the `File` of a file with an access handle open: late, or a refusal thrown. */
    askedOpen?: (path: string, tab: string) => Promise<void>;
    /** How long a move to the path given, or an access handle of the file there, waits for its answer, ms, or what it
     *  waits for (a storage slow to answer). */
    slow?: (path: string, what: "move" | "handle", tab: string) => Late;
    /** The same for a file's look-up: its path, and whether a missing one is to be made. */
    slowLookup?: (path: string, create: boolean, tab: string) => Late;
    /** The files given last written an hour ago (a browser's storage from a session before). */
    aged?: boolean;
    /** The quota `estimate()` says, bytes: it refuses nothing by itself. */
    quota?: number;
    /** WebKit's answers where they differ from Chrome's (module head). */
    webkit?: boolean;
  } = {},
): OpfsTally {
  asWebkit = webkit;
  refuseWrite = refuse;
  holdRequest = hold;
  slowRequest = slow;
  slowLook = slowLookup;
  unread = unreadable;
  changed = told;
  bytesRead = toldOfRead;
  askedOpen = answer;
  const tally: OpfsTally = {
    opened: 0,
    refused: [],
    removeRefused: [],
    lost: [],
    writesRefused: [],
    held: [],
    stuck: [],
    saved: 0,
  };
  const top = new DirNode();
  for (const [path, bytes] of files) {
    const parts = path.split("/").filter((p) => p !== "");
    const name = parts.pop();
    if (name === undefined) continue;
    let d = top;
    for (const p of parts) {
      let next = d.entries.get(p);
      if (!(next instanceof DirNode)) {
        next = new DirNode();
        d.entries.set(p, next);
      }
      d = next;
    }
    const f = new FileNode();
    f.data = bytes.slice();
    f.size = bytes.length;
    if (aged) f.modified = Date.now() - 3_600_000;
    d.entries.set(name, f);
  }
  installed = top;
  const g = globalThis as Record<string, unknown>;
  g.FileSystemHandle = FileSystemHandle;
  g.FileSystemFileHandle = FileSystemFileHandle;
  g.FileSystemDirectoryHandle = FileSystemDirectoryHandle;
  g.FileSystemSyncAccessHandle = FileSystemSyncAccessHandle;
  const storage = {
    async getDirectory(): Promise<FileSystemDirectoryHandle> {
      const tab = nextTab;
      await turn();
      return new FileSystemDirectoryHandle("", "", (installed ??= new DirNode()), tally, tab);
    },
    /** The count as Chrome reads it back after a restart (module head). */
    async estimate(): Promise<{ usage: number; quota: number; usageDetails: { fileSystem: number } }> {
      await turn();
      const fs = tally.saved < 0 ? 2 ** 32 + tally.saved : tally.saved;
      return { usage: fs, quota, usageDetails: { fileSystem: fs } };
    },
  };
  const nav = (g.navigator ?? {}) as Record<string, unknown>;
  Object.defineProperty(nav, "storage", { value: storage, configurable: true });
  g.navigator ??= nav;
  return tally;
}

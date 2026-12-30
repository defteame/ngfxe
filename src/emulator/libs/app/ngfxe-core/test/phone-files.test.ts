// SPDX-License-Identifier: MPL-2.0
// A phone's own files in the page: the worker's work over a fake module (src/phone-files/run.ts), and the page's side
// (src/phone-files/page.ts), over a real pair of them joined by channels and over a worker that never answers.

import { afterEach, describe, expect, it, vi } from "vitest";

import type { CoreEventName, CoreEvents } from "../src/api.ts";
import type { Command, FilesView, PhoneFile } from "../src/generated/protocol.ts";
import { CoreFiles } from "../src/phone-files/files.ts";
import type { Feed, FilesOut } from "../src/phone-files/messages.ts";
import { BEGIN_MS, type FilesWorker, PageFiles, SAVE_MS } from "../src/phone-files/page.ts";
import { type FilesGlue, PIECE_BYTES, runFilesWorker } from "../src/phone-files/run.ts";
import { refuseLargeReads } from "./large-reads.ts";
import type { FileBytes, SaveStep } from "../wasm/ngfxe_web_files.js";

const file = (id: string): PhoneFile => ({
  id,
  name: `${id}.jpg`,
  kind: "jpeg",
  kind_by: "magic",
  size: 3,
  marks: [],
  group: "photos",
  folder: ["Gallery"],
  crc: 1,
});

/** A module whose flash is the files' names, one a byte; a name in capitals is still being written. */
class FakeFiles {
  static traps = false;
  /** No memory for a file's bytes. */
  static full = false;
  /** How long each file is. */
  static length = 1;
  /** The personal data the last export was given. */
  static personal: string | undefined;
  /** Whether it was to take the phone's drives. */
  static drives = false;
  /** How long the SIM card's file was, each time one came. */
  static sims: number[] = [];
  /** What it was handed of what the phone starts from, and whether its flash had come before. */
  static images: [string, boolean][] = [];
  private names: string[] = [];
  private changed = true;
  private state: FilesView["state"] = "reading";
  private error: string | undefined;
  private at: number | undefined;
  private prebuiltKnown = false;
  private batch: { left: string[]; done: number; of: number; only: boolean; left_out: string[] } | null = null;
  readonly key: string;

  constructor(key: string) {
    this.key = key;
  }
  free(): void {
    // nothing held
  }
  prebuilt(): void {
    this.prebuiltKnown = true;
    this.changed = true;
  }
  prebuilt_of(image: Uint8Array, factory: boolean): string {
    if (image.length === 0) throw new Error("no files");
    this.prebuilt();
    return `of ${image.length}${factory ? ", the factory's" : ""}`;
  }
  dropped(state: string): void {
    this.state = state as FilesView["state"];
    this.names = [];
    this.changed = true;
  }
  images(volume: Uint8Array): void {
    FakeFiles.images.push([new TextDecoder().decode(volume), this.state !== "reading"]);
  }
  sim(file: Uint8Array): void {
    FakeFiles.sims.push(file.length);
  }
  failed(why: string): void {
    this.dropped("failed");
    this.error = why;
  }
  flash(
    _source: string,
    at: number | null | undefined,
    _whole: boolean,
    _running: boolean,
    _paused: boolean,
    _followed: boolean,
    _guest: number,
    _blocks: Uint32Array,
    _changed: Float64Array,
    bytes: Uint8Array,
  ): void {
    if (FakeFiles.traps) throw new WebAssembly.RuntimeError("unreachable");
    this.names = [...bytes].map((b) => String.fromCharCode(b));
    this.state = "ready";
    this.at = at ?? undefined;
    this.changed = true;
  }
  news(): string | undefined {
    if (!this.changed) return undefined;
    this.changed = false;
    const view: FilesView = {
      key: this.key,
      state: this.state,
      source: "kept",
      prebuilt: this.prebuiltKnown,
      files: this.names.map((n) => file(n.toLowerCase())),
      ...(this.at === undefined ? {} : { at: this.at }),
      ...(this.error === undefined ? {} : { error: this.error }),
    };
    return JSON.stringify(view);
  }
  bytes(id: string, max?: number | null): FileBytes {
    if (!this.names.some((n) => n.toLowerCase() === id)) throw new Error("not listed");
    const b = new TextEncoder().encode(id.repeat(3));
    return max == null || max >= 3
      ? { bytes: b, type: "image/jpeg" }
      : { bytes: b.slice(0, max), type: "image/jpeg", total: 3 };
  }
  save(ids: string[]): void {
    this.batch = { left: [...ids], done: 0, of: ids.length, only: ids.length === 1, left_out: [] };
  }
  export(_groups: string[], _prebuilt: boolean, drives: boolean, personal?: string): void {
    FakeFiles.drives = drives;
    FakeFiles.personal = personal;
    this.save(this.names.map((n) => n.toLowerCase()));
    if (this.batch) this.batch.only = false;
  }
  next(): SaveStep {
    const b = this.batch;
    if (!b) throw new Error("none begun");
    const i = b.left.findIndex((id) => this.names.includes(id));
    if (i < 0) {
      if (b.left.length > 0) return { waiting: true, paused: false };
      return b.only
        ? { parts: [], name: null }
        : { parts: [new Uint8Array([0])], name: "all.zip", type: "application/zip" };
    }
    if (FakeFiles.full) throw new RangeError("Array buffer allocation failed");
    const [id = ""] = b.left.splice(i, 1);
    b.done += 1;
    const parts = [new Uint8Array(FakeFiles.length).fill(id.charCodeAt(0))];
    return b.only ? { parts, name: `${id}.jpg`, type: "image/jpeg" } : { parts };
  }
  give_up(): void {
    if (this.batch) this.batch.left_out = this.batch.left.splice(0);
  }
  progress(): string | undefined {
    const b = this.batch;
    return b ? JSON.stringify({ key: this.key, done: b.done, of: b.of, waiting: b.left }) : undefined;
  }
  end(name: string, cancelled: boolean): string | undefined {
    const b = this.batch;
    this.batch = null;
    if (!b) return undefined;
    const left_out = b.left_out.map((n) => ({ name: n, why: "still written" }));
    return JSON.stringify({ key: this.key, name, cancelled, files: b.done, bytes: b.done, left_out });
  }
}

/** A module's change of a memory card whose file is its files' paths, a line each, with room for `room` bytes. */
class FakeCardChange {
  static room = 10;
  /** Each file given: its name and its time. */
  static given: { name: string; year: number; time: number[] }[] = [];
  private paths: string[];
  private pending: string[] = [];

  constructor(card: Uint8Array) {
    this.paths = new TextDecoder()
      .decode(card)
      .split("\n")
      .filter((l) => l !== "");
  }
  free(): void {
    // nothing held
  }
  too_much(_folder: string[] | undefined, _names: string[], lens: BigUint64Array): string | undefined {
    const bytes = lens.reduce((n, l) => n + l, 0n);
    return bytes > BigInt(FakeCardChange.room) ? `The files need ${String(bytes)} bytes.` : undefined;
  }
  give(name: string, _bytes: Uint8Array, year: number, time: Uint8Array): void {
    FakeCardChange.given.push({ name, year, time: [...time] });
    this.pending.push(name);
  }
  add(folder: string[] | undefined): string[] {
    // with no folder named each goes into its kind's own: here all are music
    const put = this.pending.map((n) => [...(folder ?? ["Sounds"]), n].join("/"));
    this.paths.push(...put);
    this.pending = [];
    return put;
  }
  delete(folder: string[], name: string): void {
    const path = [...folder, name].join("/");
    if (!this.paths.includes(path)) throw new Error("A file to delete is no longer on the memory card.");
    this.paths = this.paths.filter((x) => x !== path);
  }
  add_folder(folder: string[], name: string, year: number): string {
    if (year < 2004) throw new Error("no time");
    const path = [...folder, name].join("/");
    this.paths.push(`${path}/`);
    return path;
  }
  delete_folder(folder: string[]): void {
    this.paths = this.paths.filter((x) => !x.startsWith(`${folder.join("/")}/`));
  }
  file(): Uint8Array {
    return new TextEncoder().encode(this.paths.join("\n"));
  }
}

const glue = {
  default: () => Promise.resolve(),
  PhoneFiles: FakeFiles,
  CardChange: FakeCardChange,
} as unknown as FilesGlue;

const flash = (names: string): Feed => ({
  type: "flash",
  source: "kept",
  at: 5,
  whole: true,
  running: true,
  paused: false,
  followed: true,
  guest_us: 0,
  blocks: new Uint32Array(),
  changed: new Float64Array(),
  bytes: new TextEncoder().encode(names).buffer,
});

/** A page with `PageFiles` over workers run here, and the core's end of each port. */
function page(writingMs?: number) {
  const events: { type: CoreEventName; e: unknown }[] = [];
  const sent: Command[] = [];
  const ports = new Map<string, MessagePort>();
  const ended: number[] = [];
  let made = 0;
  const make = (): FilesWorker => {
    const c = new MessageChannel();
    const n = made++;
    runFilesWorker(glue, c.port2, writingMs);
    const w: FilesWorker = {
      onmessage: null,
      onerror: null,
      postMessage: (m, t) => {
        c.port1.postMessage(m, t ?? []);
      },
      terminate: () => {
        ended.push(n);
        c.port1.close();
      },
    };
    c.port1.onmessage = (ev) => w.onmessage?.(ev);
    return w;
  };
  const files = new PageFiles(make, {
    send: (command, port) => {
      sent.push(command);
      if (command.type === "open_files" && port) ports.set(command.key, port);
    },
    emit: <K extends CoreEventName>(type: K, e: CoreEvents[K]) => {
      events.push({ type, e });
    },
    about: (key) => ({ key, name: "p", model: "m", firmware: "f" }),
  });
  const views = () => events.filter((e) => e.type === "files").map((e) => e.e as FilesView);
  const view = async (state: FilesView["state"], n = 1) => {
    await vi.waitFor(() => {
      expect(views().filter((v) => v.state === state).length).toBeGreaterThanOrEqual(n);
    });
    const last = views().at(-1);
    if (last === undefined) throw new Error("no view");
    return last;
  };
  return { files, events, sent, ports, ended, views, view, made: () => made };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  FakeFiles.traps = false;
  FakeFiles.full = false;
  FakeFiles.length = 1;
});

describe("a phone's files in the page", () => {
  it("lists them as they are read, and again as the flash changes, until they are closed", async () => {
    const p = page();
    p.files.open("");
    expect(p.views().map((v) => v.state)).toEqual(["reading"]);
    expect(p.sent).toEqual([{ type: "open_files", key: "" }]);
    const core = p.ports.get("");
    core?.postMessage(flash("ab"));
    expect((await p.view("ready")).files.map((f) => f.id)).toEqual(["a", "b"]);
    core?.postMessage(flash("abc"));
    expect((await p.view("ready", 2)).files).toHaveLength(3);
    // asked again, answered again, by the same worker
    p.files.open("");
    expect(p.views()).toHaveLength(p.views().length);
    expect(p.made()).toBe(1);
    p.files.refresh("");
    p.files.close("");
    expect(p.sent.map((c) => c.type)).toEqual(["open_files", "refresh_files", "close_files"]);
    expect(p.ended).toEqual([0]);
  });

  it("hands over the phone's SIM card, or that there is none", async () => {
    FakeFiles.sims = [];
    const p = page();
    p.files.open("");
    for (const n of [3, 0]) {
      p.ports.get("")?.postMessage({ type: "sim", bytes: new ArrayBuffer(n) } satisfies Feed);
    }
    p.ports.get("")?.postMessage(flash("a"));
    await p.view("ready");
    expect(FakeFiles.sims).toEqual([3, 0]);
  });

  it("hands over what a phone with a DiskOnChip starts from, before its flash", async () => {
    FakeFiles.images = [];
    const p = page();
    p.files.open("");
    const bytes = new TextEncoder().encode("rom").buffer;
    p.ports.get("")?.postMessage({ type: "images", bytes } satisfies Feed);
    p.ports.get("")?.postMessage(flash("a"));
    await p.view("ready");
    expect(FakeFiles.images).toEqual([["rom", false]]);
  });

  it("drops what it read after a snapshot", async () => {
    const p = page();
    p.files.open("");
    p.ports.get("")?.postMessage(flash("a"));
    await p.view("ready");
    p.ports.get("")?.postMessage({ type: "dropped", state: "after_snapshot" } satisfies Feed);
    expect((await p.view("after_snapshot")).files).toEqual([]);
  });

  it("gives a file's bytes with their type, or says why not", async () => {
    const p = page();
    p.files.open("phone:x");
    p.ports.get("phone:x")?.postMessage(flash("a"));
    await p.view("ready");
    const b = await p.files.bytes("phone:x", "a");
    expect([b.type, await b.text()]).toEqual(["image/jpeg", "aaa"]);
    expect(await (await p.files.bytes("phone:x", "a", 1)).text()).toBe("a");
    await expect(p.files.bytes("phone:x", "z")).rejects.toThrow("not listed");
    await expect(p.files.bytes("phone:y", "a")).rejects.toThrow("not open");
  });

  it("saves one file as it is and several as one zip, as the core's downloads", async () => {
    const p = page();
    p.files.open("");
    p.ports.get("")?.postMessage(flash("ab"));
    await p.view("ready");
    const one = await p.files.save("", ["a"]);
    expect(one).toMatchObject({ name: "a.jpg", files: 1 });
    const two = await p.files.save("", ["a", "b"]);
    expect(two).toMatchObject({ name: "all.zip", files: 2 });
    const downloads = p.events.filter((e) => e.type === "download").map((e) => e.e as CoreEvents["download"]);
    expect(downloads.map((d) => [d.name, d.blob.type])).toEqual([
      ["a.jpg", "image/jpeg"],
      ["all.zip", "application/zip"],
    ]);
    expect(await downloads[1]?.blob.text()).toBe("ab\0");
  });

  it("waits for a file the phone is writing, and takes it once the flash shows it settled", async () => {
    const p = page();
    p.files.open("");
    const core = p.ports.get("");
    core?.postMessage(flash("aB"));
    await p.view("ready");
    const saved = p.files.save("", ["a", "b"]);
    await vi.waitFor(() => {
      const s = p.events.filter((e) => e.type === "files_saving").at(-1)?.e as CoreEvents["files_saving"];
      expect(s.waiting).toEqual(["b"]);
    });
    core?.postMessage(flash("ab"));
    expect(await saved).toMatchObject({ files: 2, left_out: [] });
  });

  it("leaves a file out that never settles, and says so", async () => {
    const p = page(30);
    p.files.open("");
    p.ports.get("")?.postMessage(flash("aB"));
    await p.view("ready");
    expect(await p.files.save("", ["a", "b"])).toMatchObject({
      files: 1,
      left_out: [{ name: "b", why: "still written" }],
    });
  });

  it("cancels a save that waits, writing nothing", async () => {
    const p = page();
    p.files.open("");
    p.ports.get("")?.postMessage(flash("aB"));
    await p.view("ready");
    const saved = p.files.save("", ["a", "b"]);
    await vi.waitFor(() => {
      expect(p.events.some((e) => e.type === "files_saving")).toBe(true);
    });
    p.files.cancel("");
    expect(await saved).toMatchObject({ cancelled: true });
    expect(p.events.some((e) => e.type === "download")).toBe(false);
  });

  it("exports a phone whose files are not open, and lets them go", async () => {
    const p = page();
    const done = p.files.export("phone:x", { groups: ["photos"], prebuilt: true });
    p.ports.get("phone:x")?.postMessage(flash("ab"));
    expect(await done).toMatchObject({ name: "all.zip", files: 2 });
    expect(p.views()).toEqual([]);
    expect(p.ended).toEqual([0]);
    expect(p.sent.at(-1)).toEqual({ type: "close_files", key: "phone:x" });
    // one that cannot be read refuses, and is let go too
    const none = p.files.export("phone:y", { groups: ["photos"], prebuilt: true });
    p.ports.get("phone:y")?.postMessage({ type: "failed", why: "no memory" } satisfies Feed);
    await expect(none).rejects.toThrow("no memory");
    expect(p.ended).toEqual([0, 1]);
  });

  it("hands an export the personal data the page read", async () => {
    const p = page();
    const found = { contacts: [], messages: null, calendar: null, calls: null };
    const personal = { found, no_sim: "unread" as const, lost: 0 };
    const done = p.files.export("phone:x", { groups: [], prebuilt: false, personal });
    p.ports.get("phone:x")?.postMessage(flash("a"));
    expect(await done).toMatchObject({ files: 1 });
    expect(JSON.parse(FakeFiles.personal ?? "null")).toEqual(personal);
  });

  it("has an export take the phone's drives only where it is asked to", async () => {
    const p = page();
    for (const drives of [true, undefined]) {
      const what = { groups: [], prebuilt: true, ...(drives === undefined ? {} : { drives }) };
      const done = p.files.export("phone:x", what);
      p.ports.get("phone:x")?.postMessage(flash("a"));
      await done;
      expect(FakeFiles.drives).toBe(drives ?? false);
    }
  });

  it("says that the browser has no room for the file, and lists the phone's files again", async () => {
    const Whole = Blob;
    const refuses = class extends Whole {
      constructor() {
        super();
        throw new RangeError("Array buffer allocation failed");
      }
    };
    const unread = class extends Whole {
      override slice(): Blob {
        const why = new DOMException("The file could not be read", "NotReadableError");
        return { arrayBuffer: () => Promise.reject(why) } as unknown as Blob;
      }
    };
    const p = page();
    p.files.open("");
    // no room for a file's bytes, for the zip, and one that is known only as the zip is read
    for (const [n, blob] of [Whole, refuses, unread].entries()) {
      p.ports.get("")?.postMessage(flash("ab"));
      await p.view("ready", n + 1);
      FakeFiles.full = blob === Whole;
      vi.stubGlobal("Blob", blob);
      await expect(p.files.export("", { groups: [], prebuilt: true })).rejects.toMatchObject({ name: "NoRoomError" });
      vi.stubGlobal("Blob", Whole);
      FakeFiles.full = false;
      // what it held went with its worker; another reads the files
      expect(p.ended).toHaveLength(n + 1);
      expect(p.views().at(-1)?.state).toBe("reading");
    }
    expect(p.events.some((e) => e.type === "download" || e.type === "files_saved")).toBe(false);
    p.ports.get("")?.postMessage(flash("ab"));
    expect(await p.files.export("", { groups: [], prebuilt: true })).toMatchObject({ files: 2 });
  });

  it("hands a large file to the browser in pieces, each before the next is gathered", async () => {
    const Whole = Blob;
    const steps: (number | "read")[] = [];
    vi.stubGlobal(
      "Blob",
      class extends Whole {
        constructor(parts: BlobPart[] = [], type?: BlobPropertyBag) {
          super(parts, type);
          if (parts.some((b) => b instanceof Uint8Array)) steps.push(this.size);
        }
        override slice(from?: number, to?: number): Blob {
          steps.push("read");
          return super.slice(from, to);
        }
      },
    );
    // two of them are a piece
    FakeFiles.length = PIECE_BYTES - 1;
    const p = page();
    const done = p.files.export("phone:x", { groups: [], prebuilt: true });
    p.ports.get("phone:x")?.postMessage(flash("abcde"));
    expect(await done).toMatchObject({ files: 5 });
    const two = 2 * FakeFiles.length;
    expect(steps).toEqual([two, "read", two, "read", FakeFiles.length + 1, "read"]);
    const saved = p.events.find((e) => e.type === "download")?.e as CoreEvents["download"] | undefined;
    const bytes = new Uint8Array((await saved?.blob.arrayBuffer()) ?? new ArrayBuffer());
    expect(bytes.length).toBe(5 * FakeFiles.length + 1);
    const at = [0, 1, 2, 3, 4].map((n) => String.fromCharCode(bytes[n * FakeFiles.length] ?? 0));
    expect(at.join("")).toBe("abcde");
  });

  it("goes on with a save whose files were closed, then lets them go", async () => {
    const p = page();
    p.files.open("");
    const core = p.ports.get("");
    core?.postMessage(flash("aB"));
    await p.view("ready");
    const saved = p.files.save("", ["a", "b"]);
    p.files.close("");
    expect(p.ended).toEqual([]);
    core?.postMessage(flash("ab"));
    expect(await saved).toMatchObject({ files: 2 });
    expect(p.ended).toEqual([0]);
  });

  it("sends the pre-built files' list back to be kept, made from the flash image", async () => {
    const p = page();
    p.files.prepare("phone:x");
    const core = p.ports.get("phone:x");
    if (core === undefined) throw new Error("the core got no port");
    const kept = new Promise<unknown>((ok) => {
      core.onmessage = (ev) => {
        ok(ev.data);
      };
    });
    core.postMessage({ type: "image", bytes: new ArrayBuffer(4) } satisfies Feed);
    core.postMessage(flash("a"));
    expect(await kept).toEqual({ prebuilt: "of 4" });
    await vi.waitFor(() => {
      expect(p.ended).toEqual([0]);
    });
  });

  it("reads all of a factory die's files as pre-built", async () => {
    const p = page();
    p.files.prepare("phone:x");
    const core = p.ports.get("phone:x");
    if (core === undefined) throw new Error("the core got no port");
    const kept = new Promise<unknown>((ok) => {
      core.onmessage = (ev) => {
        ok(ev.data);
      };
    });
    core.postMessage({ type: "image", bytes: new ArrayBuffer(4), factory: true } satisfies Feed);
    core.postMessage(flash("a"));
    expect(await kept).toEqual({ prebuilt: "of 4, the factory's" });
    await vi.waitFor(() => {
      expect(p.ended).toEqual([0]);
    });
  });

  it("ends a worker whose module fails, says so, and starts another on a refresh", async () => {
    const p = page();
    p.files.open("");
    FakeFiles.traps = true;
    p.ports.get("")?.postMessage(flash("a"));
    expect((await p.view("failed")).error).toBe("This phone's files could not be read");
    expect(p.ended).toEqual([0]);
    await expect(p.files.bytes("", "a")).rejects.toThrow("could not be read");
    FakeFiles.traps = false;
    p.files.refresh("");
    p.ports.get("")?.postMessage(flash("a"));
    await p.view("ready");
    expect(p.made()).toBe(2);
  });

  /** A page whose workers a test speaks for, the time its own: what was shown, how many were made and ended. */
  function silent() {
    vi.useFakeTimers();
    const views: FilesView[] = [];
    const seen = { made: 0, ended: 0 };
    let w: FilesWorker | null = null;
    const files = new PageFiles(
      () => {
        seen.made += 1;
        w = {
          onmessage: null,
          onerror: null,
          postMessage: () => undefined,
          terminate: () => {
            seen.ended += 1;
          },
        };
        return w;
      },
      {
        send: () => undefined,
        emit: (type, e) => {
          if (type === "files") views.push(e as unknown as FilesView);
        },
        about: (key) => ({ key, name: "", model: "", firmware: "" }),
      },
      1_000,
    );
    return { files, views, seen, say: (m: FilesOut) => w?.onmessage?.({ data: m } as MessageEvent) };
  }

  it("ends a worker that reads too long", () => {
    const { files, views, seen, say } = silent();
    files.open("");
    say({ type: "busy" });
    vi.advanceTimersByTime(900);
    say({ type: "idle" });
    vi.advanceTimersByTime(5_000);
    expect(seen.ended).toBe(0);
    say({ type: "busy" });
    vi.advanceTimersByTime(1_100);
    expect(seen.ended).toBe(1);
    expect(views.at(-1)?.state).toBe("failed");
  });

  it("ends a worker that says no word, and starts another on a refresh", () => {
    const { files, views, seen, say } = silent();
    files.open("");
    vi.advanceTimersByTime(BEGIN_MS - 1);
    expect(views.map((v) => v.state)).toEqual(["reading"]);
    vi.advanceTimersByTime(1);
    expect(views.at(-1)).toMatchObject({ state: "failed", error: "This phone's files could not be read" });
    files.refresh("");
    expect([views.at(-1)?.state, seen.made, seen.ended]).toEqual(["reading", 2, 1]);
    // a person who does not wait that long: the one that has said nothing is not asked again
    files.refresh("");
    expect([views.at(-1)?.state, seen.made, seen.ended]).toEqual(["reading", 3, 2]);
    // one that spoke has the time of what it does, and is asked
    say({ type: "busy" });
    say({ type: "idle" });
    vi.advanceTimersByTime(2 * BEGIN_MS);
    files.refresh("");
    expect([seen.made, seen.ended]).toEqual([3, 2]);
  });

  it("goes on with an export that waited, read by the worker a refresh started", async () => {
    const p = page();
    p.files.open("");
    const all = p.files.export("", { groups: ["photos"], prebuilt: true });
    p.files.refresh("");
    p.ports.get("")?.postMessage(flash("ab"));
    expect(await all).toMatchObject({ name: "all.zip", files: 2 });
    expect([p.made(), p.ended]).toEqual([2, [0]]);
  });

  it("stops an export that waits for the listing", async () => {
    const p = page();
    const all = p.files.export("phone:x", { groups: ["photos"], prebuilt: true });
    p.files.cancel("phone:x");
    expect(await all).toMatchObject({ key: "phone:x", cancelled: true, files: 0 });
    expect(p.events.map((e) => e.type)).toEqual(["files_saved"]);
    // nobody shows them: let go
    expect(p.ended).toEqual([0]);
    // and the next is no second of the first
    const again = p.files.export("phone:x", { groups: ["photos"], prebuilt: true });
    p.ports.get("phone:x")?.postMessage(flash("ab"));
    expect(await again).toMatchObject({ files: 2 });
  });

  it("ends a save its worker says nothing more of, not one that goes on", async () => {
    const { files, seen, say } = silent();
    files.open("");
    say({ type: "busy" });
    say({ type: "idle" });
    const why = files.save("", ["a"]).then(
      () => "saved",
      (e: unknown) => (e as Error).message,
    );
    for (let i = 0; i < 4; i++) {
      vi.advanceTimersByTime(SAVE_MS - 1);
      say({ type: "saving", id: 1, saving: { key: "", done: i, of: 9 } });
    }
    expect(seen.ended).toBe(0);
    vi.advanceTimersByTime(SAVE_MS);
    expect(await why).toBe("This phone's files could not be read");
    expect(seen.ended).toBe(1);
  });

  it("prepares no phone once the core has ended", () => {
    const { files, seen } = silent();
    files.end("another core");
    files.prepare("phone:x");
    expect(seen.made).toBe(0);
  });
});

describe("a memory card changed in the page", () => {
  it("is changed in a worker of its own, all or none, too much told before a file is given", async () => {
    FakeCardChange.given = [];
    const p = page();
    const when = new Date(2005, 0, 2, 3, 4, 6).getTime();
    const song = { name: "Song.mp3", time: when, file: new Blob(["abc"]) };
    const added = await p.files.changeCard(new Blob(["Music files/Old.mp3"]), {
      add: { folder: ["Music files"], files: [song] },
    });
    expect(await added.card.text()).toBe("Music files/Old.mp3\nMusic files/Song.mp3");
    expect(added.put).toEqual(["Music files/Song.mp3"]);
    expect(FakeCardChange.given).toEqual([{ name: "Song.mp3", year: 2005, time: [1, 2, 3, 4, 6] }]);
    const gone = await p.files.changeCard(added.card, { delete: [{ folder: ["Music files"], name: "Old.mp3" }] });
    expect(await gone.card.text()).toBe("Music files/Song.mp3");
    expect(gone.put).toEqual([]);
    const left = gone.card;
    const big = { name: "Big.mp3", time: when, file: new Blob(["x".repeat(11)]) };
    await expect(p.files.changeCard(left, { add: { folder: [], files: [big] } })).rejects.toThrow(
      "The files need 11 bytes.",
    );
    expect(FakeCardChange.given).toHaveLength(1);
    const own = await p.files.changeCard(left, { add: { folder: null, files: [song] } });
    expect(own.put).toEqual(["Sounds/Song.mp3"]);
    await expect(p.files.changeCard(left, { delete: [{ folder: ["Music files"], name: "Old.mp3" }] })).rejects.toThrow(
      "A file to delete is no longer on the memory card.",
    );
    // a folder made, and one deleted with what is in it
    const made = await p.files.changeCard(left, { make: { folder: ["Music files"], name: "New ones" } });
    expect(await made.card.text()).toBe("Music files/Song.mp3\nMusic files/New ones/");
    expect(made.put).toEqual(["Music files/New ones"]);
    const none = await p.files.changeCard(made.card, { delete: [], folders: [["Music files"]] });
    expect(await none.card.text()).toBe("");
    // each a worker of its own, ended once it answered
    expect(p.made()).toBe(7);
    expect(p.ended).toHaveLength(7);
  });

  it("is read a block at a time, whatever its size, as the files put on it are", async () => {
    const p = page();
    // a card's file and a song that are each more than a block and no whole number of them
    const old = `Music files/${"Old".repeat(1_000_000)}.mp3`;
    const song = { name: "Song.mp3", time: 0, file: new Blob(["x".repeat(2_500_000)]) };
    FakeCardChange.room = song.file.size;
    const reads = refuseLargeReads();
    try {
      const { card, put } = await p.files.changeCard(new Blob([old]), { add: { folder: null, files: [song] } });
      expect(put).toEqual(["Sounds/Song.mp3"]);
      expect(new TextDecoder().decode(await reads.whole(card)) === `${old}\nSounds/Song.mp3`).toBe(true);
      expect(reads.refused).toEqual([]);
    } finally {
      reads.end();
      FakeCardChange.room = 10;
    }
  });
});

describe("a phone's files by the core's host", () => {
  it("asks by the core's commands and takes the answers by their request", async () => {
    const sent: Command[] = [];
    const takes: ((e: never, blob: Blob | null) => boolean)[] = [];
    const files = new CoreFiles({
      send: (c) => sent.push(c),
      ask: (c, take) => {
        sent.push(c);
        takes.push(take);
      },
    });
    files.open("");
    files.refresh("");
    files.close("");
    files.cancel("");
    const b = files.bytes("", "a", 9);
    expect(takes[0]?.({ type: "file_bytes", key: "", id: "a" } as never, new Blob(["x"]))).toBe(true);
    expect(await (await b).text()).toBe("x");
    const none = files.bytes("", "a");
    expect(takes[1]?.({ type: "file_bytes", key: "", id: "a", error: "gone" } as never, null)).toBe(true);
    await expect(none).rejects.toThrow("gone");
    const s = files.save("", ["a"]);
    const left_out = [{ name: "b.jpg", why: "the disk is full" }];
    const saved = { key: "", name: "a.jpg", path: "C:/a.jpg", files: 1, bytes: 3, left_out, missed: ["b"] };
    expect(takes[2]?.({ type: "files_saving", key: "", done: 0, of: 1 } as never, null)).toBe(false);
    expect(takes[2]?.({ type: "files_saved", ...saved } as never, null)).toBe(true);
    expect(await s).toEqual(saved);
    const x = files.export("", { groups: ["photos"], prebuilt: false, zip: true });
    expect(takes[3]?.({ type: "failed", message: "no phone" } as never, null)).toBe(true);
    await expect(x).rejects.toThrow("no phone");
    expect(sent.map((c) => c.type)).toEqual([
      "open_files",
      "refresh_files",
      "close_files",
      "cancel_files",
      "file_bytes",
      "file_bytes",
      "save_files",
      "export_files",
    ]);
  });
});

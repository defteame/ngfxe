// SPDX-License-Identifier: MPL-2.0
// A phone's files worker: a module worker that runs the files module (src/emulator/apps/ngfxe-web-files, put in
// ../../wasm by `cargo xtask web`) for one phone, started by ./page.ts when the page opens its files and ended when it
// closes them. The core's worker hands it the phone's flash over a port; the page asks it for a file's bytes, a save or
// an export. One thing at a time, in order, but a save, which lets the rest in between its files: a file the phone is
// still writing is waited for until the flash shows it settled.

import type { FilesSaved, FilesSaving, FilesView, PersonalData } from "../generated/protocol.ts";
import { errorText } from "../images/rust-str.ts";
import type { CardChange as Changer, NewCard, PhoneFiles, SaveStep } from "../../wasm/ngfxe_web_files.js";
import type { Port } from "../worker/layer.ts";
import type { About, CardChange, CardChanged, Feed, FilesIn, FilesOut, NewMemoryCard } from "./messages.ts";

/** What the files module's glue exports (`../../wasm/ngfxe_web_files.d.ts`). */
export interface FilesGlue {
  default: () => Promise<unknown>;
  PhoneFiles: new (key: string, name: string, model: string, firmware: string, drive?: string | null) => PhoneFiles;
  NewCard: new () => NewCard;
  CardChange: new (card: Uint8Array) => Changer;
  card_of_image: (image: Uint8Array) => Uint8Array;
}

/** Gives the memory of `bytes`, which nothing reads again, back at once where the browser can: a phone's memory and a
 *  save's files are more than it should hold until it next looks for what is no longer used. */
function giveBack(bytes: ArrayBuffer & { transfer?: (length: number) => ArrayBuffer }): void {
  bytes.transfer?.(0);
}

/** How many bytes of a save this worker gathers before the browser takes them. */
export const PIECE_BYTES = 8 << 20;

/** The file a save makes, handed to the browser piece by piece: made of all its parts at once, a browser holds the
 *  whole file several times while it takes them. A piece is read back before the next is gathered: by then the browser
 *  has it, and one that has no room for it says so. */
class Gathered {
  private pieces: Blob[] = [];
  private parts: Uint8Array<ArrayBuffer>[] = [];
  private bytes = 0;

  /** More of the file; false where the browser has no room for it. */
  async add(parts: readonly Uint8Array<ArrayBuffer>[]): Promise<boolean> {
    for (const b of parts) {
      this.parts.push(b);
      this.bytes += b.length;
    }
    return this.bytes < PIECE_BYTES || (await this.hand());
  }

  /** The file, whole; null where the browser has no room for it. */
  async file(type: string): Promise<Blob | null> {
    return (await this.hand()) ? new Blob(this.pieces, { type }) : null;
  }

  private async hand(): Promise<boolean> {
    if (this.parts.length === 0) return true;
    try {
      const piece = new Blob(this.parts);
      for (const b of this.parts) giveBack(b.buffer);
      this.parts = [];
      this.bytes = 0;
      await piece.slice(-1).arrayBuffer();
      this.pieces.push(piece);
      return true;
    } catch {
      return false;
    }
  }
}

/** A moment by the person's clock, as the module takes it. */
function civil(ms: number): [number, Uint8Array] {
  const d = new Date(ms);
  const rest = [d.getMonth() + 1, d.getDate(), d.getHours(), d.getMinutes(), d.getSeconds()];
  return [d.getFullYear(), new Uint8Array(rest)];
}

/** The largest card the apps offer, megabytes: a card of files with no size asked is the smallest that holds them, up to
 *  it (`ngfxe_app_files::card::OFFERED_MB`). */
const LARGEST_MB = 128;

/** A memory card as its file: a new one of `mb` megabytes (0: the smallest offered that holds them) with `files` on it, or
 *  the one whose image the person chose. */
async function newCard(glue: FilesGlue, { from, mb = 0, files = [] }: NewMemoryCard): Promise<Blob> {
  if (from === "image") {
    const image = files[0]?.file;
    if (image === undefined) throw new Error("No image was chosen.");
    await glue.default();
    return new Blob([glue.card_of_image(new Uint8Array(await image.arrayBuffer())) as Uint8Array<ArrayBuffer>]);
  }
  // the largest card holds less: nothing is read that cannot go on one
  const most = mb > 0 ? mb : LARGEST_MB;
  if (files.reduce((n, f) => n + f.file.size, 0) > most * 1_100_000) {
    throw new Error(`The files are larger than a memory card of ${String(most)} MB.`);
  }
  await glue.default();
  const card = new glue.NewCard();
  for (const f of files) {
    card.add(f.path, new Uint8Array(await f.file.arrayBuffer()), ...civil(f.file.lastModified));
  }
  return new Blob([card.make(mb, ...civil(Date.now())) as Uint8Array<ArrayBuffer>]);
}

/** The memory card whose file is `card` changed as a card reader changes it (`ngfxe_app_files::card`): the files put into
 *  the folder, each with the time it was last changed, a folder made, or files and folders deleted; all of them or none.
 *  Its file as it is then. */
async function changeCard(glue: FilesGlue, card: Blob, change: CardChange): Promise<CardChanged> {
  await glue.default();
  const c = new glue.CardChange(new Uint8Array(await card.arrayBuffer()));
  let put: readonly string[] = [];
  try {
    if ("add" in change) {
      const { files } = change.add;
      const folder = change.add.folder === null ? undefined : [...change.add.folder];
      // nothing is read that cannot go on the card: what they take as it holds them, counted first
      const too = c.too_much(
        folder,
        files.map((f) => f.name),
        BigUint64Array.from(files, (f) => BigInt(f.file.size)),
      );
      if (too !== undefined) throw new Error(too);
      for (const f of files) c.give(f.name, new Uint8Array(await f.file.arrayBuffer()), ...civil(f.time));
      put = c.add(folder, ...civil(Date.now()));
    } else if ("make" in change) {
      put = [c.add_folder([...change.make.folder], change.make.name, ...civil(Date.now()))];
    } else {
      for (const f of change.delete) c.delete([...f.folder], f.name);
      for (const f of change.folders ?? []) c.delete_folder([...f]);
    }
    return { card: new Blob([c.file() as Uint8Array<ArrayBuffer>]), put };
  } finally {
    c.free();
  }
}

/** How long a save waits in all for files the phone is still writing, ms: several writes of the kept state. */
export const WRITING_MS = 90_000;

/** How often a save says how far it is, ms. */
const SAY_MS = 100;

/** Runs this worker over `glue` (module head); `scope` is the worker's own, or a test's. */
export function runFilesWorker(glue: FilesGlue, scope: Port = self as unknown as Port, writingMs = WRITING_MS): void {
  let files: PhoneFiles | null = null;
  let broken = false;
  let cancelled = false;
  let saving = false;
  /** A save waits for the next flash. */
  let wake: (() => void) | null = null;
  /** The work in hand, in order: the flash and the page's asks. */
  let queue: Promise<void> = Promise.resolve();

  const post = (m: FilesOut) => {
    scope.postMessage(m, []);
  };
  const broke = (e: unknown) => {
    broken = true;
    post({ type: "broken", why: errorText(e) });
  };
  /** `f` in its turn; what it throws ends the worker's work (a trap leaves the module unusable). */
  const then = (f: () => void | Promise<void>) => {
    queue = queue.then(() => (broken ? undefined : f())).catch(broke);
  };
  const news = (p: PhoneFiles) => {
    const v = p.news();
    if (v !== undefined) post({ type: "view", view: JSON.parse(v) as FilesView });
  };

  async function start(about: About, port: MessagePort): Promise<void> {
    await glue.default();
    const p = new glue.PhoneFiles(about.key, about.name, about.model, about.firmware, about.card_drive);
    files = p;
    port.onmessage = (ev: MessageEvent) => {
      then(() => {
        post({ type: "busy" });
        const m = ev.data as Feed;
        feed(p, m, port);
        if ("bytes" in m) giveBack(m.bytes);
        news(p);
        post({ type: "idle" });
        wake?.();
      });
    };
  }

  function feed(p: PhoneFiles, m: Feed, port: MessagePort): void {
    switch (m.type) {
      case "flash":
        p.flash(
          m.source,
          m.at,
          m.whole,
          m.running,
          m.paused,
          m.followed,
          m.guest_us,
          m.blocks,
          m.changed,
          new Uint8Array(m.bytes),
        );
        break;
      case "images":
        p.images(new Uint8Array(m.bytes));
        break;
      case "card":
        p.card(new Uint8Array(m.bytes), m.guest_us);
        break;
      case "sim":
        p.sim(new Uint8Array(m.bytes));
        break;
      case "prebuilt":
        p.prebuilt(m.tsv);
        break;
      case "image": {
        let tsv: string;
        try {
          tsv = p.prebuilt_of(new Uint8Array(m.bytes), m.factory === true);
        } catch (e) {
          // a trap is the module's end; an image without a file store tells nothing apart, and the listing says so
          if (e instanceof WebAssembly.RuntimeError) throw e;
          break;
        }
        port.postMessage({ prebuilt: tsv });
        break;
      }
      case "dropped":
        p.dropped(m.state);
        break;
      case "failed":
        p.failed(m.why);
        break;
    }
  }

  /** The next flash, or `ms` gone: whether one came. */
  const flashWithin = (ms: number) =>
    new Promise<boolean>((ok) => {
      const t = setTimeout(() => {
        wake = null;
        ok(false);
      }, ms);
      wake = () => {
        wake = null;
        clearTimeout(t);
        ok(true);
      };
    });

  /** A save begun in the module, to its end: the file gathered, what it did said. */
  async function save(p: PhoneFiles, id: number): Promise<void> {
    const gathered = new Gathered();
    const until = performance.now() + writingMs;
    let said = 0;
    const say = () => {
      const s = p.progress();
      if (s !== undefined) post({ type: "saving", id, saving: JSON.parse(s) as FilesSaving });
      said = performance.now();
    };
    const noRoom = () => {
      post({ type: "no_room", id });
    };
    const end = async (name: string, type: string, off: boolean) => {
      const s = p.end(name, off);
      if (s === undefined) throw new Error("the save ended twice");
      const saved = JSON.parse(s) as FilesSaved;
      const none = off || saved.files === 0;
      const blob = none ? null : await gathered.file(type);
      if (none || blob !== null) post({ type: "saved", id, saved, blob });
      else noRoom();
    };
    say();
    for (;;) {
      if (cancelled) {
        await end("", "", true);
        return;
      }
      let s: SaveStep;
      try {
        s = p.next();
      } catch (e) {
        // no memory for a file's bytes
        if (!(e instanceof RangeError)) throw e;
        noRoom();
        return;
      }
      if (s.waiting) {
        say();
        const left = until - performance.now();
        if (s.paused || left <= 0 || !(await flashWithin(left))) p.give_up();
        continue;
      }
      const taken = await gathered.add((s.parts ?? []) as Uint8Array<ArrayBuffer>[]);
      if (!taken) {
        noRoom();
        return;
      }
      if (s.name !== undefined) {
        await end(s.name ?? "", s.type ?? "", false);
        return;
      }
      if (performance.now() - said >= SAY_MS) {
        say();
        // the flash and a cancel get their turn
        await new Promise((ok) => setTimeout(ok, 0));
      }
    }
  }

  /** Begins a save or an export with `begin`, unless one is under way. */
  function begin(id: number, f: (p: PhoneFiles) => void): void {
    const p = files;
    if (p === null) return;
    if (saving) {
      post({ type: "refused", id, why: "Another save of this phone's files is under way" });
      return;
    }
    saving = true;
    cancelled = false;
    try {
      f(p);
    } catch (e) {
      saving = false;
      throw e;
    }
    // not in the queue: the flash it may wait for comes through that
    void save(p, id)
      .catch(broke)
      .finally(() => {
        saving = false;
      });
  }

  scope.onmessage = (ev: MessageEvent) => {
    const m = ev.data as FilesIn;
    // the module is ./worker.ts's
    if (m.type === "module") return;
    if (m.type === "cancel") {
      cancelled = true;
      wake?.();
      return;
    }
    then(() => {
      if (m.type === "start") return start(m.about, m.port);
      if (m.type === "card" || m.type === "card_change") {
        const made =
          m.type === "card"
            ? newCard(glue, m.card).then((card) => ({ card, put: [] }))
            : changeCard(glue, m.card, m.change);
        return made.then(
          ({ card: blob, put }) => {
            post({ type: "card", blob, ...(put.length === 0 ? {} : { put }) });
          },
          (e: unknown) => {
            post({ type: "no_card", why: errorText(e) });
          },
        );
      }
      const p = files;
      if (p === null) return undefined;
      const personalOf = (d: PersonalData | undefined) => (d === undefined ? undefined : JSON.stringify(d));
      if (m.type === "save") {
        begin(m.id, (f) => {
          f.save(m.ids, personalOf(m.personal), m.today);
        });
      } else if (m.type === "export") {
        begin(m.id, (f) => {
          f.export(m.groups, m.prebuilt, m.drives, personalOf(m.personal), m.today);
        });
      } else {
        try {
          const b = p.bytes(m.file, m.max);
          const blob = new Blob([b.bytes as Uint8Array<ArrayBuffer>], { type: b.type });
          post({ type: "bytes", id: m.id, blob, ...(b.total === undefined ? {} : { total: b.total }) });
        } catch (e) {
          if (e instanceof WebAssembly.RuntimeError) throw e;
          post({ type: "refused", id: m.id, why: errorText(e) });
        }
      }
      return undefined;
    });
  };
}

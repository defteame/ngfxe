// SPDX-License-Identifier: MPL-2.0
// A phone's own files in the browser (./files.ts): a worker for each phone whose files are open (./run.ts), started when
// the page opens them, so a page that never does never downloads the files module. The core's worker hands each worker
// the phone's flash over a port of their own, made here: the flash crosses no page.
//
// A worker is ended when its files are closed, when it reads longer than `READ_MS`, and when its module fails: a phone's
// flash can hold anything, and nothing in it may stop the page or a running phone. One that says no word (`BEGIN_MS`: its
// module or the phone's flash does not come) or nothing more of a save (`SAVE_MS`) is ended too: nothing here waits for
// good. The listing then says the files could not be read. *Refresh* starts a new worker where the last was ended or has
// said no word yet. Files closed while a save of them runs are let go once it is done.

import { noRoomError } from "../answers.ts";
import type { CoreEventName, CoreEvents } from "../api.ts";
import type { Command, FilesSaved, FilesView, PersonalData } from "../generated/protocol.ts";
import type { FilesExport, PhoneFilesHost } from "./files.ts";
import type { About, CardChange, CardChanged, FilesIn, FilesOut, NewMemoryCard } from "./messages.ts";

/** How long a worker may read one flash, or answer for a file's bytes, ms. */
export const READ_MS = 10_000;

/** How long a worker may take to say its first word, ms: its module's download is within it, and what the core was asked
 *  before. */
export const BEGIN_MS = 60_000;

/** How long a worker may say nothing while it saves, ms: longer than it waits for files the phone is writing
 *  (`WRITING_MS`, ./run.ts). */
export const SAVE_MS = 120_000;

/** How often the phone's flash is read again while a save waits for files the phone is writing, ms: sooner than the kept
 *  state's own pace. */
const NUDGE_MS = 3_000;

/** What the listing says when its worker was ended. */
const UNREAD = "This phone's files could not be read";

/** How a wait for the listing ends: the files it is of, why there is none, or the person stopped it. */
type Told = { files: Open } | { why: string } | "stopped";

/** The worker, as this side needs it (a test gives its own). */
export interface FilesWorker {
  onmessage: ((ev: MessageEvent) => void) | null;
  onerror: ((ev: ErrorEvent) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
  terminate(): void;
}

/** What the client lends `PageFiles`. */
export interface PageLink {
  /** A command for the core, a port transferred with it. */
  send(command: Command, port?: MessagePort): void;
  emit<K extends CoreEventName>(type: K, e: CoreEvents[K]): void;
  /** The phone `key` names: its name, model and firmware. */
  about(key: string): About;
}

interface Waiting {
  ok: (v: never) => void;
  fail: (e: Error) => void;
  /** Ends the worker when the answer is late. */
  timer?: ReturnType<typeof setTimeout>;
  save: boolean;
}

/** One phone's open files. */
interface Open {
  key: string;
  worker: FilesWorker | null;
  /** The page shows them (else they were opened for an export alone, or to prepare the phone). */
  shown: boolean;
  view: FilesView | null;
  waiting: Map<number, Waiting>;
  busy: ReturnType<typeof setTimeout> | null;
  /** Ends the worker that says no word; null once it did. */
  silent: ReturnType<typeof setTimeout> | null;
  /** A save waits for files the phone is writing: its flash is read again when this runs out. */
  nudge: ReturnType<typeof setTimeout> | null;
  /** What waits for the listing: an export, or a phone being prepared. */
  ready: ((told: Told) => void)[];
}

/** Today, the person's (`2026-12-07`). */
function today(): string {
  const d = new Date();
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/** A phone's files by this page's workers (module head). */
export class PageFiles implements PhoneFilesHost {
  readonly adds = "phone_files";
  private readonly opened = new Map<string, Open>();
  private next = 1;
  /** The core ended: no flash comes any more. */
  private over = false;
  private readonly make: () => FilesWorker;
  private readonly link: PageLink;
  private readonly readMs: number;

  constructor(make: () => FilesWorker, link: PageLink, readMs: number = READ_MS) {
    this.make = make;
    this.link = link;
    this.readMs = readMs;
  }

  open(key: string): void {
    const o = this.opened.get(key);
    if (o?.worker) {
      o.shown = true;
      if (o.view) this.show(o, o.view);
      return;
    }
    this.start(key, true);
  }

  refresh(key: string): void {
    const o = this.opened.get(key);
    if (o === undefined) return;
    if (o.worker !== null && o.silent === null) {
      this.link.send({ type: "refresh_files", key });
      return;
    }
    this.again(o);
  }

  close(key: string): void {
    const o = this.opened.get(key);
    if (o === undefined) return;
    o.shown = false;
    this.letGo(o);
  }

  cancel(key: string): void {
    const o = this.opened.get(key);
    if (o === undefined) return;
    // an export that waits for the listing has not reached the worker
    for (const f of o.ready.splice(0)) f("stopped");
    o.worker?.postMessage({ type: "cancel" } satisfies FilesIn);
    this.letGo(o);
  }

  bytes(key: string, id: string, max?: number): Promise<Blob> {
    const o = this.opened.get(key);
    if (o === undefined) return Promise.reject(new Error("This phone's files are not open"));
    return this.ask<Blob>(o, (n) => ({ type: "bytes", id: n, file: id, ...(max === undefined ? {} : { max }) }), false);
  }

  save(key: string, ids: readonly string[], personal?: PersonalData): Promise<FilesSaved> {
    const o = this.opened.get(key);
    if (o === undefined) return Promise.reject(new Error("This phone's files are not open"));
    const beside = personal === undefined ? {} : { personal };
    return this.ask<FilesSaved>(o, (id) => ({ type: "save", id, ids: [...ids], ...beside, today: today() }), true);
  }

  async export(key: string, what: FilesExport): Promise<FilesSaved> {
    const o = await this.listed(key);
    if (o === null) {
      const saved: FilesSaved = { key, name: "", cancelled: true, files: 0, bytes: 0 };
      this.link.emit("files_saved", { type: "files_saved", ...saved });
      return saved;
    }
    const { groups, prebuilt, drives = false, personal } = what;
    const of = { groups, prebuilt, drives, ...(personal === undefined ? {} : { personal }) };
    return this.ask<FilesSaved>(o, (id) => ({ type: "export", id, ...of, today: today() }), true);
  }

  prepare(key: string): void {
    if (this.over) return;
    void this.listed(key).then(
      (o) => {
        if (o !== null) this.letGo(o);
      },
      () => undefined,
    );
  }

  async newCard(card: NewMemoryCard): Promise<Blob> {
    return (await this.cardBy({ type: "card", card }, "made")).card;
  }

  changeCard(card: Blob, change: CardChange): Promise<CardChanged> {
    return this.cardBy({ type: "card_change", card, change }, "changed");
  }

  /** A memory card's file from a worker of its own, which `ask` asks for: one `done` (made, or changed). */
  private cardBy(ask: FilesIn, done: "made" | "changed"): Promise<CardChanged> {
    return new Promise<CardChanged>((ok, fail) => {
      const w = this.make();
      const over = (f: () => void) => {
        clearTimeout(late);
        w.terminate();
        f();
      };
      const late = setTimeout(() => {
        over(() => {
          fail(new Error(`The memory card was not ${done} in time.`));
        });
      }, SAVE_MS);
      w.onmessage = (ev: MessageEvent) => {
        const m = ev.data as FilesOut;
        if (m.type === "card") {
          over(() => {
            ok({ card: m.blob, put: m.put ?? [] });
          });
        } else if (m.type === "no_card" || m.type === "broken") {
          over(() => {
            fail(new Error(m.why));
          });
        }
      };
      w.onerror = (ev: ErrorEvent) => {
        ev.preventDefault();
        over(() => {
          fail(new Error(`The memory card could not be ${done === "made" ? "made" : "changed"}.`));
        });
      };
      w.postMessage(ask);
    });
  }

  end(why: string): void {
    this.over = true;
    for (const o of this.opened.values()) this.stop(o, why);
    this.opened.clear();
  }

  /** The files of `key`, opened for this alone where the page has not, once they are listed; null: stopped before. */
  private async listed(key: string): Promise<Open | null> {
    let o = this.opened.get(key);
    if (!o?.worker) o = this.start(key, o?.shown ?? false);
    const at = o;
    if (at.view?.state === "ready") return at;
    const told = await new Promise<Told>((ok) => {
      at.ready.push(ok);
      // files that could not be read are tried again
      if (at.view?.state === "failed") this.refresh(key);
    });
    if (told === "stopped") return null;
    if ("files" in told) return told.files;
    const left = this.opened.get(key);
    if (left !== undefined) this.letGo(left);
    throw new Error(told.why);
  }

  /** Another worker for `o`, whose own is ended: what waits for the listing waits for the new one's. */
  private again(o: Open): void {
    const ready = o.ready.splice(0);
    this.stop(o, UNREAD);
    this.start(o.key, o.shown).ready.push(...ready);
  }

  private start(key: string, shown: boolean): Open {
    const o: Open = {
      key,
      worker: null,
      shown,
      view: null,
      waiting: new Map(),
      busy: null,
      silent: null,
      nudge: null,
      ready: [],
    };
    this.opened.set(key, o);
    this.show(o, { key, state: "reading", source: "kept", prebuilt: false, files: [] });
    const w = this.make();
    o.worker = w;
    w.onmessage = (ev: MessageEvent) => {
      if (o.worker === w) this.take(o, ev.data as FilesOut);
    };
    w.onerror = (ev: ErrorEvent) => {
      ev.preventDefault();
      if (o.worker === w) this.fail(o);
    };
    const c = new MessageChannel();
    w.postMessage({ type: "start", about: this.link.about(key), port: c.port2 } satisfies FilesIn, [c.port2]);
    // the read's own time starts at `busy`
    o.silent = setTimeout(() => {
      this.fail(o);
    }, BEGIN_MS);
    this.link.send({ type: "open_files", key }, c.port1);
    return o;
  }

  /** The listing to the page, where it shows these files. */
  private show(o: Open, view: FilesView): void {
    o.view = view;
    if (o.shown) this.link.emit("files", { type: "files", ...view });
    if (view.state === "ready" || view.state === "failed") {
      const told = view.state === "ready" ? { files: o } : { why: view.error ?? UNREAD };
      for (const f of o.ready.splice(0)) f(told);
    }
  }

  private take(o: Open, m: FilesOut): void {
    // a worker that speaks is at work: a save's time starts again
    for (const w of o.waiting.values()) if (w.save) this.patience(o, w, SAVE_MS);
    this.heard(o);
    switch (m.type) {
      case "busy":
        this.calm(o);
        o.busy = setTimeout(() => {
          this.fail(o);
        }, this.readMs);
        return;
      case "idle":
        this.calm(o);
        return;
      case "view":
        this.show(o, m.view);
        return;
      case "saving":
        this.link.emit("files_saving", { type: "files_saving", ...m.saving });
        if ((m.saving.waiting ?? []).length > 0) {
          o.nudge ??= setTimeout(() => {
            o.nudge = null;
            this.link.send({ type: "refresh_files", key: o.key });
          }, NUDGE_MS);
        }
        return;
      case "broken":
        this.fail(o);
        return;
      case "card":
      case "no_card":
        // a card is made by a worker of its own (`newCard`)
        return;
      default:
        break;
    }
    const w = o.waiting.get(m.id);
    if (w === undefined) return;
    o.waiting.delete(m.id);
    clearTimeout(w.timer);
    if (m.type === "refused") {
      w.fail(new Error(m.why));
    } else if (m.type === "no_room") {
      w.fail(noRoomError());
      if (o.shown) {
        // the memory it took goes with its worker alone
        this.again(o);
        return;
      }
    } else if (m.type === "bytes") {
      (w.ok as (b: Blob) => void)(m.blob);
    } else {
      // the file as any of the core's: the app saves it as it saves an export
      if (m.blob !== null) {
        this.link.emit("download", { type: "download", name: m.saved.name, blob: m.blob });
      }
      this.link.emit("files_saved", { type: "files_saved", ...m.saved });
      (w.ok as (s: FilesSaved) => void)(m.saved);
    }
    this.letGo(o);
  }

  private calm(o: Open): void {
    if (o.busy !== null) clearTimeout(o.busy);
    o.busy = null;
  }

  private heard(o: Open): void {
    if (o.silent !== null) clearTimeout(o.silent);
    o.silent = null;
  }

  /** An answer within `ms` from now, or the worker is ended. */
  private patience(o: Open, w: Waiting, ms: number): void {
    clearTimeout(w.timer);
    w.timer = setTimeout(() => {
      this.fail(o);
    }, ms);
  }

  private ask<T>(o: Open, make: (id: number) => FilesIn, save: boolean): Promise<T> {
    const worker = o.worker;
    if (worker === null) return Promise.reject(new Error(UNREAD));
    const id = this.next++;
    return new Promise<T>((ok, fail) => {
      const w: Waiting = { ok, fail, save };
      // a save says how far it is: its time is from the last it said
      this.patience(o, w, save ? SAVE_MS : this.readMs);
      o.waiting.set(id, w);
      worker.postMessage(make(id));
    });
  }

  /** The worker was too slow, or its module failed: ended, and the listing says so. */
  private fail(o: Open): void {
    this.stop(o, UNREAD);
    this.link.send({ type: "close_files", key: o.key });
    this.show(o, {
      key: o.key,
      state: "failed",
      source: o.view?.source ?? "kept",
      prebuilt: false,
      files: [],
      error: UNREAD,
    });
  }

  private stop(o: Open, why: string): void {
    this.calm(o);
    this.heard(o);
    if (o.nudge !== null) clearTimeout(o.nudge);
    o.nudge = null;
    o.worker?.terminate();
    o.worker = null;
    const all = [...o.waiting.values()];
    o.waiting.clear();
    for (const w of all) {
      clearTimeout(w.timer);
      w.fail(new Error(why));
    }
    for (const f of o.ready.splice(0)) f({ why });
  }

  /** Files nobody shows and nothing is asked of are let go. */
  private letGo(o: Open): void {
    if (o.shown || o.waiting.size > 0 || o.ready.length > 0 || this.opened.get(o.key) !== o) return;
    this.opened.delete(o.key);
    if (o.worker !== null) {
      this.stop(o, UNREAD);
      this.link.send({ type: "close_files", key: o.key });
    }
  }
}

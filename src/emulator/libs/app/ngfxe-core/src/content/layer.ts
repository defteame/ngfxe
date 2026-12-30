// SPDX-License-Identifier: MPL-2.0
// Installing content in the core's worker (`docs/architecture/apps.md#content-install`): a Java app, a picture or a
// tone dropped on the phone, installed as a PC installs it over the phone's cable. The protocol's `install` (files
// alongside) and `content` commands are answered here, in front of the core's module, which never sees them: the PC is
// outside the machine module and its size budget. So are `read_personal` and `stop_personal`, which read the phone's
// contacts, messages, calendar and calls over the same cable between the installs, and `delete_files` and `stop_delete`,
// which have the phone delete files of its own; and `synchronise` and `stop_synchronise`, which make its contacts and
// calendar the same as what the operator's Sync service keeps.
//
// - **The PC's own module** (src/emulator/apps/ngfxe-web-pc: the install flow the desktop and the CLI run, and the PC's
//   engines) is loaded the first time a page needs it: something is installed, or a phone that sends files opens its
//   infrared or Bluetooth (a page that never does either never downloads it). A virtual PC is made for the running phone
//   from what the core's handle says of it (`pc_ident`: its image's identity, its board's links, its number; a phone
//   started again gets a new PC).
// - **The cable**: the layer gives the core the hook the phone's driver calls once a slice while the PC has work: the
//   guest time and each cable's news go in (the phone's bytes while the PC holds it, notes on its waiting work, a
//   restore), and the PC's bytes, the links it wants and its step messages come out, all within the slice on guest
//   time. A phone whose contacts are read from its memory has that part of it handed over the same way. The machine
//   never waits for the page, and a run's bytes are the same at 1× and at full speed. The hook calls nothing of the
//   core's module (the core is in hand while it runs).
// - **The queue** goes to the page as the `content` event whenever it changes (each item's route, its stage, the
//   phone's words); the PC's steps go into the phone's log through the core, as the desktop's do.
// - **Personal data** goes to the page as `personal` (how far each list is) and `personal_found` (a list, read). This
//   layer keeps none of it, and none of it is logged.
// - **A phone that sends files** (its face's `sends`) finds the PC from its start: the hook says that the PC is there on
//   those links, and is called again only while the two have business. The PC's module is loaded once the phone opens
//   such a link. What the phone says before the PC is made waits, and the phone with it (the hook answers `late`): a
//   phone looks for a computer for a few seconds and then says that it couldn't send. It waits `WAIT_MS` at most.
// - **What the phone sends to the PC** (over infrared or Bluetooth, or uploaded to the operator's picture server) stays in
//   the PC's module and goes to the page as `received`: which files, how far each is. Their bytes go out only when the page
//   asks for one's (`file_bytes`) or the person saves them (`save_files`, answered by a download), by ids that no file of
//   the phone's own has (`isReceived`); `clear_received` lets them go.
// - **The headset** beside a phone with Bluetooth (`headset`) is on the phone's air with the PC, in the PC's module: how it
//   stands goes to the page as `headset`. The phone's PC is made for it where there is none.
// - **A synchronisation** borrows the phone's Sync service from the core: the hook's answer asks for a copy, its next
//   arguments bring it, and a later answer gives it back. How it goes is `pc_sync`.
// - A failure of the PC's module (it did not load, or it trapped) is reported as a notice; the machine runs on. A load
//   that does not end is a failure too, and the next request loads it again.
// - The requests are taken one after another, but a stop: it is taken at once, and ends what still waits for its turn.

import type {
  ContentView,
  Event,
  FilesDeleted,
  FolderMade,
  FilesDeleting,
  FilesSaved,
  HeadsetCmd,
  HeadsetView,
  PcPhone,
  PcSync,
  PersonalFound,
  PersonalList,
  PersonalRow,
  PersonalView,
  QueueCmd,
  ReceivedView,
  SendsFiles,
  Via,
} from "../generated/protocol.ts";
import { blobBytes } from "../blob-bytes.ts";
import { PROTOCOL } from "../generated/protocol.ts";
import { errorText } from "../images/rust-str.ts";
import { isReceived } from "../phone-files/received.ts";
import { type CoreModule, type Port, commandOf, interpose } from "../worker/layer.ts";
import { Stalled, within } from "../worker/stall.ts";

/** The core's handle (its module's `start` returns it: `CoreHandle`). */
export interface CoreHandle {
  pc_ident(): PcPhone | undefined;
  set_pc_hook(hook: ((...args: never[]) => unknown) | null | undefined): void;
  pc_wake(): void;
}

/** The PC module's virtual PC (its glue's `VirtualPc`, `../../wasm/ngfxe_web_pc.d.ts`). */
export interface VirtualPc {
  add(names: string[], files: Uint8Array[], dates: (number | null)[], folder: string | undefined): void;
  command(json: string): void;
  exchange(...args: never[]): unknown;
  view(): string | undefined;
  read_personal(lists: string): void;
  stop_personal(): void;
  personal(): string | undefined;
  personal_found(): string[];
  delete_files(files: string, folders: string): void;
  make_folder(into: string, name: string): void;
  folders_made(): string[];
  stop_delete(): void;
  deleting(): string | undefined;
  deleted(): string[];
  synchronise(restart: boolean, air: boolean, over?: string): void;
  stop_synchronise(): void;
  synchronised(): string | undefined;
  received(): string | undefined;
  clear_received(ids: string[]): void;
  headset(cmd: string): void;
  headset_view(): string | undefined;
  received_file(id: string): PhoneSent | undefined;
  received_download(ids: string[], today: string): PhoneSentDownload | undefined;
  free(): void;
}

/** A file the phone sent (the glue's own type of this name). */
export interface PhoneSent {
  name: string;
  mime: string;
  bytes: Uint8Array<ArrayBuffer>;
}

/** Files the phone sent as one download (the glue's own type of this name). */
export interface PhoneSentDownload extends PhoneSent {
  files: number;
  size: number;
}

/** The PC module, loaded and instantiated. */
export interface PcModule {
  VirtualPc: new (product: string, version: string, links: number, memory: boolean) => VirtualPc;
}

/** How the layer loads the PC's module: the browser's own (`./load.ts`), or a test's, or Node's. */
export type LoadPc = () => Promise<PcModule>;

/** How long the PC's module may take to load, ms: a slow line's download, not one that stalled (./load.ts). */
export const LOAD_MS = 120_000;

/** How long the phone stands still at most for a PC still being made, ms. */
export const WAIT_MS = 5_000;
/** How long after the PC's module did not load a phone that has something for the PC loads it again, ms. */
export const AGAIN_MS = 30_000;

/** What the hook answers when there is no PC to ask: nothing to send, nothing wanted. */
const IDLE = {
  out: [],
  want: 0,
  there: 0,
  cable_in: false,
  cable_again: false,
  cable_free: true,
  sync_asks: false,
  sync_out: false,
  lines: [] as string[],
  busy: false,
};

/** The hook's links, in its bits' order. */
const LINKS: Via[] = ["cable", "infrared", "bluetooth", "usb"];

/** A file's bytes as they travelled with the command: a `Blob` (a `File`), an `ArrayBuffer`, a typed array. */
async function bytesOf(f: unknown): Promise<Uint8Array> {
  if (f instanceof Blob) {
    return blobBytes(f);
  }
  if (f instanceof ArrayBuffer) {
    return new Uint8Array(f);
  }
  if (ArrayBuffer.isView(f)) {
    return new Uint8Array(f.buffer, f.byteOffset, f.byteLength);
  }
  return new Uint8Array();
}

/** Why personal data is not read: no phone runs (`words::NO_PHONE`, ngfxe-app-model's src/personal.rs). */
const NO_PHONE = "Start the phone first: its contacts and messages are read while it runs.";
/** Why files are not deleted: no phone runs (`words::NO_PHONE`, ngfxe-app-model's src/files.rs). */
const NO_PHONE_TO_CHANGE = "Start the phone first: its files are changed while it runs.";
/** What is missing where the PC's module did not load. */
const NO_FILES = "Files sent from the phone don't arrive here.";
const NO_HEADSET = "There is no headset near the phone.";
/** Why a phone is not synchronised, and one that was cancelled (`words::NO_PHONE` and `words::STOPPED`, ngfxe-app-model's
 *  src/sync.rs). */
const NO_PHONE_TO_SYNC = "Start the phone first: it synchronises while it runs.";
const SYNC_STOPPED = "Cancelled. Synchronise again when you like: nothing is doubled.";
/** Why a file the phone sent is not given: it was let go, or its phone closed. */
const NOT_HERE = "This file from the phone is no longer here";

/** The day as a file's name has it, by this computer's clock: `2026-12-25`. */
function dayOf(t: Date): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${String(t.getFullYear())}-${two(t.getMonth() + 1)}-${two(t.getDate())}`;
}

/** A delete that was cancelled (`words::STOPPED`, ngfxe-app-model's src/files.rs). */
const DELETE_STOPPED = "Cancelled. The list shows what is left.";

/** The layer (module head). */
export class Content {
  private pc: VirtualPc | null = null;
  /** The phone the PC was made for (its number). */
  private phone: number | null = null;
  private module: Promise<PcModule> | null = null;
  /** Why the PC's module stopped (a trap): it installs nothing more in this worker. */
  private broken: string | null = null;
  /** The reads of personal data as the page was last told them. */
  private rows: PersonalRow[] = [];
  /** A headset is near the phone: there with its PC from the moment that is made. */
  private near = false;
  /** A headset came before the core had its phone in hand: its PC is made once it has. */
  private nearWaits = false;
  /** How the phone that opened last sends files; null where it does not. */
  private sends: SendsFiles | null = null;
  /** The phone (its number) that was told on which links the PC is there for it. */
  private told: number | null = null;
  /** The PC's module is being loaded for the phone. */
  private coming = false;
  /** Since when the phone waits for the PC, and whether it was let go on without one. */
  private waits: { since: number; over: boolean } | null = null;
  /** The PC's module did not load for the phone: not again before this. */
  private again = 0;
  /** A delete was asked for, and its end not said yet. */
  private deletes = false;
  /** A synchronisation was asked for whose turn has not come, and one the PC is at. */
  private syncAsked = false;
  private syncs = false;
  /** The page's requests, one after another (a drop reads its files before the next is queued). */
  private chain: Promise<void> = Promise.resolve();
  /** The reads (their lists) and the deletes (their files, JSON) whose turn has not come: the PC has none of them yet. A
   *  stop takes them out. */
  private readonly reads = new Set<{ lists: PersonalList[] }>();
  private readonly removals = new Set<{ files: string }>();
  private readonly out: Port;
  private readonly core: CoreHandle;
  private readonly load: LoadPc;
  private readonly loadMs: number;

  constructor(out: Port, core: CoreHandle, load: LoadPc, loadMs: number) {
    this.out = out;
    this.core = core;
    this.load = load;
    this.loadMs = loadMs;
  }

  /** A message from the page: taken here (true), or the core's. */
  fromPage(data: unknown): boolean {
    const c = commandOf(data);
    if (c?.type === "install") {
      const names = Array.isArray(c.names) ? c.names.map(String) : [];
      const beside = (data as { files?: unknown }).files;
      const files = Array.isArray(beside) ? (beside as unknown[]) : [];
      const folder = c.folder == null ? undefined : JSON.stringify(c.folder);
      this.queue(() => this.install(names, files, folder));
      return true;
    }
    if (c?.type === "content") {
      const cmd = c.cmd as QueueCmd;
      this.queue(() => this.change(cmd));
      return true;
    }
    if (c?.type === "read_personal") {
      const ask = { lists: (Array.isArray(c.lists) ? c.lists : []) as PersonalList[] };
      this.reads.add(ask);
      this.queue(() => this.read(ask));
      return true;
    }
    if (c?.type === "stop_personal") {
      this.stopReads();
      return true;
    }
    if (c?.type === "stop_delete") {
      this.stopDelete();
      return true;
    }
    if (c?.type === "synchronise") {
      const [restart, air] = [c.restart === true, c.air === true];
      const over = LINKS.find((l) => l === c.over);
      this.syncAsked = true;
      this.queue(() => this.synchronise(restart, air, over));
      return true;
    }
    if (c?.type === "stop_synchronise") {
      this.stopSync();
      return true;
    }
    if (c?.type === "delete_files") {
      const ask = { files: JSON.stringify(c.files), folders: JSON.stringify(c.folders ?? []) };
      this.removals.add(ask);
      this.queue(() => this.remove(ask));
      return true;
    }
    if (c?.type === "headset") {
      const cmd = c.cmd as HeadsetCmd;
      if (cmd.op === "near") this.near = cmd.on;
      this.queue(() => this.headset(cmd));
      return true;
    }
    if (c?.type === "make_folder" && typeof c.name === "string") {
      const { folder, name } = c;
      this.queue(() => this.makeFolder(JSON.stringify(folder), name));
      return true;
    }
    const req = (data as { req?: unknown }).req;
    if (c?.type === "file_bytes" && typeof c.id === "string" && isReceived(c.id)) {
      this.giveReceived(c.id, c.picture === true, req);
      return true;
    }
    const ids = Array.isArray(c?.ids) ? c.ids.map(String) : [];
    if (c?.type === "save_files" && ids.some(isReceived)) {
      this.saveReceived(ids, req);
      return true;
    }
    if (c?.type === "clear_received") {
      if (this.broken === null) this.pc?.clear_received(ids);
      this.flush();
      return true;
    }
    return false;
  }

  /** A message from the core: all of them are the page's. A phone that sends files is given its PC as it runs. */
  fromCore(data: unknown): boolean {
    const e = (data as { event?: Event } | null)?.event;
    if (e?.type === "opened") {
      this.near = false;
      this.nearWaits = false;
      this.sends = e.face.sends ?? null;
      this.told = null;
    }
    // the core has its phone in hand some time after the phone says that it runs: each status asks again
    const runs = e?.type === "status" || (e?.type === "state" && e.state === "running");
    if (runs && this.sends !== null && this.told === null) {
      this.queue(() => {
        this.beThere();
        return Promise.resolve();
      });
    }
    if (runs && this.nearWaits) {
      this.nearWaits = false;
      this.queue(() => this.makePc(NO_HEADSET));
    }
    return false;
  }

  /** The PC is there for the files the running phone's person sends: said to the page, and to the phone by the hook. */
  private beThere(): void {
    const id = this.core.pc_ident();
    if (id === undefined || this.sends === null || this.told !== null) return;
    this.told = id.phone;
    // a PC made for the phone meanwhile says all of it itself
    if (this.pc !== null && this.phone === id.phone) return;
    this.pc?.free();
    this.pc = null;
    this.waits = null;
    this.core.set_pc_hook(this.hook);
    this.post({ type: "received", pc: this.sends.pc, files: [] });
    this.core.pc_wake();
  }

  /** What the hook answers a phone that sends files while its PC is not made: that it is there on the phone's links. The
   *  PC's module is loaded once the phone opens one of them (`opens`) or uploads a picture, and what the phone says on it,
   *  and the picture, wait for the PC. */
  private beforePc(said: Uint8Array[], uploads: boolean, opens: boolean): unknown {
    const by = this.sends?.by ?? [];
    const on = LINKS.map((via) => by.includes(via));
    const there = { ...IDLE, there: on.reduce((bits, is, k) => bits | (is ? 1 << k : 0), 0) };
    const speaks = uploads || on.some((is, k) => is && (said[k]?.length ?? 0) > 0);
    const now = performance.now();
    if (!this.coming && now >= this.again && (opens || speaks)) {
      this.coming = true;
      this.queue(() => this.makePc(NO_FILES));
    }
    if (!this.coming || !speaks) return there;
    this.waits ??= { since: now, over: false };
    if (now - this.waits.since < WAIT_MS) return { ...IDLE, late: true };
    if (!this.waits.over) {
      this.waits.over = true;
      this.say("The virtual PC is still loading. If the phone finds no computer, send the file again.", false);
    }
    return there;
  }

  /** The running phone's PC, made as the phone opened a link it sends files by, or for the headset near it. `without`:
   *  what is missing where it can't be. */
  private async makePc(without: string): Promise<void> {
    const pc = await this.virtualPc((why, noPhone) => {
      if (noPhone === true) {
        this.nearWaits = this.near;
        return;
      }
      this.again = performance.now() + AGAIN_MS;
      this.say(`${why}. ${without}`, true);
    }).finally(() => {
      this.coming = false;
      this.waits = null;
    });
    if (!pc) return;
    this.flush();
    this.core.pc_wake();
  }

  /** The headset comes, goes or has its button pressed. One that comes before the core has its phone in hand is there with
   *  the PC made then. */
  private async headset(cmd: HeadsetCmd): Promise<void> {
    if (this.pc === null && !this.near) return;
    const pc = await this.virtualPc((why, noPhone) => {
      if (noPhone !== true) this.say(`${why}. ${NO_HEADSET}`, true);
      else this.nearWaits = this.near;
    });
    if (!pc) return;
    pc.headset(JSON.stringify(cmd));
    this.flush();
    this.core.pc_wake();
  }

  /** A file the phone sent, to the page. */
  private giveReceived(id: string, picture: boolean, req: unknown): void {
    const refuse = (error: string) => {
      this.answer({ type: "file_bytes", key: "", id, error }, req);
    };
    const f = this.broken === null ? this.pc?.received_file(id) : undefined;
    if (f === undefined) {
      refuse(NOT_HERE);
      return;
    }
    // the page decodes a picture itself: `kind` is its word for one it has no other way for
    if (picture) {
      refuse("kind");
      return;
    }
    this.answer({ type: "file_bytes", key: "", id, mime: f.mime }, req, new Blob([f.bytes], { type: f.mime }));
  }

  /** Files the phone sent, saved: a download, then what it held. */
  private saveReceived(ids: string[], req: unknown): void {
    let d: PhoneSentDownload | undefined;
    try {
      d = this.broken === null ? this.pc?.received_download(ids, dayOf(new Date())) : undefined;
    } catch (e) {
      this.answer({ type: "failed", message: `Not saved: ${errorText(e)}` }, req);
      return;
    }
    if (d === undefined) {
      this.answer({ type: "failed", message: NOT_HERE }, req);
      return;
    }
    this.answer({ type: "download", name: d.name }, req, new Blob([d.bytes], { type: d.mime }));
    const saved: FilesSaved = { key: "", name: d.name, files: d.files, bytes: d.size };
    this.answer({ type: "files_saved", ...saved }, req);
  }

  /** An answer to the page's request `req`, `blob` beside it. */
  private answer(event: Event, req: unknown, blob?: Blob): void {
    const to = typeof req === "number" ? { req } : {};
    this.out.postMessage({ protocol: PROTOCOL, event, ...to, ...(blob === undefined ? {} : { blob }) }, []);
  }

  /** The person stopped the reads: the PC's, and those whose turn has not come. */
  private stopReads(): void {
    const lists = new Set([...this.reads].flatMap((a) => a.lists));
    this.reads.clear();
    if (this.broken === null) this.pc?.stop_personal();
    this.flush();
    if (lists.size > 0) {
      const stopped = [...lists].map((list): PersonalRow => ({ list, state: "stopped", done: 0, total: 0 }));
      this.personal([...this.rows.filter((r) => !lists.has(r.list)), ...stopped]);
    }
    this.core.pc_wake();
  }

  /** The person stopped the delete: the PC's, or one whose turn has not come. */
  private stopDelete(): void {
    if (this.removals.size > 0) {
      this.removals.clear();
      this.ended({ files: 0, error: DELETE_STOPPED });
    }
    if (this.broken === null) this.pc?.stop_delete();
    this.flush();
    this.core.pc_wake();
  }

  /** Whether a synchronisation is still asked for; it is no longer after this. */
  private takeSyncAsked(): boolean {
    const asked = this.syncAsked;
    this.syncAsked = false;
    return asked;
  }

  /** The phone synchronised with the PC, `over` the link the person chose, or made ready to do so over the `air`, after a
   *  `restart` the person agreed to; why not is its answer. */
  private async synchronise(restart: boolean, air: boolean, over: Via | undefined): Promise<void> {
    if (!this.syncAsked) {
      return;
    }
    const pc = await this.virtualPc((why, noPhone) => {
      if (this.syncAsked) this.synced({ stage: "failed", why: noPhone === true ? NO_PHONE_TO_SYNC : why });
    });
    if (!this.takeSyncAsked() || !pc) {
      return;
    }
    pc.synchronise(restart, air, over);
    this.flush();
    this.core.pc_wake();
  }

  /** The person stopped the synchronisation: the PC's, or one whose turn has not come. */
  private stopSync(): void {
    if (this.syncAsked) {
      this.syncAsked = false;
      this.synced({ stage: "failed", why: SYNC_STOPPED });
    }
    if (this.broken === null) this.pc?.stop_synchronise();
    this.flush();
    this.core.pc_wake();
  }

  /** How a synchronisation goes, to the page. */
  private synced(s: PcSync): void {
    this.syncs = s.stage === "waiting" || s.stage === "running" || s.stage === "restarting";
    this.post({ type: "pc_sync", ...s });
  }

  private queue(f: () => Promise<void>): void {
    this.chain = this.chain.then(f).catch((e: unknown) => {
      this.say(`Installing failed: ${errorText(e)}`, true);
    });
  }

  private post(event: Event): void {
    this.out.postMessage({ protocol: PROTOCOL, event }, []);
  }

  private say(text: string, error: boolean): void {
    this.post({ type: "notice", text, error });
  }

  /** The queue to the page, when it changed. */
  private flush(): void {
    if (this.broken !== null) return;
    const v = this.pc?.view();
    if (v !== undefined) {
      this.post({ type: "content", ...(JSON.parse(v) as ContentView) });
    }
    // a list before the row that says it is ready
    for (const f of this.pc?.personal_found() ?? []) {
      this.post({ type: "personal_found", ...(JSON.parse(f) as PersonalFound) });
    }
    const p = this.pc?.personal();
    if (p !== undefined) {
      this.personal((JSON.parse(p) as PersonalView).rows);
    }
    const d = this.pc?.deleting();
    if (d !== undefined) {
      this.post({ type: "files_deleting", ...(JSON.parse(d) as FilesDeleting) });
    }
    for (const f of this.pc?.deleted() ?? []) {
      this.ended(JSON.parse(f) as FilesDeleted);
    }
    for (const f of this.pc?.folders_made() ?? []) {
      this.post({ type: "folder_made", ...(JSON.parse(f) as FolderMade) });
    }
    const s = this.pc?.synchronised();
    if (s !== undefined) {
      this.synced(JSON.parse(s) as PcSync);
    }
    const r = this.pc?.received();
    if (r !== undefined) {
      this.post({ type: "received", ...(JSON.parse(r) as ReceivedView) });
    }
    const h = this.pc?.headset_view();
    if (h !== undefined) {
      this.post({ type: "headset", ...(JSON.parse(h) as HeadsetView) });
    }
  }

  /** What a delete did, to the page. */
  private ended(d: FilesDeleted): void {
    this.deletes = false;
    this.post({ type: "files_deleted", ...d });
  }

  /** How far the reads of personal data are, to the page. */
  private personal(rows: PersonalRow[]): void {
    this.rows = rows;
    this.post({ type: "personal", rows });
  }

  /** The running phone's virtual PC: the one made for it, or a new one (the PC's module loaded the first time). Without
   *  one, `refuse` is told why. */
  private async virtualPc(refuse: (why: string, noPhone?: boolean) => void): Promise<VirtualPc | null> {
    if (this.broken !== null) {
      refuse(`The virtual PC stopped (${this.broken}): reload the page`);
      return null;
    }
    const ident = (): PcPhone | null => this.core.pc_ident() ?? null;
    const first = ident();
    if (first === null) {
      refuse("No phone is running: start one first", true);
      return null;
    }
    if (this.pc !== null && this.phone === first.phone) {
      return this.pc;
    }
    let m: PcModule;
    try {
      this.module ??= this.load();
      m = await within(this.module, this.loadMs, () => undefined, "its module");
    } catch (e) {
      this.module = null;
      refuse(`The virtual PC did not load: ${e instanceof Stalled ? "its download stopped" : errorText(e)}`);
      return null;
    }
    // the phone may have gone, or been started again, while the module loaded
    const id = ident();
    if (id === null) {
      refuse("No phone is running: start one first", true);
      return null;
    }
    this.pc?.free();
    this.pc = new m.VirtualPc(id.product, id.version, id.links, id.memory);
    this.phone = id.phone;
    if (this.near) this.pc.headset(JSON.stringify({ op: "near", on: true } satisfies HeadsetCmd));
    this.core.set_pc_hook(this.hook);
    return this.pc;
  }

  private async install(names: string[], files: unknown[], folder: string | undefined): Promise<void> {
    const pc = await this.virtualPc((why) => this.say(why, true));
    if (!pc) {
      return;
    }
    const bytes = await Promise.all(files.map(bytesOf));
    const dates = files.map((f) => (f instanceof File ? f.lastModified : null));
    pc.add(names.slice(0, bytes.length), bytes, dates, folder);
    this.flush();
    this.core.pc_wake();
  }

  private async change(cmd: QueueCmd): Promise<void> {
    const pc = await this.virtualPc((why) => this.say(why, true));
    if (!pc) {
      return;
    }
    try {
      pc.command(JSON.stringify(cmd));
    } catch (e) {
      this.say(`Not a change to the install queue: ${errorText(e)}`, true);
      return;
    }
    this.flush();
    this.core.pc_wake();
  }

  /** Lists of the phone's personal data, asked for; those that cannot be read are said to be. */
  private async read(ask: { lists: PersonalList[] }): Promise<void> {
    if (!this.reads.has(ask)) {
      return;
    }
    const pc = await this.virtualPc((why, noPhone) => {
      if (!this.reads.has(ask)) return;
      const said = noPhone === true ? NO_PHONE : why;
      this.personal(ask.lists.map((list) => ({ list, state: "failed", done: 0, total: 0, why: said })));
    });
    if (!this.reads.delete(ask) || !pc) {
      return;
    }
    pc.read_personal(JSON.stringify(ask.lists));
    this.flush();
    this.core.pc_wake();
  }

  /** A folder to make on the phone; why not is its answer. */
  private async makeFolder(into: string, name: string): Promise<void> {
    const pc = await this.virtualPc((why, noPhone) => {
      this.post({ type: "folder_made", error: noPhone === true ? NO_PHONE_TO_CHANGE : why });
    });
    if (!pc) {
      return;
    }
    pc.make_folder(into, name);
    this.flush();
    this.core.pc_wake();
  }

  /** Files and folders of the phone to delete (JSON), asked for; why not is their answer. */
  private async remove(ask: { files: string; folders: string }): Promise<void> {
    if (!this.removals.has(ask)) {
      return;
    }
    const pc = await this.virtualPc((why, noPhone) => {
      if (this.removals.has(ask)) this.ended({ files: 0, error: noPhone === true ? NO_PHONE_TO_CHANGE : why });
    });
    if (!this.removals.delete(ask) || !pc) {
      return;
    }
    pc.delete_files(ask.files, ask.folders);
    this.deletes = true;
    this.flush();
    this.core.pc_wake();
  }

  /** The core's hook (module head): one slice's exchange with the PC, then its queue to the page. */
  private readonly hook = (...args: never[]): unknown => {
    if (this.broken !== null) {
      return IDLE;
    }
    const pc = this.pc;
    if (pc === null) {
      // the guest time and step, the links the phone can be met on and those held; the phone's bytes on each; the notes
      // on each, what a restore re-plugged, the SIM card, the Sync service and the contacts' memory; last, the pictures
      // the phone uploads and whether a link opens
      const all = args as unknown[];
      const [said, uploads, opens] = [all[4], all.at(-2), all.at(-1)];
      return this.beforePc(said as Uint8Array[], uploads !== undefined, opens === true);
    }
    try {
      const answer = pc.exchange(...args);
      this.flush();
      return answer;
    } catch (e) {
      // a trap leaves the module's instance unusable: nothing more is sent, the cables go back to the tools
      this.broken = errorText(e);
      this.say(`The virtual PC stopped: ${this.broken}`, true);
      const ends = (r: PersonalRow) => r.state === "waiting" || r.state === "reading";
      if (this.rows.some(ends)) {
        const why = "The virtual PC stopped: reload the page.";
        this.personal(this.rows.map((r) => (ends(r) ? { ...r, state: "failed", why } : r)));
      }
      if (this.deletes) {
        this.ended({ files: 0, error: "The virtual PC stopped: reload the page." });
      }
      if (this.syncs) {
        this.synced({ stage: "failed", why: "The virtual PC stopped: reload the page." });
      }
      return { ...IDLE, lines: [`PC        the virtual PC stopped: ${this.broken}`] };
    }
  };
}

/**
 * The core's module with the content layer in front of it (module head): what the worker starts, behind the pre-built
 * images layer (`startWithImages(port, withContent(core, load))`). The page's `install`, `content`,
 * `read_personal`, `delete_files` and the stops go to the layer; everything else, both ways, passes through. `loadMs`:
 * how long the PC's module may take to load.
 */
export function withContent(core: CoreModule<CoreHandle>, load: LoadPc, loadMs = LOAD_MS): CoreModule<CoreHandle> {
  return {
    factory_revision: () => core.factory_revision(),
    machine_behaviour: () => core.machine_behaviour(),
    start(port: unknown): undefined {
      const outer = port as Port;
      let layer: Content | null = null;
      const handle = interpose(
        outer,
        (inner) => core.start(inner),
        () => layer,
      );
      layer = handle ? new Content(outer, handle, load, loadMs) : null;
      return undefined;
    },
  };
}

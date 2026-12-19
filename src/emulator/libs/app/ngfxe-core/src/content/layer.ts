// SPDX-License-Identifier: MPL-2.0
// Installing content in the core's worker (`docs/architecture/apps.md#content-install`): a Java app, a picture or a
// tone dropped on the phone, installed as a PC installs it over the phone's cable. The protocol's `install` (files
// alongside) and `content` commands are answered here, in front of the core's module, which never sees them: the PC is
// outside the machine module and its size budget. So are `read_personal` and `stop_personal`, which read the phone's
// contacts, messages, calendar and calls over the same cable between the installs, and `delete_files` and `stop_delete`,
// which have the phone delete files of its own.
//
// - **The PC's own module** (src/emulator/apps/ngfxe-web-pc: the install flow the desktop and the CLI run, and the PC's
//   engines) is loaded the first time a page installs something (a page that never does never downloads it), and a
//   virtual PC is made for the running phone from what the core's handle says of it (`pc_ident`: its image's
//   identity, its board's links, its number; a phone started again gets a new PC).
// - **The cable**: the layer gives the core the hook the phone's driver calls once a slice while the PC has work: the
//   guest time and each cable's news go in (the phone's bytes while the PC holds it, notes on its waiting work, a
//   restore), and the PC's bytes, the links it wants and its step messages come out, all within the slice on guest
//   time. The machine never waits for the page, and a run's bytes are the same at 1× and at full speed. The hook calls
//   nothing of the core's module (the core is in hand while it runs).
// - **The queue** goes to the page as the `content` event whenever it changes (each item's route, its stage, the
//   phone's words); the PC's steps go into the phone's log through the core, as the desktop's do.
// - **Personal data** goes to the page as `personal` (how far each list is) and `personal_found` (a list, read). This
//   layer keeps none of it, and none of it is logged.
// - A failure of the PC's module (it did not load, or it trapped) is reported as a notice; the machine runs on. A load
//   that does not end is a failure too, and the next request loads it again.
// - The requests are taken one after another, but a stop: it is taken at once, and ends what still waits for its turn.

import type {
  ContentView,
  Event,
  FilesDeleted,
  FilesDeleting,
  PcPhone,
  PersonalFound,
  PersonalList,
  PersonalRow,
  PersonalView,
  QueueCmd,
} from "../generated/protocol.ts";
import { PROTOCOL } from "../generated/protocol.ts";
import { errorText } from "../images/rust-str.ts";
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
  add(names: string[], files: Uint8Array[], folder: string | undefined): void;
  command(json: string): void;
  exchange(...args: never[]): unknown;
  view(): string | undefined;
  read_personal(lists: string): void;
  stop_personal(): void;
  personal(): string | undefined;
  personal_found(): string[];
  delete_files(files: string): void;
  stop_delete(): void;
  deleting(): string | undefined;
  deleted(): string[];
  free(): void;
}

/** The PC module, loaded and instantiated. */
export interface PcModule {
  VirtualPc: new (product: string, version: string, links: number) => VirtualPc;
}

/** How the layer loads the PC's module: the browser's own (`./load.ts`), or a test's, or Node's. */
export type LoadPc = () => Promise<PcModule>;

/** How long the PC's module may take to load, ms: a slow line's download, not one that stalled (./load.ts). */
export const LOAD_MS = 120_000;

/** What the hook answers when there is no PC to ask: nothing to send, nothing wanted. */
const IDLE = { fbus: new Uint8Array(), ir: new Uint8Array(), want: 0, lines: [] as string[], busy: false };

/** A file's bytes as they travelled with the command: a `Blob` (a `File`), an `ArrayBuffer`, a typed array. */
async function bytesOf(f: unknown): Promise<Uint8Array> {
  if (f instanceof Blob) {
    return new Uint8Array(await f.arrayBuffer());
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
  /** A delete was asked for, and its end not said yet. */
  private deletes = false;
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
    if (c?.type === "delete_files") {
      const ask = { files: JSON.stringify(c.files) };
      this.removals.add(ask);
      this.queue(() => this.remove(ask));
      return true;
    }
    return false;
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
    this.pc = new m.VirtualPc(id.product, id.version, id.links);
    this.phone = id.phone;
    this.core.set_pc_hook(this.hook);
    return this.pc;
  }

  private async install(names: string[], files: unknown[], folder: string | undefined): Promise<void> {
    const pc = await this.virtualPc((why) => this.say(why, true));
    if (!pc) {
      return;
    }
    const bytes = await Promise.all(files.map(bytesOf));
    pc.add(names.slice(0, bytes.length), bytes, folder);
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

  /** Files of the phone to delete (JSON), asked for; why not is their answer. */
  private async remove(ask: { files: string }): Promise<void> {
    if (!this.removals.has(ask)) {
      return;
    }
    const pc = await this.virtualPc((why, noPhone) => {
      if (this.removals.has(ask)) this.ended({ files: 0, error: noPhone === true ? NO_PHONE_TO_CHANGE : why });
    });
    if (!this.removals.delete(ask) || !pc) {
      return;
    }
    pc.delete_files(ask.files);
    this.deletes = true;
    this.flush();
    this.core.pc_wake();
  }

  /** The core's hook (module head): one slice's exchange with the PC, then its queue to the page. */
  private readonly hook = (...args: never[]): unknown => {
    const pc = this.pc;
    if (pc === null || this.broken !== null) {
      return IDLE;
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

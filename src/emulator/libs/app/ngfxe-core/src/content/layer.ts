// SPDX-License-Identifier: MPL-2.0
// Installing content in the core's worker (`docs/architecture/apps.md#content-install`): a Java app, a picture or a
// tone dropped on the phone, installed as a PC installs it over the phone's cable. The protocol's `install` (files
// alongside) and `content` commands are answered here, in front of the core's module, which never sees them: the PC is
// outside the machine module and its size budget.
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
// - A failure of the PC's module (it did not load, or it trapped) is reported as a notice; the machine runs on.

import type { ContentView, Event, PcPhone, QueueCmd } from "../generated/protocol.ts";
import { PROTOCOL } from "../generated/protocol.ts";
import { errorText } from "../images/rust-str.ts";
import { type CoreModule, type Port, commandOf, interpose } from "../worker/layer.ts";

/** The core's handle (its module's `start` returns it: `CoreHandle`). */
export interface CoreHandle {
  pc_ident(): PcPhone | undefined;
  set_pc_hook(hook: ((...args: never[]) => unknown) | null | undefined): void;
  pc_wake(): void;
}

/** The PC module's virtual PC (its glue's `VirtualPc`, `../../wasm/ngfxe_web_pc.d.ts`). */
export interface VirtualPc {
  add(names: string[], files: Uint8Array[]): void;
  command(json: string): void;
  exchange(...args: never[]): unknown;
  view(): string | undefined;
  free(): void;
}

/** The PC module, loaded and instantiated. */
export interface PcModule {
  VirtualPc: new (product: string, version: string, links: number) => VirtualPc;
}

/** How the layer loads the PC's module: the browser's own (`./load.ts`), or a test's, or Node's. */
export type LoadPc = () => Promise<PcModule>;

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

/** The layer (module head). */
export class Content {
  private pc: VirtualPc | null = null;
  /** The phone the PC was made for (its number). */
  private phone: number | null = null;
  private module: Promise<PcModule> | null = null;
  /** Why the PC's module stopped (a trap): it installs nothing more in this worker. */
  private broken: string | null = null;
  /** The page's requests, one after another (a drop reads its files before the next is queued). */
  private chain: Promise<void> = Promise.resolve();
  private readonly out: Port;
  private readonly core: CoreHandle;
  private readonly load: LoadPc;

  constructor(out: Port, core: CoreHandle, load: LoadPc) {
    this.out = out;
    this.core = core;
    this.load = load;
  }

  /** A message from the page: taken here (true), or the core's. */
  fromPage(data: unknown): boolean {
    const c = commandOf(data);
    if (c?.type === "install") {
      const names = Array.isArray(c.names) ? c.names.map(String) : [];
      const beside = (data as { files?: unknown }).files;
      const files = Array.isArray(beside) ? (beside as unknown[]) : [];
      this.queue(() => this.install(names, files));
      return true;
    }
    if (c?.type === "content") {
      const cmd = c.cmd as QueueCmd;
      this.queue(() => this.change(cmd));
      return true;
    }
    return false;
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
    const v = this.pc?.view();
    if (v !== undefined) {
      this.post({ type: "content", ...(JSON.parse(v) as ContentView) });
    }
  }

  /** The running phone's virtual PC: the one made for it, or a new one (the PC's module loaded the first time). */
  private async virtualPc(): Promise<VirtualPc | null> {
    if (this.broken !== null) {
      this.say(`The virtual PC stopped (${this.broken}): reload the page to install again`, true);
      return null;
    }
    const ident = (): PcPhone | null => this.core.pc_ident() ?? null;
    const first = ident();
    if (first === null) {
      this.say("No phone is running: start one first", true);
      return null;
    }
    if (this.pc !== null && this.phone === first.phone) {
      return this.pc;
    }
    let m: PcModule;
    try {
      this.module ??= this.load();
      m = await this.module;
    } catch (e) {
      this.module = null;
      this.say(`The virtual PC did not load: ${errorText(e)}`, true);
      return null;
    }
    // the phone may have gone, or been started again, while the module loaded
    const id = ident();
    if (id === null) {
      this.say("No phone is running: start one first", true);
      return null;
    }
    this.pc?.free();
    this.pc = new m.VirtualPc(id.product, id.version, id.links);
    this.phone = id.phone;
    this.core.set_pc_hook(this.hook);
    return this.pc;
  }

  private async install(names: string[], files: unknown[]): Promise<void> {
    const pc = await this.virtualPc();
    if (!pc) {
      return;
    }
    const bytes = await Promise.all(files.map(bytesOf));
    pc.add(names.slice(0, bytes.length), bytes);
    this.flush();
    this.core.pc_wake();
  }

  private async change(cmd: QueueCmd): Promise<void> {
    const pc = await this.virtualPc();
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
      return { ...IDLE, lines: [`PC        the virtual PC stopped: ${this.broken}`] };
    }
  };
}

/**
 * The core's module with the content layer in front of it (module head): what the worker starts, behind the pre-built
 * images layer (`startWithImages(port, withContent(core, load))`). The page's `install` and `content` go to the layer;
 * everything else, both ways, passes through.
 */
export function withContent(core: CoreModule<CoreHandle>, load: LoadPc): CoreModule<CoreHandle> {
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
      layer = handle ? new Content(outer, handle, load) : null;
      return undefined;
    },
  };
}

// SPDX-License-Identifier: MPL-2.0
// What the PC's own module exports (src/emulator/apps/ngfxe-web-pc: built by `cargo xtask web` into this folder as
// ngfxe_web_pc.js and ngfxe_web_pc_bg.wasm, neither committed): declared by hand, so the content layer type-checks
// before the module is built. The worker script loads it the first time a page installs something.

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_web_pc_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;

/** Instantiates the module from its bytes, at once (Node). */
export function initSync(
  module: { module: BufferSource | WebAssembly.Module } | BufferSource | WebAssembly.Module,
): unknown;

/** What an exchange returns: the PC's bytes for the phone on FBUS and IrDA, the links it wants (bits: 1 FBUS, 2 IrDA),
 *  its step messages for the phone's log, and whether it has work. */
export interface PcAnswer {
  fbus: Uint8Array;
  ir: Uint8Array;
  want: number;
  lines: string[];
  busy: boolean;
}

/** The browser's virtual PC of one phone: the install flow and the PC's engines. */
export class VirtualPc {
  free(): void;
  /** The running phone's (the core's `pc_ident`): its identity and the links its board has (bits). */
  constructor(product: string, version: string, links: number);
  /** Files dropped or picked (`names[i]`'s bytes `files[i]`; a JAD and its JAR together): checked, planned, queued. */
  add(names: string[], files: Uint8Array[]): void;
  /** A change to the queue: the protocol's `QueueCmd` as JSON. Throws when it does not read. */
  command(json: string): void;
  /** One slice's exchange: the core's hook's arguments, as they come. */
  exchange(
    guest_ns: bigint,
    steps: bigint,
    held: number,
    fbus: Uint8Array,
    ir: Uint8Array,
    fbus_notes: string[],
    ir_notes: string[],
    replugged: number,
  ): PcAnswer;
  /** The queue (the protocol's `ContentView`, JSON) when it changed since the last call. */
  view(): string | undefined;
}

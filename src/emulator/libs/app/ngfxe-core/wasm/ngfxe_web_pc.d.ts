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

/** What an exchange returns: the PC's bytes for the phone on each link, the links it wants and those it is there on with no
 *  work (bits: 1 FBUS, 2 IrDA, 4 Bluetooth, 8 USB), whether the USB cable goes into the phone now, whether it goes out and
 *  in again because the phone has not noticed it, whether nothing needs it any more, whether the next exchange is to bring a
 *  copy of the phone's Sync service, whether it has one, what became of it, whether it wants the part of the phone's flash
 *  that has its contacts with the next exchange, its step messages for the phone's log, and whether it has work. */
export interface PcAnswer {
  out: Uint8Array[];
  want: number;
  there: number;
  cable_in: boolean;
  cable_again: boolean;
  cable_free: boolean;
  sync_asks: boolean;
  sync_out: boolean;
  sync_back?: Uint8Array;
  memory: boolean;
  lines: string[];
  busy: boolean;
}

/** A picture the phone uploads: its name and how much of it is here, its name and its bytes once it is here, or nothing
 *  where it broke off. */
export type PhoneUpload = [string, number, number] | [string, Uint8Array] | [];

/** A file the phone sent. */
export interface PhoneSent {
  name: string;
  mime: string;
  bytes: Uint8Array<ArrayBuffer>;
}

/** Files the phone sent as one download: how many it holds, and their length together. */
export interface PhoneSentDownload extends PhoneSent {
  files: number;
  size: number;
}

/** The browser's virtual PC of one phone: the install flow, the reads of personal data, the files the phone sent and the
 *  PC's engines. */
export class VirtualPc {
  free(): void;
  /** The running phone's (the core's `pc_ident`): its identity, the links its board has (bits), and whether its contacts
   *  are read from its memory. */
  constructor(product: string, version: string, links: number, memory: boolean);
  /** Files dropped or picked (`names[i]`'s bytes `files[i]`, last changed at `dates[i]`, milliseconds since 1970; a JAD
   *  and its JAR together): checked, planned, queued; into a folder of the phone's where a person chose one (the
   *  protocol's `FolderHeld`, JSON). */
  add(names: string[], files: Uint8Array[], dates: (number | null)[], folder: string | undefined): void;
  /** A change to the queue: the protocol's `QueueCmd` as JSON. Throws when it does not read. */
  command(json: string): void;
  /** One slice's exchange: the core's hook's arguments, as they come. */
  exchange(
    guest_ns: bigint,
    steps: bigint,
    live: number,
    held: number,
    bytes: Uint8Array[],
    notes: string[][],
    replugged: number,
    card: boolean,
    service: Uint8Array | undefined,
    memory: Uint8Array | undefined,
    uploads: PhoneUpload[] | undefined,
  ): PcAnswer;
  /** The queue (the protocol's `ContentView`, JSON) when it changed since the last call. */
  view(): string | undefined;
  /** Reads lists of the phone's personal data (the protocol's `PersonalList`s, JSON). Throws when they do not read. */
  read_personal(lists: string): void;
  /** Stops those reads. */
  stop_personal(): void;
  /** How far they are (the protocol's `PersonalView`, JSON) when it changed since the last call. */
  personal(): string | undefined;
  /** The lists read since the last call (each the protocol's `PersonalFound`, JSON). */
  personal_found(): string[];
  /** Deletes files and folders of the phone (the protocol's `FileHeld`s and `FolderHeld`s, JSON). Throws when they do not
   *  read. */
  delete_files(files: string, folders: string): void;
  /** Makes a folder `name` in one of the phone's (the protocol's `FolderHeld`, JSON). Throws when it does not read. */
  make_folder(into: string, name: string): void;
  /** What became of the folders to make since the last call (each the protocol's `FolderMade`, JSON). */
  folders_made(): string[];
  /** Stops the delete. */
  stop_delete(): void;
  /** The delete that waits or is under way (the protocol's `FilesDeleting`, JSON) when it moved since the last call. */
  deleting(): string | undefined;
  /** The deletes that ended since the last call (each the protocol's `FilesDeleted`, JSON). */
  deleted(): string[];
  /** Synchronises the phone's contacts and calendar with its operator's Sync service, over its cable, infrared or
   *  Bluetooth. `restart`: the person agreed to the restart it needs first. `air`: it is only made ready for its own Sync
   *  program. `over`: the link they chose (the protocol's `Via`). */
  synchronise(restart: boolean, air: boolean, over?: string): void;
  /** Stops that. */
  stop_synchronise(): void;
  /** How it goes (the protocol's `PcSync`, JSON) when that changed since the last call. */
  synchronised(): string | undefined;
  /** The files the phone sent (the protocol's `ReceivedView`, JSON) when they changed since the last call. */
  received(): string | undefined;
  /** Lets files the phone sent go. */
  clear_received(ids: string[]): void;
  /** The headset beside the phone comes, goes, or has its button pressed (the protocol's `HeadsetCmd`, JSON). Throws when
   *  it does not read. */
  headset(cmd: string): void;
  /** How it stands (the protocol's `HeadsetView`, JSON) when that changed since the last call. */
  headset_view(): string | undefined;
  /** A file the phone sent; none where it is not here. */
  received_file(id: string): PhoneSent | undefined;
  /** Files the phone sent as one download, a zip of several named by `today` (`2026-12-25`); none where none is here. Throws
   *  when they are more than a zip holds. */
  received_download(ids: string[], today: string): PhoneSentDownload | undefined;
}

// SPDX-License-Identifier: MPL-2.0
// What the files module exports (src/emulator/apps/ngfxe-web-files: built by `cargo xtask web` into this folder as
// ngfxe_web_files.js and ngfxe_web_files_bg.wasm, neither committed): declared by hand, so the files worker type-checks
// before the module is built. A worker loads it for each phone whose files a page opens.

/** What `init` accepts: the module's URL, its bytes, or a compiled module. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

/** Loads and instantiates the module (fetching `ngfxe_web_files_bg.wasm` beside this file unless told otherwise). */
export default function init(
  moduleOrPath?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>,
): Promise<unknown>;

/** Instantiates the module from its bytes, at once (Node). */
export function initSync(
  module: { module: BufferSource | WebAssembly.Module } | BufferSource | WebAssembly.Module,
): unknown;

/** A file's bytes for a preview, its media type, and its whole length where they are not all. */
export interface FileBytes {
  bytes: Uint8Array;
  type: string;
  total?: number;
}

/** A save's next step: bytes of what is written; or only files the phone is still writing are left; with a `name` (null:
 *  nothing to write) its last step. */
export interface SaveStep {
  parts?: Uint8Array[];
  waiting?: boolean;
  paused?: boolean;
  name?: string | null;
  type?: string;
}

/** A new memory card, the person's files given to it one by one. A time is a year, then its month, day, hour, minute and second. */
export class NewCard {
  free(): void;
  constructor();
  /** A file for the card by its path, with the time it was last changed. */
  add(path: string, bytes: Uint8Array, year: number, time: Uint8Array): void;
  /** The card's file: one of `mb` megabytes (0: the smallest the apps offer that holds the files), formatted at the time
   *  given. Throws in words for a person. */
  make(mb: number, year: number, time: Uint8Array): Uint8Array;
}

/** The card's file of a card's image. Throws where it is none. */
export function card_of_image(image: Uint8Array): Uint8Array;

/** A memory card's files changed as a card reader changes them, on the card's file the core read for the page. A time is a
 *  year, then its month, day, hour, minute and second. Each throws in words for a person, the card as it was. */
export class CardChange {
  free(): void;
  /** The card whose file is `card`. Throws where it is none. */
  constructor(card: Uint8Array);
  /** Why files of these `names` and `lens` can't go into `folder` (its names from the card's top; none: each into its
   *  kind's own), said before any is read: what they take as the card holds them (their bytes in whole clusters, their
   *  folders' entries) is more than is free. */
  too_much(folder: string[] | undefined, names: string[], lens: BigUint64Array): string | undefined;
  /** A file for the card by its name, with the time it was last changed. */
  give(name: string, bytes: Uint8Array, year: number, time: Uint8Array): void;
  /** The files given put into `folder` (its names from the card's top; none: each into its kind's own), all of them or
   *  none: their paths on the card. */
  add(folder: string[] | undefined, year: number, time: Uint8Array): string[];
  /** The file `name` of `folder` (its names from the card's top) deleted. */
  delete(folder: string[], name: string): void;
  /** A folder `name` made in `folder` (its names from the card's top), with nothing in it: its path on the card. */
  add_folder(folder: string[], name: string, year: number, time: Uint8Array): string;
  /** The folder `folder` (its names from the card's top) deleted with all there is in it. */
  delete_folder(folder: string[]): void;
  /** The card's file as it is now. */
  file(): Uint8Array;
}

/** One phone's own files. */
export class PhoneFiles {
  free(): void;
  /** The phone as the page calls it, with its name, model and firmware, and the letter it has for its memory card's
   *  drive, where the page knows one. */
  constructor(key: string, name: string, model: string, firmware: string, card_drive?: string | null);
  /** The files that came with the phone, as its folder keeps them. */
  prebuilt(tsv: string): void;
  /** The images a phone with a DiskOnChip starts from, before its flash, as the volume of it they lie in. */
  images(volume: Uint8Array): void;
  /**
   * The same read from the flash image the phone was made from: the text to keep. `factory`: a die the factory made, all
   * of whose files came with the phone; else an image brought in. Throws when it has no files.
   */
  prebuilt_of(image: Uint8Array, factory: boolean): string;
  /** What was read is no longer the phone's: `after_snapshot`, `after_restart`. */
  dropped(state: string): void;
  /** The flash could not be had, and why. */
  failed(why: string): void;
  /** The phone's flash, or the blocks of it that changed. */
  flash(
    source: string,
    at: number | null | undefined,
    whole: boolean,
    running: boolean,
    paused: boolean,
    followed: boolean,
    guest_us: number,
    blocks: Uint32Array,
    changed: Float64Array,
    bytes: Uint8Array,
  ): void;
  /** The memory card in the phone as its file, at the phone's own time, microseconds. */
  card(file: Uint8Array, guest_us: number): void;
  /** The SIM card in the phone as its file; no bytes where there is none in. */
  sim(file: Uint8Array): void;
  /** The listing (the protocol's `FilesView`, JSON) when it changed since the last call. */
  news(): string | undefined;
  /** A file's bytes. Throws when it is not in the listing. */
  bytes(id: string, max?: number | null): FileBytes;
  /** Begins a save of files, and of personal data beside them (the protocol's `PersonalData`, JSON). */
  save(ids: string[], personal: string | undefined, today: string): void;
  /** Begins an export of kinds, with the phone's drives whole where `drives`, and with its personal data (the protocol's
   *  `PersonalData`, JSON). */
  export(groups: string[], prebuilt: boolean, drives: boolean, personal: string | undefined, today: string): void;
  /** The save's next step. */
  next(): SaveStep;
  /** The files still being written are left out. */
  give_up(): void;
  /** How far it is (the protocol's `FilesSaving`, JSON). */
  progress(): string | undefined;
  /** It is over: what it did (the protocol's `FilesSaved`, JSON). */
  end(name: string, cancelled: boolean): string | undefined;
}

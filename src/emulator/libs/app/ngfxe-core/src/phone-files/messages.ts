// SPDX-License-Identifier: MPL-2.0
// What a phone's files worker is told and says (./run.ts): by the core's worker over a port of their own (the phone's
// flash: `ngfxe-app-driver`'s src/web/phone_files.rs writes these), and by the page (./page.ts).

import type {
  CardFrom,
  FileGroup,
  FilesSaved,
  FilesSaving,
  FilesSource,
  FilesState,
  FilesView,
  PersonalData,
} from "../generated/protocol.ts";

/** What the core's worker sends: the phone's flash, whole or the blocks that changed, its bytes transferred; what tells
 *  its pre-built files; that what was read is no longer the phone's, or that it has no file system (`dropped`, its state
 *  `ready`); that its flash could not be had. */
export type Feed =
  | {
      type: "flash";
      source: FilesSource;
      at: number | null;
      whole: boolean;
      running: boolean;
      paused: boolean;
      followed: boolean;
      guest_us: number;
      blocks: Uint32Array;
      /** Each block seen to change, then the phone's own time it was last seen to, microseconds. */
      changed: Float64Array;
      bytes: ArrayBuffer;
    }
  /** The images a phone with a DiskOnChip starts from, as the volume of it they lie in: before its flash, once. */
  | { type: "images"; bytes: ArrayBuffer }
  /** The phone's memory card as its file, at the phone's own time, microseconds. */
  | { type: "card"; guest_us: number; bytes: ArrayBuffer }
  /** Its SIM card as its file; no bytes where there is none in. */
  | { type: "sim"; bytes: ArrayBuffer }
  | { type: "prebuilt"; tsv: string }
  /**
   * The flash image the phone was made from: the worker answers on the port with `{ prebuilt }`, to be kept. `factory`:
   * a die the factory made, all of whose files came with the phone; else an image brought in.
   */
  | { type: "image"; bytes: ArrayBuffer; factory?: boolean }
  | { type: "dropped"; state: FilesState }
  | { type: "failed"; why: string };

/** What the files are of: the phone as the page calls it, its name, model, firmware and memory card's drive. */
export interface About {
  key: string;
  name: string;
  model: string;
  firmware: string;
  /** The letter it has for its memory card's drive (`CardSlot.drive`). */
  card_drive?: string;
}

/** A file for a new memory card: its path under what the person chose. */
export interface CardFile {
  path: string;
  file: File;
}

/** A memory card to make. */
export interface NewMemoryCard {
  /** What it is made of. */
  from: CardFrom;
  /** A new one's size, megabytes. */
  mb?: number;
  /** In a browser: what goes on a new card, each by its path, or the one image. */
  files?: readonly CardFile[];
}

/** A file to put on a memory card: its name, when it was last changed (ms since the epoch), and its bytes, each told
 *  apart from the file (a `File` sent to a worker under Node comes as a `Blob`, without the two). */
export interface CardGiven {
  name: string;
  time: number;
  file: Blob;
}

/** A change to a memory card's files, as a card reader makes it: the person's files put into a folder (its names from
 *  the card's top; null: each into its kind's own), a folder made in another (`folder`), or files deleted, each by its
 *  folders from the card's top and its name, and folders with all there is in them, each by its names from there. */
export type CardChange =
  | { add: { folder: readonly string[] | null; files: readonly CardGiven[] } }
  | { make: { folder: readonly string[]; name: string } }
  | { delete: readonly { folder: readonly string[]; name: string }[]; folders?: readonly (readonly string[])[] };

/** A memory card's file as a change left it, and where the files added went, or the folder made is: their
 *  paths from the card's top. */
export interface CardChanged {
  card: Blob;
  put: readonly string[];
}

/** What the page asks. */
export type FilesIn =
  /** The files module, or why there is none (./worker.ts, before its work begins). */
  | { type: "module"; module: WebAssembly.Module | null; why?: string }
  | { type: "start"; about: About; port: MessagePort }
  | { type: "bytes"; id: number; file: string; max?: number }
  | { type: "save"; id: number; ids: string[]; personal?: PersonalData; today: string }
  | {
      type: "export";
      id: number;
      groups: FileGroup[];
      prebuilt: boolean;
      drives: boolean;
      personal?: PersonalData;
      today: string;
    }
  /** A memory card made, by a worker of its own. */
  | { type: "card"; card: NewMemoryCard }
  /** A memory card's file changed, by a worker of its own: answered as a card made is. */
  | { type: "card_change"; card: Blob; change: CardChange }
  | { type: "cancel" };

/** What the worker answers. */
export type FilesOut =
  /** It reads a flash now: no answer within `READ_MS` (./page.ts) and the page ends it. */
  | { type: "busy" }
  | { type: "idle" }
  | { type: "view"; view: FilesView }
  | { type: "bytes"; id: number; blob: Blob; total?: number }
  | { type: "saving"; id: number; saving: FilesSaving }
  /** A save is over, with the file it made (null: cancelled, or nothing was there to write). */
  | { type: "saved"; id: number; saved: FilesSaved; blob: Blob | null }
  /** The browser has no room for the file a save made. What the worker holds of it goes with the worker. */
  | { type: "no_room"; id: number }
  /** A memory card's file, made or changed; changed, with the paths of the files put on it. */
  | { type: "card"; blob: Blob; put?: readonly string[] }
  /** No card: why, in words for a person. */
  | { type: "no_card"; why: string }
  | { type: "refused"; id: number; why: string }
  /** The module did not load, or trapped: the worker does nothing more. */
  | { type: "broken"; why: string };

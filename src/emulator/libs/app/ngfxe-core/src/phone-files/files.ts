// SPDX-License-Identifier: MPL-2.0
// A phone's own files as the client asks for them (`phone_files`): from the core's host through the core's commands
// (`CoreFiles`: the desktop, whose files helper reads them), or from this page's files workers (./page.ts, `PageFiles`:
// the browser). What either says arrives as the core's events (`files`, `files_saving`).

import type { Capability, Command, Event, FileGroup, FilesSaved, PersonalData } from "../generated/protocol.ts";
import type { CardChange, CardChanged, NewMemoryCard } from "./messages.ts";

/** What *Export all content…* takes. */
export interface FilesExport {
  /** The kinds. */
  groups: FileGroup[];
  /** The files that came with the phone too. */
  prebuilt: boolean;
  /** The phone's drives whole, the system's files too, where its listing has them. */
  drives?: boolean;
  /** A zip where the host would write a folder (the desktop). */
  zip?: boolean;
  /** Its contacts, messages, calendar and calls, as `readPersonal` gave them, without what the person did not choose. */
  personal?: PersonalData;
}

/** A phone's own files (module head): what `NgfxeCore`'s `openFiles` and the rest do. */
export interface PhoneFilesHost {
  /** The capability this side adds to its host's (`ready.capabilities`). */
  readonly adds: Capability | null;
  open(key: string): void;
  refresh(key: string): void;
  close(key: string): void;
  cancel(key: string): void;
  bytes(key: string, id: string, max?: number): Promise<Blob>;
  /** A file's picture decoded and packed (`ngfxe_media_image`), where this side decodes: a browser's page has its own way. */
  picture?(key: string, id: string): Promise<Blob>;
  save(key: string, ids: readonly string[], personal?: PersonalData): Promise<FilesSaved>;
  export(key: string, what: FilesExport): Promise<FilesSaved>;
  /** A memory card's file, where this side makes one: the desktop's host does it itself. */
  newCard?(card: NewMemoryCard): Promise<Blob>;
  /** A memory card's file changed as a card reader changes it, where this side changes one: the desktop's core does it
   *  itself. */
  changeCard?(card: Blob, change: CardChange): Promise<CardChanged>;
  /** What tells a phone's pre-built files is made and kept now, the phone just made (nothing where the host does it). */
  prepare(key: string): void;
  /** The core is gone: every reader ended, every request refused with `why`. */
  end(why: string): void;
}

/** What the client lends `CoreFiles`: a command sent, and a request whose answers `take` gets until it is done. */
export interface CoreLink {
  send(command: Command): void;
  ask(command: Command, take: (e: Event, blob: Blob | null) => boolean): void;
}

/** A phone's files through the core's own commands (module head). */
export class CoreFiles implements PhoneFilesHost {
  readonly adds = null;
  private readonly link: CoreLink;

  constructor(link: CoreLink) {
    this.link = link;
  }

  open(key: string): void {
    this.link.send({ type: "open_files", key });
  }

  refresh(key: string): void {
    this.link.send({ type: "refresh_files", key });
  }

  close(key: string): void {
    this.link.send({ type: "close_files", key });
  }

  cancel(key: string): void {
    this.link.send({ type: "cancel_files", key });
  }

  bytes(key: string, id: string, max?: number): Promise<Blob> {
    return this.file({ type: "file_bytes", key, id, ...(max === undefined ? {} : { max }) });
  }

  picture(key: string, id: string): Promise<Blob> {
    return this.file({ type: "file_bytes", key, id, picture: true });
  }

  private file(command: Command): Promise<Blob> {
    return new Promise<Blob>((ok, fail) => {
      this.link.ask(command, (e, blob) => {
        if (e.type === "failed") {
          fail(new Error(e.message));
        } else if (e.type !== "file_bytes") {
          return false;
        } else if (e.error !== undefined || blob === null) {
          fail(new Error(e.error ?? "The file came without its bytes"));
        } else {
          // the desktop's bytes come without their type
          ok(e.mime === undefined ? blob : blob.slice(0, blob.size, e.mime));
        }
        return true;
      });
    });
  }

  save(key: string, ids: readonly string[], personal?: PersonalData): Promise<FilesSaved> {
    return this.saved({
      type: "save_files",
      key,
      ids: [...ids],
      ...(personal === undefined ? {} : { personal }),
    });
  }

  export(key: string, what: FilesExport): Promise<FilesSaved> {
    return this.saved({ type: "export_files", key, ...what });
  }

  prepare(): void {
    // the host makes it as it makes the phone
  }

  end(): void {
    // the client refuses every request of a core that is gone
  }

  private saved(command: Command): Promise<FilesSaved> {
    return new Promise<FilesSaved>((ok, fail) => {
      this.link.ask(command, (e) => {
        if (e.type === "failed") {
          fail(new Error(e.message));
          return true;
        }
        if (e.type !== "files_saved") return false;
        ok(savedOf(e));
        return true;
      });
    });
  }
}

/** The answer a `files_saved` event carries, without its type. */
export function savedOf(e: FilesSaved): FilesSaved {
  const { key, name, path, cancelled, files, bytes, left_out, missed } = e;
  return {
    key,
    name,
    files,
    bytes,
    ...(path === undefined ? {} : { path }),
    ...(cancelled === undefined ? {} : { cancelled }),
    ...(left_out === undefined ? {} : { left_out }),
    ...(missed === undefined ? {} : { missed }),
  };
}

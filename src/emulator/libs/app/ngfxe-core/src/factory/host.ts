// SPDX-License-Identifier: MPL-2.0
// The page's side of the browser's flash image builds: the client (../client.ts) asks ./worker.ts (the factory's own
// module in a dedicated worker, started the first time a page identifies a file for a build, so a page that never
// builds never downloads it) to identify each file given (a folder given whole as one set) and to build a flash image
// from **the files given, passed whole** (an installer, or a package's flash files loose or in a folder, and the
// product file when the person gives one; a model the factory builds without one needs none), with progress as it
// goes. A phone that runs on the DSP's own code alone is built with the factory's LLE module. A family whose modules a
// page loads only for it (../families.ts) has its own factory's worker, started the first time a request names the
// family. *Cancel* ends every worker (the next request starts another): a build stops at once, and nothing of it is
// kept.

import { abortError } from "../answers.ts";
import type { FirmwareFile, VariantOffer } from "../generated/protocol.ts";

/** A file given for a build: its name (a folder's files by their paths under the folder's name) and its bytes. */
export interface Given {
  name: string;
  file: Blob;
}

/** What the worker is asked. */
export type FactoryIn =
  | { id: number; type: "identify"; name: string; file: Blob }
  | { id: number; type: "identify_folder"; name: string; files: Given[] }
  | { id: number; type: "variants"; build: string; files: Given[] }
  | { id: number; type: "build"; build: string; variant?: string; files: Given[] };

/** The variants a build of the given files offers, as the factory's module reports them (the `firmware_variants`
 *  event's fields). */
export interface Variants {
  build: string;
  entries: VariantOffer[];
  why?: string;
}

/** A build's result: the image and its stamp for the die cache (`dies/`-relative paths `<die id>/r<N>/…`, the die id
 *  `<build>-bare` when built from the installer alone), its SHA-256, and whether it is byte for byte the build's
 *  reference image (or, without a product file, the image pinned in its place, which the same tests run); the image's
 *  other media beside it where it has any (`media`: the 6230's NAND, `<die id>/r<N>/final.nand`). */
export interface Built {
  die_rel: string;
  die: Uint8Array;
  stamp_rel: string;
  stamp: Uint8Array;
  sha256: string;
  reference: boolean;
  /** Its phone asks its person the questions of its first start; absent from a family's module whose phones never do. */
  asks?: boolean;
  media?: Medium[];
}

/** A medium of an image beside its die: its `dies/`-relative path and its bytes. */
export interface Medium {
  rel: string;
  bytes: Uint8Array;
}

/** A build's progress. */
export interface Stage {
  stage: string;
  done: number;
  of: number;
}

/** What the worker answers. */
export type FactoryOut =
  | { id: number; identified: FirmwareFile }
  | { id: number; variants: Variants }
  | { id: number; progress: Stage }
  | { id: number; built: Built }
  | { id: number; error: string };

/** The worker, as the host needs it (a test gives its own). */
export interface FactoryWorker {
  onmessage: ((ev: MessageEvent) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
  terminate(): void;
}

interface Waiting {
  ok: (v: never) => void;
  fail: (e: Error) => void;
  progress?: (s: Stage) => void;
}

/** A request without its id (the host numbers them). */
type Request =
  | { type: "identify"; name: string; file: Blob }
  | { type: "identify_folder"; name: string; files: Given[] }
  | { type: "variants"; build: string; files: Given[] }
  | { type: "build"; build: string; variant?: string; files: Given[] };

/** The factory's workers (module head): today's, and a family's where a request names one. */
export class Factory {
  /** The workers started, by family (`""`: today's). */
  private readonly ws = new Map<string, FactoryWorker>();
  private next = 1;
  private readonly waiting = new Map<number, Waiting>();

  private readonly make: () => FactoryWorker;
  private readonly makeFamily: ((family: string) => FactoryWorker) | null;

  constructor(make: () => FactoryWorker, makeFamily: ((family: string) => FactoryWorker) | null = null) {
    this.make = make;
    this.makeFamily = makeFamily;
  }

  /** Whether this factory builds `family`'s images (a page offers it and its module is here). */
  builds(family: string): boolean {
    return this.makeFamily !== null && family !== "";
  }

  private worker(family: string): FactoryWorker {
    let w = this.ws.get(family);
    if (w === undefined) {
      w = family === "" || this.makeFamily === null ? this.make() : this.makeFamily(family);
      w.onmessage = (ev: MessageEvent) => {
        this.take(ev.data as FactoryOut);
      };
      this.ws.set(family, w);
    }
    return w;
  }

  private take(m: FactoryOut): void {
    const w = this.waiting.get(m.id);
    if (!w) {
      return;
    }
    if ("progress" in m) {
      w.progress?.(m.progress);
      return;
    }
    this.waiting.delete(m.id);
    if ("error" in m) {
      w.fail(new Error(m.error));
    } else if ("identified" in m) {
      (w.ok as (v: FirmwareFile) => void)(m.identified);
    } else if ("variants" in m) {
      (w.ok as (v: Variants) => void)(m.variants);
    } else {
      (w.ok as (v: Built) => void)(m.built);
    }
  }

  private ask<T>(m: Request, family: string, progress?: (s: Stage) => void): Promise<T> {
    const id = this.next++;
    return new Promise<T>((ok, fail) => {
      this.waiting.set(id, {
        ok: ok,
        fail,
        ...(progress ? { progress } : {}),
      });
      this.worker(family).postMessage({ ...m, id });
    });
  }

  /** What `file` is: the protocol's `FirmwareFile` as the module sends it (`ngfxe_app_factory::firmware_file`, the
   *  desktop core's mapping), with the file's name as its path and name; by `family`'s factory where one is named. */
  identify(file: File, family = ""): Promise<FirmwareFile> {
    return this.ask({ type: "identify", name: file.name, file }, family);
  }

  /** What the folder `name`, given whole, is: its files as one set, a `FirmwareFile` as `identify` gives. */
  identifyFolder(name: string, files: Given[], family = ""): Promise<FirmwareFile> {
    return this.ask({ type: "identify_folder", name, files }, family);
  }

  /** The variants a build of `build` from the given files offers: their package's table, or the packs among loose
   *  files, with the reference variant marked. */
  variants(build: string, files: Given[], family = ""): Promise<Variants> {
    return this.ask({ type: "variants", build, files }, family);
  }

  /** Builds `build`'s flash image from the files given for it, whole: its installer, or its package's flash files loose
   *  or in a folder, and the product file when the person gives one (without one, the image is built without it where
   *  the model allows; else the build says the file is needed). `variant` is a slug (none: the reference variant);
   *  `progress` is called as it goes; `family`: the family's factory builds it. */
  build(build: string, files: Given[], progress: (s: Stage) => void, variant?: string, family = ""): Promise<Built> {
    return this.ask({ type: "build", build, files, ...(variant === undefined ? {} : { variant }) }, family, progress);
  }

  /** Ends every worker: its work stops and every waiting request rejects as cancelled (an `AbortError`). */
  cancel(): void {
    for (const w of this.ws.values()) w.terminate();
    this.ws.clear();
    const all = [...this.waiting.values()];
    this.waiting.clear();
    for (const w of all) {
      w.fail(abortError("the build was cancelled"));
    }
  }
}

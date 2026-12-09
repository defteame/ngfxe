// SPDX-License-Identifier: MPL-2.0
// A factory's worker: a module worker that runs a factory module (src/emulator/apps/ngfxe-web-factory, put in
// ../../wasm by `cargo xtask web`) to identify a person's firmware files and build a flash image from them, for
// ./host.ts, which starts it the first time a page identifies a file for a build and ends it on *Cancel*. The core's
// worker and a running phone never wait on a build. Each request carries an id, and its answer and a build's progress
// carry it back; requests are taken one at a time, in order (a build holds the worker to its end). Each factory's entry
// runs it with its module's glue (./worker.ts today's, ./worker-tiku.ts the TIKU family's).

import { errorText } from "../images/rust-str.ts";
import type { Port } from "../worker/layer.ts";
import type { FirmwareFile } from "../generated/protocol.ts";
import type { Built, FactoryIn, FactoryOut, Given, Variants } from "./host.ts";

/** What a factory module's glue exports (`../../wasm/ngfxe_web_factory.d.ts`). */
export interface FactoryGlue {
  default: () => Promise<unknown>;
  identify(name: string, bytes: Uint8Array): string;
  identify_files(name: string, names: string[], files: Uint8Array[]): string;
  refusal(build: string): string | undefined;
  variants(build: string, names: string[], files: Uint8Array[]): string;
  build(
    build: string,
    variant: string | undefined,
    names: string[],
    files: Uint8Array[],
    progress: (stage: string, done: number, of: number) => void,
  ): Built;
}

/** A second module a build goes to where the first refuses it (`refusal`): the factory's LLE module. */
export interface FactoryLle {
  default: () => Promise<unknown>;
  build: FactoryGlue["build"];
}

/** Runs this worker as a factory over `glue`, a build it refuses made by `lle` where given (module head). */
export function runFactoryWorker(glue: FactoryGlue, lle?: FactoryLle): void {
  const scope = self as unknown as Port;
  let loaded: Promise<unknown> | null = null;
  let loadedLle: Promise<unknown> | null = null;

  function post(m: FactoryOut, transfer: Transferable[] = []): void {
    scope.postMessage(m, transfer);
  }

  async function bytesOf(b: Blob): Promise<Uint8Array> {
    return new Uint8Array(await b.arrayBuffer());
  }

  /** The files given: their names, and their bytes in the same order. */
  async function named(files: Given[]): Promise<[string[], Uint8Array[]]> {
    const bytes: Uint8Array[] = [];
    for (const f of files) bytes.push(await bytesOf(f.file));
    return [files.map((f) => f.name), bytes];
  }

  async function take(m: FactoryIn): Promise<void> {
    try {
      loaded ??= glue.default();
      await loaded;
      if (m.type === "identify") {
        const identified = JSON.parse(glue.identify(m.name, await bytesOf(m.file))) as FirmwareFile;
        post({ id: m.id, identified });
        return;
      }
      if (m.type === "identify_folder") {
        const [names, bytes] = await named(m.files);
        const identified = JSON.parse(glue.identify_files(m.name, names, bytes)) as FirmwareFile;
        post({ id: m.id, identified });
        return;
      }
      if (m.type === "variants") {
        // the variants a build of these files offers: the factory module's listing, LLE or not
        const [names, bytes] = await named(m.files);
        post({ id: m.id, variants: JSON.parse(glue.variants(m.build, names, bytes)) as Variants });
        return;
      }
      // the files given, whole: the factory finds the installer, or the set, and the product file among them
      const [names, bytes] = await named(m.files);
      // whether this module makes the image (`ngfxe_emu_factory::runs_here`); if not, the LLE module does
      const other = lle !== undefined && glue.refusal(m.build) !== undefined ? lle : null;
      if (other !== null) {
        loadedLle ??= other.default();
        await loadedLle;
      }
      const built = (other ?? glue).build(m.build, m.variant, names, bytes, (stage, done, of) => {
        post({ id: m.id, progress: { stage, done, of } });
      });
      const media = (built.media ?? []).map((x) => x.bytes.buffer);
      post({ id: m.id, built }, [built.die.buffer, built.stamp.buffer, ...media]);
    } catch (e) {
      post({ id: m.id, error: errorText(e) });
    }
  }

  let queue: Promise<void> = Promise.resolve();
  scope.onmessage = (ev: MessageEvent) => {
    const m = ev.data as FactoryIn;
    queue = queue.then(() => take(m));
  };
}

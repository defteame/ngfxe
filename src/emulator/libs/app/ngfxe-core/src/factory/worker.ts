// SPDX-License-Identifier: MPL-2.0
// The factory's worker: a module worker that runs the factory's own module (src/emulator/apps/ngfxe-web-factory, put in
// ../../wasm by `cargo xtask web`) to identify a person's firmware files and build a flash image from them, for
// ./host.ts, which starts it the first time a page identifies a file for a build and ends it on *Cancel*. The core's
// worker and a running phone never wait on a build. Each request carries an id, and its answer and a build's progress
// carry it back; requests are taken one at a time, in order (a build holds the worker to its end).
//
// A build the factory module refuses because it must boot what that module leaves out (the DSP's own code: a phone
// that runs on it alone, the 7250i's) goes to the factory's LLE module (`ngfxe_web_factory_lle`, the same factory with
// LLE mode), loaded then as its own download, so a build under the stand-in never downloads it.

import init, { build, identify, identify_files, refusal, variants } from "../../wasm/ngfxe_web_factory.js";
import initLle, { build as buildLle } from "../../wasm/ngfxe_web_factory_lle.js";
import { errorText } from "../images/rust-str.ts";
import type { Port } from "../worker/layer.ts";
import type { FirmwareFile } from "../generated/protocol.ts";
import type { FactoryIn, FactoryOut, Given, Variants } from "./host.ts";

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
    loaded ??= init();
    await loaded;
    if (m.type === "identify") {
      const identified = JSON.parse(identify(m.name, await bytesOf(m.file))) as FirmwareFile;
      post({ id: m.id, identified });
      return;
    }
    if (m.type === "identify_folder") {
      const [names, bytes] = await named(m.files);
      const identified = JSON.parse(identify_files(m.name, names, bytes)) as FirmwareFile;
      post({ id: m.id, identified });
      return;
    }
    if (m.type === "variants") {
      // the variants a build of these files offers: the factory module's listing, LLE or not
      const [names, bytes] = await named(m.files);
      post({ id: m.id, variants: JSON.parse(variants(m.build, names, bytes)) as Variants });
      return;
    }
    // the files given, whole: the factory finds the installer, or the set, and the product file among them
    const [names, bytes] = await named(m.files);
    // whether the factory module makes this image (`ngfxe_emu_factory::runs_here`); if not, the LLE module does
    const lle = refusal(m.build) !== undefined;
    if (lle) {
      loadedLle ??= initLle();
      await loadedLle;
    }
    const built = (lle ? buildLle : build)(m.build, m.variant, names, bytes, (stage, done, of) => {
      post({ id: m.id, progress: { stage, done, of } });
    });
    post({ id: m.id, built }, [built.die.buffer, built.stamp.buffer]);
  } catch (e) {
    post({ id: m.id, error: errorText(e) });
  }
}

let queue: Promise<void> = Promise.resolve();
scope.onmessage = (ev: MessageEvent) => {
  const m = ev.data as FactoryIn;
  queue = queue.then(() => take(m));
};

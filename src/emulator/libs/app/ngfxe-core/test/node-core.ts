// SPDX-License-Identifier: MPL-2.0
// @ngfxe/core under Node, for the Node tests (this folder's `node-*.ts` and `opfs-*.ts`, which `tests/tests/` runs):
// the web core's module runs in the Node process itself on one end of a `MessageChannel`, the client on the other. It
// is the same protocol and core as in a browser's worker, behind the same layers (../src/worker/stack.ts: the pre-built
// images, the firmware table, the content layer, whose PC module loads from the same folder) except the built-in
// sounds (no sounds folder: a sound the machine asks for is silent), with memory for storage (Node has neither OPFS nor
// IndexedDB) and no display or sound. No page loads it: it belongs to the tests, not the package.

import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { pathToFileURL } from "node:url";
import { inflateRawSync } from "node:zlib";

import type { CoreOptions, NgfxeCore } from "../src/api.ts";
import { Client } from "../src/client.ts";
import type { CoreHandle, LoadPc, PcModule } from "../src/content/layer.ts";
import type { PhoneOptions } from "../src/generated/protocol.ts";
import type { ImagesEnv } from "../src/images/layer.ts";
import type { FilesWorker } from "../src/phone-files/page.ts";
import { type FilesGlue, runFilesWorker } from "../src/phone-files/run.ts";
import type { CoreModule } from "../src/worker/layer.ts";
import { startCoreStack } from "../src/worker/stack.ts";

/** What the web core's glue exports (`../wasm/ngfxe_web_core.d.ts`). */
interface Glue extends CoreModule<CoreHandle> {
  initSync(module: { module: BufferSource }): unknown;
  set_build?: (moduleSha256: string) => void;
}

/** The PC's own module from `wasmDir` (`ngfxe_web_pc.js`, `ngfxe_web_pc_bg.wasm`, as `cargo xtask web` leaves them),
 *  instantiated at once, when a test first installs something. */
function nodePc(wasmDir: string): LoadPc {
  return async () => {
    const pc = (await import(pathToFileURL(join(wasmDir, "ngfxe_web_pc.js")).href)) as PcModule & {
      initSync(module: { module: BufferSource }): unknown;
    };
    pc.initSync({ module: await readFile(join(wasmDir, "ngfxe_web_pc_bg.wasm")) });
    return pc;
  };
}

/** A phone's files worker in this process, its module from `wasmDir` (`ngfxe_web_files.js`, `ngfxe_web_files_bg.wasm`),
 *  on one end of a channel as a browser's worker is on its own. */
function nodeFiles(wasmDir: string, tab: string): () => FilesWorker {
  return () => {
    const { port1, port2 } = new MessageChannel();
    const glue: FilesGlue = {
      default: async () => {
        const m = (await import(glueUrl(wasmDir, "ngfxe_web_files.js", tab))) as FilesGlue & {
          initSync(module: { module: BufferSource }): unknown;
        };
        m.initSync({ module: await readFile(join(wasmDir, "ngfxe_web_files_bg.wasm")) });
        glue.PhoneFiles = m.PhoneFiles;
        glue.NewCard = m.NewCard;
        glue.CardChange = m.CardChange;
        glue.card_of_image = m.card_of_image;
      },
      PhoneFiles: undefined as unknown as FilesGlue["PhoneFiles"],
      NewCard: undefined as unknown as FilesGlue["NewCard"],
      CardChange: undefined as unknown as FilesGlue["CardChange"],
      card_of_image: undefined as unknown as FilesGlue["card_of_image"],
    };
    runFilesWorker(glue, port2);
    const w: FilesWorker = {
      onmessage: null,
      onerror: null,
      postMessage: (m, transfer) => {
        port1.postMessage(m, transfer ?? []);
      },
      terminate: () => {
        port1.close();
      },
    };
    port1.onmessage = (ev) => w.onmessage?.(ev);
    return w;
  };
}

/** The module `file` of `wasmDir`, an instance of its own for each `tab`. */
const glueUrl = (wasmDir: string, file: string, tab: string): string =>
  pathToFileURL(join(wasmDir, file)).href + (tab === "" ? "" : `?tab=${tab}`);

/** A core in this process from the module in `wasmDir` (`ngfxe_web_core.js` and `ngfxe_web_core_bg.wasm`, as
 *  `cargo xtask web` leaves them — with `options.dsp` `lle`, the LLE module's `ngfxe_web_core_lle.js` and
 *  `ngfxe_web_core_lle_bg.wasm`; with `options.family` (`tiku`), the family's `ngfxe_web_machine_tiku.js` and
 *  `ngfxe_web_machine_tiku_bg.wasm`): its client. `dispose()` closes the channel, so the
 *  process can end. `images` gives the pre-built images layer another `fetch` or place for partial files (tests).
 *  `build`: the build's identity the core is handed as the worker script hands it (the module's SHA-256), so it keeps
 *  the translators' stores; none without. `tab`: a name for each core where a test runs two as two tabs of one browser
 *  (`./opfs.ts`'s `asTab`, `./locks.ts`), each with a module instance of its own. */
export async function startNodeCore(
  wasmDir: string,
  options: Omit<CoreOptions, "endpoint"> = {},
  images: ImagesEnv = {},
  build?: string,
  tab = "",
): Promise<NgfxeCore> {
  // a family's machine module holds the whole library in place of the others, as a page's core for the family does
  const name =
    options.family !== undefined
      ? `ngfxe_web_machine_${options.family}`
      : options.dsp === "lle"
        ? "ngfxe_web_core_lle"
        : "ngfxe_web_core";
  const glue = (await import(glueUrl(wasmDir, `${name}.js`, tab))) as Glue;
  glue.initSync({ module: await readFile(join(wasmDir, `${name}_bg.wasm`)) });
  if (build !== undefined) glue.set_build?.(build);
  const { port1, port2 } = new MessageChannel();
  // the worker's stack without the built-in sounds layer: the Node tests name no sounds folder
  startCoreStack(port2, glue, { pc: nodePc(wasmDir), sounds: null, images });
  const core = new Client({ store: "memory", links: "", ...options }, port1, null, null, nodeFiles(wasmDir, tab));
  const dispose = core.dispose.bind(core);
  core.dispose = () => {
    dispose();
    port1.close();
    port2.close();
  };
  return core;
}

/** `name`'s value on this script's command line (`--name value`); `undefined` where it is not given. */
export function opt(name: string): string | undefined {
  const args = process.argv.slice(2);
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
}

/** The file `image` taken into `core`'s library, and the first image of the library that runs: its key and its
 *  options. */
export async function runnableImage(core: NgfxeCore, image: string): Promise<{ key: string; options: PhoneOptions }> {
  await core.import([new File([new Uint8Array(readFileSync(image))], basename(image))]);
  const model = await core.library();
  const row = model.images.find((i) => i.why == null);
  if (!row) throw new Error(`no firmware image runs: ${JSON.stringify(model.images)}`);
  return { key: row.key, options: { ...(model.options.find(([k]) => k === row.key)?.[1] ?? model.defaults) } };
}

/** A phone named `name` made of `image`'s first runnable image, `extra` over its options: its key, its options and its
 *  folder (its path from the storage's root). */
export async function madePhone(
  core: NgfxeCore,
  image: string,
  name: string,
  extra: Partial<PhoneOptions> = {},
): Promise<{ key: string; options: PhoneOptions; folder: string }> {
  const row = await runnableImage(core, image);
  const options = { ...row.options, ...extra };
  const key = await core.makePhone(row.key, name, options, "hle");
  return { key, options, folder: `ngfxe/phones/${key.slice("phone:".length)}` };
}

/** The phone `key` run 3 s at full speed, its folder written (its flash image, journal, clock and log); unless
 *  `running`, then closed and the library listed again by the core, so nothing of the phone's is left to come. */
export async function ranAMoment(core: NgfxeCore, key: string, options: PhoneOptions, running: boolean): Promise<void> {
  await core.open(key, { ...options, sound: false, keep_state: true });
  core.command({ cmd: "full_speed", on: true });
  await new Promise((ok) => setTimeout(ok, 3000));
  if (running) return;
  const closed = new Promise<void>((ok) => {
    const off = core.on("state", (e) => {
      if (e.state === "closed") {
        off();
        ok();
      }
    });
  });
  core.close();
  await closed;
  await core.refresh();
}

/** A zip's files, by their paths under its one folder. */
export async function unzipped(zip: Blob): Promise<Map<string, Uint8Array>> {
  const b = Buffer.from(await zip.arrayBuffer());
  const out = new Map<string, Uint8Array>();
  const end = b.lastIndexOf("PK\x05\x06", undefined, "latin1");
  let at = b.readUInt32LE(end + 16);
  for (let i = 0; i < b.readUInt16LE(end + 10); i++) {
    const [name, extra, comment] = [b.readUInt16LE(at + 28), b.readUInt16LE(at + 30), b.readUInt16LE(at + 32)];
    const local = b.readUInt32LE(at + 42);
    const from = local + 30 + b.readUInt16LE(local + 26) + b.readUInt16LE(local + 28);
    const raw = b.subarray(from, from + b.readUInt32LE(at + 20));
    const path = b.toString("utf8", at + 46, at + 46 + name).replace(/^[^/]*\//, "");
    out.set(path, new Uint8Array(b.readUInt16LE(at + 10) === 0 ? raw : inflateRawSync(raw)));
    at += 46 + name + extra + comment;
  }
  return out;
}

/** The run's JSON line printed, then the core ended and the process with it: exit 0 where `result.ok` holds. A held
 *  request is never answered, so nothing else would end the process. */
export function finish(result: Record<string, unknown>, core: NgfxeCore): never {
  process.stdout.write(`${JSON.stringify(result)}\n`);
  core.dispose();
  process.exit(result.ok === true ? 0 : 1);
}

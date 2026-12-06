// SPDX-License-Identifier: MPL-2.0
// The core worker's layers in front of its module, composed once: the page's messages meet the pre-built images layer
// (../images/layer.ts) first, then the firmware table's (./firmware.ts), the content layer (../content/layer.ts) and
// the built-in sounds' (../sounds/layer.ts), then the module; the core's messages go back the same way. The browser's
// worker (../worker-run.ts) and the tests' Node core (`test/node-core.ts`, no sounds folder) start the same stack.

import { type CoreHandle, type LoadPc, withContent } from "../content/layer.ts";
import { type ImagesEnv, startWithImages } from "../images/layer.ts";
import { type LoadSounds, type SoundFiles, withSounds } from "../sounds/layer.ts";
import { withFirmwareTable } from "./firmware.ts";
import type { CoreModule, Port } from "./layer.ts";

/** What the layers take: the PC module's loader, the built-in sounds' files and decoder (null: no sounds layer, as
 *  under Node), and the pre-built images' `fetch` and partial files (a test's; else the scope's own). */
export interface StackEnv {
  pc: LoadPc;
  sounds: { files: SoundFiles | null; load: LoadSounds } | null;
  images?: ImagesEnv;
}

/** Starts `core`'s module on `port` behind the worker's layers (module head). */
export function startCoreStack(port: Port, core: CoreModule<CoreHandle>, env: StackEnv): void {
  const sounds = env.sounds === null ? core : withSounds(core, env.sounds.files, env.sounds.load);
  startWithImages(port, withFirmwareTable(withContent(sounds, env.pc)), env.images ?? {});
}

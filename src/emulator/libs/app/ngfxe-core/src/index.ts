// SPDX-License-Identifier: MPL-2.0
// @ngfxe/core: the web core's typed client, which the app uses to run a phone. `createCore()` returns an `NgfxeCore`:
// the core in its worker (the wasm module `cargo xtask web` builds), the desktop's native core over IPC, or
// `options.endpoint`. The protocol's types are generated from the Rust (`cargo xtask gen ts`) and re-exported here. The
// mock, a fake phone in the page with no wasm for tests and development, is `@ngfxe/core/mock`, so a page that never
// asks for it never downloads it.

import type { CoreOptions, NgfxeCore } from "./api.ts";
import { Client } from "./client.ts";
import { Factory } from "./factory/host.ts";
import { LazyTransport, inDesktop, nativeCore } from "@ngfxe/host-web/transport";
import { PROTOCOL } from "./generated/protocol.ts";
import { watchSecond } from "./second.ts";
import { workerName, type WorkerConfig } from "./worker/config.ts";
import { familyCoreWorker, familyFactoryWorker, secondNot } from "./families.ts";
import { errorText } from "./images/rust-str.ts";
import type { FilesIn } from "./phone-files/messages.ts";
import { fetchModule } from "./worker/stall.ts";

export type * from "./api.ts";
export type * from "./generated/protocol.ts";
// a skin manifest as typed data (`ngfxe.skin/5`, generated from its schema), each type named `Skin5…`
export type * from "./generated/skin-5.ts";
export { SKIN5 } from "./generated/skin-5.ts";
export {
  AUDIO_QUEUES,
  BROADCAST_PAGES_MAX,
  BROADCAST_TOPIC_MAX,
  CONFIG_ITEMS,
  CONTENT_EXTS,
  CONTENT_OFFERED,
  DEFAULT_OPTIONS,
  DESKTOP_CAPABILITIES,
  DSP_RUNNING,
  ENV_SCHEMA,
  FIRMWARE_EXTS,
  FLAG_PREFIX,
  FLAGS,
  FLAGS_STORED,
  KEEP_SOUNDS_DESKTOP,
  KEEP_SOUNDS_WEB,
  LCD_STRENGTH_MAX,
  LCD_STRENGTH_MIN,
  LCD_STRENGTH_STEP,
  LOGO_DOTS,
  MAIL_ACCOUNT,
  MAIL_DEFAULT_FROM,
  MAIL_FILES_MAX,
  MAX_SCALE,
  MMS_DEFAULT_FROM,
  MMS_PICTURE_MAX,
  MODS,
  OTA_APPEARS,
  OTA_APPEARS_AT,
  OTA_JAD_MAX,
  OTA_JAR_MAX,
  PICTURE_DOTS,
  PICTURE_TEXT_MAX,
  POP_PORT_LINE,
  PROTOCOL,
  SHORTCUT_NAMES,
  SMS_NAME_MAX,
  SMS_PARTS_MAX,
  SOUNDS_KEPT_MAX,
  SOUNDS_KEPT_MIN,
  SPEECH_CODECS,
  SYNC_FILES_MAX,
  WEB_CAPABILITIES,
  WEB_DEFAULT_KEYS,
} from "./generated/protocol.ts";
export { BRIDGE_LINKS } from "./client.ts";
// the event emitter both cores keep their listeners in, for an app's own core
export { Emitter } from "./events.ts";
export { NGFXE_REGISTRY } from "./images/ngfxe.ts";
// the families whose modules a page loads only for them, their models, and the marks their images carry at their head
export {
  FAMILIES,
  FAMILY_HEAD,
  familiesOffered,
  familyOfBoard,
  familyOfBuild,
  familyOfFiles,
  familyOfHead,
  familyOfProduct,
  isFamily,
  nandOf,
  withFamilies,
  type Family,
  type Nand,
} from "./families.ts";
export { dropEntries, filesOfDrop, walkEntries, type DroppedFile } from "./files.ts";
export { reportOf } from "./report.ts";
export { Held, modifierOf, onMac, reachedOn, targetOf, verdict } from "./keys.ts";
export { ACCENT, NumberBlock, bringsCtrl, characterOf, keyboardOn } from "./typing.ts";
export { dimFactor, exactSize } from "./display.ts";
export { glassOf, pictureSize } from "./glass.ts";
export { noBroadcast, noService, smsCount, smsNoSender, smsSender } from "./sms.ts";
// what a browser must have for the web core (./needs.ts), checked before the core and each phone start
export { NEEDS, WASM_PROBE, lacking, lackingWords } from "./needs.ts";
export type { BrowserScope, Need, NeedAt } from "./needs.ts";
// the longest queue the sound's ring holds
export { ADAPTIVE_ARMED_MS, AUDIO_QUEUE_MAX_MS } from "./audio-ring.ts";
// the sink's output that carries the vibra motor (its speed, the buzz's envelope)
export { MOTOR_OUTPUT } from "./motor.ts";
export type { MessageShape, TransportStats } from "@ngfxe/host-web/transport";
export { host, inDesktop, nativeCore, type Host } from "@ngfxe/host-web/transport";
export {
  base64Of,
  base64OfBytes,
  broughtOf,
  kindOf,
  lookOfKind,
  namesSkin,
  posesOf,
  CARD_HEIGHT,
  skinCard,
  skinFor,
  skinImageUrl,
  skinRef,
  viewKey,
  type SkinRect,
} from "./skins.ts";

/** What a core says as it stops because its second worker was gone in the middle of a run, as far as the 6230 (`the
 *  A-DSP's …`, `ngfxe-node-tiku`'s `src/line.rs`) and the 7610 and 6600 (`the DSP's …`, `ngfxe-subsys-lead3`'s) say
 *  the same. */
export const SECOND_GONE = "DSP's processor core is gone";

/** That happened on this page: the cores made after it run every processor of the phone in their one worker. */
let secondGone = false;

/** The core's own worker: the package's bootstrap, which the app's bundler builds with the machine module's glue, or
 *  with `dsp: "lle"` the LLE module's (fetched only then, so a visitor on the stand-in never downloads it), or with a
 *  `family` that family's machine module (./families.ts). Each is its own worker entry, so the bundler emits each
 *  module as its own asset. */
function coreWorker(options: CoreOptions): Worker {
  const maker = options.xlatMaker;
  // the worker's settings travel in its name (./worker/config.ts): the LLE translator's makers (`nomaker`: none;
  // `noring` keeps their answers to messages on an isolated page), its second workers and the built-in sounds' folder
  const config: WorkerConfig = {
    maker: {
      on: maker !== false,
      rounds: maker === "rounds",
      ...(maker === "warm0" ? { warmAhead: 0 as const } : {}),
      ...(options.xlatMakers === undefined ? {} : { makers: options.xlatMakers }),
      ring: options.xlatRing !== false,
    },
    ...(secondGone ? { second: false, why: "lost" } : secondOf(options)),
    sounds: soundsFolder(options.sounds),
  };
  if (options.family !== undefined) {
    return familyCoreWorker(options.family, config);
  }
  const name = workerName(options.dsp === "lle", config);
  return options.dsp === "lle"
    ? new Worker(new URL("./worker-lle.ts", import.meta.url), { type: "module", name })
    : new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name });
}

/** Which processors of the core's phones may have a second worker (`CoreOptions.secondCore`), and why none. */
function secondOf({ secondCore, family }: CoreOptions): Pick<WorkerConfig, "second" | "threads" | "why"> {
  if (secondCore === 2 || secondCore === 3) return { second: true, threads: secondCore };
  if (secondCore === false || secondCore === 1) return { second: false };
  if (secondCore === undefined || secondCore === true) return { second: true };
  if (secondCore === "modem" || secondCore === "engine") return { second: secondCore };
  const why = secondNot(family, secondCore);
  return why === null ? { second: true } : { second: false, why };
}

/** The built-in sounds' folder (`CoreOptions.sounds`): the one named, else `sounds/` beside the page (none without a
 *  page); `false`: none. */
function soundsFolder(sounds: string | false | undefined): string | null {
  if (sounds === false) {
    return null;
  }
  try {
    if (sounds !== undefined) {
      return new URL(sounds, typeof document === "undefined" ? undefined : document.baseURI).href;
    }
    return typeof document === "undefined" ? null : new URL("sounds/", document.baseURI).href;
  } catch {
    return null;
  }
}

/** The factory's own worker (./factory/worker.ts), started the first time a page builds a flash image from its own
 *  files, so a page that never does never downloads the factory's module. */
function factoryWorker(): Worker {
  return new Worker(new URL("./factory/worker.ts", import.meta.url), {
    type: "module",
    name: "ngfxe-factory",
  });
}

/** The files module compiled, once for every files worker of the page. */
let filesModule: Promise<WebAssembly.Module> | null = null;

/** A phone's files worker (./phone-files/worker.ts), started for each phone whose files a page opens, so a page that never
 *  does never downloads the files module. The page hands it the module: the worker itself may reach no network. */
function filesWorker(): Worker {
  const w = new Worker(new URL("./phone-files/worker.ts", import.meta.url), { type: "module", name: "ngfxe-files" });
  filesModule ??= fetchModule(new URL("../wasm/ngfxe_web_files_bg.wasm", import.meta.url));
  filesModule.then(
    (module) => {
      w.postMessage({ type: "module", module } satisfies FilesIn);
    },
    (e: unknown) => {
      // the next worker tries again
      filesModule = null;
      w.postMessage({ type: "module", module: null, why: errorText(e) } satisfies FilesIn);
    },
  );
  return w;
}

/** A core (module head): the one at `options.endpoint`; in the desktop app's web view, the native core over its IPC
 *  (./desktop-transport.ts, its own chunk); in the Android app over its native core, that one over the shell's port
 *  (./android-transport.ts, its own chunk); else in its worker. */
export function createCore(options: CoreOptions = {}): NgfxeCore {
  if (options.endpoint) {
    return new Client(options, options.endpoint, null);
  }
  if (inDesktop()) {
    const load = () => import("./desktop-transport.ts").then((m) => new m.DesktopTransport());
    return new Client(options, new LazyTransport(load, PROTOCOL), null);
  }
  if (nativeCore()) {
    const load = () => import("./android-transport.ts").then((m) => m.androidTransport());
    return new Client(options, new LazyTransport(load, PROTOCOL, "the app's core"), null);
  }
  if (options.worker) {
    const worker = options.worker();
    return new Client(options, worker, worker);
  }
  const worker = coreWorker(options);
  watchSecond(worker);
  const core = new Client(options, worker, worker, new Factory(factoryWorker, familyFactoryWorker), filesWorker);
  core.on("dead", (e) => {
    secondGone ||= e.message.includes(SECOND_GONE);
  });
  return core;
}

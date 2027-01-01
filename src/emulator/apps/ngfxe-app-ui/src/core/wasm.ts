// SPDX-License-Identifier: MPL-2.0
// The web core (`@ngfxe/core`) behind the app's `Core` interface: its client over the wasm core in its worker
// (`createWasmCore`), or its mock (`createNgMockCore`: no wasm, a fake phone drawn as the core draws;
// `@ngfxe/core/mock`, loaded on demand). The adapter maps the core's `{ type: … }` events to the app's, its key
// bindings to the key map's words and the menus' shortcuts (`./bindings.ts`), the display's scale (the core draws the
// screen at it, dimmed as its light goes), one download per file (the core's `download` event; `exportPhone`'s answer
// is the same file, as are a snapshot's and a screenshot's), the pictures beside the page (`skinFiles.ts`) and content
// install (the files to the core's worker, whose content layer installs them with the PC's own module; the queue back
// as `content`).
//
// The DSP: the core's worker runs the LLE module (the phone's own DSP code, the default) or the machine module (HLE
// mode), chosen when it starts (the page's stored choice, or `?dsp=`). `setDsp` starts the other: the core is ended, a
// new worker loads the other module over the same storage, and every listener the app gave moves to it. If it does not
// start, the previous one starts again and the app is told why. A family of models still being brought up that the
// page offers (./family.ts) has its own machine module, which runs every phone: `setFamily` starts it (or today's
// again) the same way, the DSP kept. Either waits first for the imports still in flight (`IMPORT_WAIT_MS` at most):
// ending the core under one would refuse its answer, though the import itself is done (a phone instance's zip whose
// phone is the family's, as its library lands before the import's answer).

import { createCore as createNgCore, lacking, lackingWords, reportOf, skinCard } from "@ngfxe/core";
import type { BrowserScope, CoreOptions, EnvFile, NgfxeCore, SkinPackage, DspMode } from "@ngfxe/core";

import { dspOf, storedDsp } from "./dsp";
import { offeredFamilies, storedFamily } from "./family";

import { builtinKeymapText } from "./builtinKeymaps";
import { builtinFileUrl } from "./skinFiles";
import { draftOpenedOf, openedOf } from "./skinOpen";
import { keymapInfo, shortcutsOf } from "./bindings";
import { MOTOR } from "./buzz";
import { imagesOf, internetOf, linksOf, loadEnv, nativeCore } from "./env";
import { flagOn, flagText, hostSwitches, readStored, resolveFlags, secondCoreOn, type Flags } from "./flags";
import { androidBrowser, appleBrowser, chromiumBrowser, firefoxBrowser } from "../shared/lib/browser";
import { diag, diagNow } from "../shared/lib/diag";
import { asError, errorText } from "../shared/lib/text";
import { browserUse, clearBrowser } from "./browserStorage";
import { clearStorage } from "@ngfxe/ui-kit/storage";
import { deadline } from "../shared/lib/deadline";
import { browserPictures, hostPictures } from "./pictures";
import type {
  Core,
  CoreEventName,
  CoreEvents,
  ImportFile,
  ImportFor,
  KeyVerdict,
  PhoneOptions,
  Skin,
  SkinPicture,
  SkinView,
} from "./types";

/** Drops the protocol's `type` tag from an event. */
function untag<T extends { type: string }>(e: T): Omit<T, "type"> {
  const { type, ...rest } = e;
  return rest;
}

/** Where a built-in skin's picture is: under `skins/<package>/` beside the app's page (`./skinFiles.ts`; `cargo xtask
 *  web` puts the packages there: the picture as it is, its cutout a lossless WebP with alpha). An imported skin's
 *  picture is the core's (`skinFile`). */
export function photoUrl(
  skin: Pick<Skin, "package">,
  picture: Pick<SkinView, "file">,
  base: string = document.baseURI,
): string {
  return builtinFileUrl(skin.package, picture.file, base);
}

/** A built-in skin package's files, fetched from beside the page as shipped (`skins/<package>/<file>`), which a
 *  duplicate's core holds to the built-in manifest. Rejects with the file a fetch did not give. */
export async function builtinFiles(
  pkg: Pick<SkinPackage, "id" | "files">,
  base: string = document.baseURI,
): Promise<{ name: string; file: Blob }[]> {
  return Promise.all(
    pkg.files.map(async (name) => {
      const r = await fetch(builtinFileUrl(pkg.id, name, base));
      if (!r.ok) throw new Error(`${name} of the skin ${pkg.id}: ${r.status} ${r.statusText}`);
      return { name, file: await r.blob() };
    }),
  );
}

/** How long an imported skin's picture is waited for before it is asked again, and before it is given up after the
 *  second ask, ms. The core's answer can be lost on the way (the desktop's channel), which would leave the phone's
 *  picture waited for ever. Given up, the picture fails as `PhotoPhone`'s failure (Generic, said). Far above a
 *  picture's own time (a TIFF read and made a PNG on a loaded machine). */
export const SKIN_FILE_MS = 15_000;

/** The most a switch of module (`setDsp`, `setFamily`) waits for the imports still in flight to answer, ms. */
export const IMPORT_WAIT_MS = 60_000;

/** An imported skin's picture: the core's bytes as an object URL, made once per picture; asked again once where no
 *  answer has come within `SKIN_FILE_MS` (an answer to either ask counts), given up after the second. Each ask is kept
 *  in the page's diagnosis (`../shared/lib/diag.ts`'s `skinAsks`): when, and what came of it after how long. */
function installedUrl(
  ng: NgfxeCore,
  cache: Map<string, string>,
  skin: Skin,
  picture: SkinPicture,
  ms: number = SKIN_FILE_MS,
): Promise<string> {
  const k = `${skin.package}:${picture.sha256}`;
  const had = cache.get(k);
  if (had !== undefined) return Promise.resolve(had);
  const what = `${skin.package}'s ${picture.file}`;
  const unanswered = (e: unknown) => e instanceof Error && e.message.startsWith(`${what}: no answer`);
  const ask = () => {
    const a = diag.skinAsks.push({ package: skin.package, file: picture.file, at: diagNow(), outcome: "pending" });
    return deadline(ng.skinFile(skin.package, picture.file), ms, what).then(
      (blob) => {
        Object.assign(a, { outcome: "blob", ms: diagNow() - a.at, bytes: blob.size });
        return blob;
      },
      (e: unknown) => {
        Object.assign(a, {
          outcome: unanswered(e) ? "no answer" : "refused",
          ms: diagNow() - a.at,
          words: errorText(e),
        });
        throw e;
      },
    );
  };
  return ask()
    .catch((e: unknown) => {
      // a refusal is the core's (no such picture): only an unanswered ask is asked again
      if (unanswered(e)) return ask();
      throw e;
    })
    .then((blob) => {
      const url = URL.createObjectURL(pictureBlob(blob, picture));
      cache.set(k, url);
      return url;
    });
}

/** A picture's bytes as an image takes them: an SVG drawing (`picture`: its view, or its file's name) typed as SVG,
 *  since an `<img>` shows SVG bytes only under that type; any other picture as it came. */
export function pictureBlob(blob: Blob, picture: Pick<SkinView, "format"> | string): Blob {
  const svg = typeof picture === "string" ? /\.svg$/i.test(picture) : picture.format === "svg";
  return svg && blob.type !== "image/svg+xml" ? new Blob([blob], { type: "image/svg+xml" }) : blob;
}

/** What `adaptCore` needs to know of the core it wraps. */
interface AdaptOptions {
  kind: "wasm" | "mock";
  /** Where the host links go, for the About dialog. */
  links: string;
  /** A new core with this DSP and this family's module (null: today's), for `setDsp` and `setFamily`: the machine's
   *  own, the LLE module's or the family's worker. Without it the core keeps the DSP and module it was made with. */
  remake?: (dsp: DspMode, family: string | null) => NgfxeCore;
  /** The family whose module the first core runs (null or left out: today's). */
  family?: string | null;
  /** The families the page offers apart. */
  families?: readonly string[];
  /** The browser a phone's screen is handed over in (to the core's worker), asked what it lacks before a phone powers
   *  on (`@ngfxe/core`'s needs). None: nothing asked (the desktop's core draws natively; a test's scripted core). */
  browser?: BrowserScope;
  /** What a key leaves queued of a held cushion, milliseconds (`?audio.floor`: a run's own setting); left out: the
   *  core's own, the target. */
  floorMs?: number;
  /** The cushion an adaptive queue arms, milliseconds (`?audio.armed`: a run's own setting); left out: the app's. */
  armedMs?: number;
}

/** The app's `Core` over `@ngfxe/core`'s. */
export function adaptCore(first: NgfxeCore, opts: AdaptOptions): Core {
  const browser = opts.browser;
  let ng = first;
  let family: string | null = opts.family ?? null;
  let attached = new WeakSet<HTMLCanvasElement>();
  let scale = 1;
  let margin = 0;
  let plain = false;
  let strength = 100;
  let display = false;
  /** The phone's other displays that were given a canvas (`attachSubDisplay`). */
  const others = new Set<number>();
  /** Whether the core dims the screen as its light goes: where the running phone's board names a display light (one
   *  that names none shows its screen lit). */
  let dims = true;
  let stats: Record<string, unknown> | null = null;
  const statsOf = (c: NgfxeCore) =>
    c.on("stats", (s) => {
      stats = untag(s);
    });
  let offStats = statsOf(ng);
  /** The core now running is gone (its module panicked, its worker ended): it answers nothing any more. */
  let gone = false;
  const goneOf = (c: NgfxeCore) =>
    c.on("dead", () => {
      gone = true;
    });
  let offGone = goneOf(ng);
  /** The start of a core that took the place of one that was gone, until a phone is opened in it. */
  let starting: Promise<unknown> | null = null;
  /** The imports asked of the core now running and not answered yet: a switch of module waits for them. */
  const imports = new Set<Promise<unknown>>();
  /** Until every import in flight has answered, or `IMPORT_WAIT_MS` has gone by. */
  const importsAnswered = async () => {
    if (imports.size === 0) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    await Promise.race([
      Promise.allSettled([...imports]),
      new Promise((ok) => {
        timer = setTimeout(ok, IMPORT_WAIT_MS);
      }),
    ]);
    clearTimeout(timer);
  };
  const skinUrls = new Map<string, string>();
  /** Whether the browser is asked to keep the page's storage: the machine's core where its host says so (the mock's
   *  page keeps nothing worth asking for). */
  const keepsStorage = (capabilities: readonly string[]) =>
    opts.kind === "wasm" && capabilities.includes("persist_storage");
  let storageAsks = 0;
  /** The app's listeners, each on the core now running (moved to a new one by `setDsp`). */
  const subs = new Set<{ event: CoreEventName; emit: (p: unknown) => void; off: () => void }>();

  const attach = (event: CoreEventName, emit: (p: unknown) => void): (() => void) => {
    switch (event) {
      case "library":
        return ng.on("library", (e) => {
          emit(untag(e));
        });
      case "report":
        return ng.on("import_report", (e) => {
          emit(reportOf(e));
        });
      case "opened":
        return ng.on("opened", (e) => {
          emit({ face: e.face, folder: e.folder });
        });
      case "status":
        return ng.on("status", (e) => {
          emit(untag(e));
        });
      case "lights":
        return ng.on("lights", (e) => {
          emit(untag(e));
        });
      case "state":
        return ng.on("state", (e) => {
          emit(e.state);
        });
      case "notice": {
        const a = ng.on("notice", (e) => {
          emit({
            text: e.text,
            error: e.error,
            options_not_kept: e.options_not_kept ?? null,
            not_deleted: e.not_deleted ?? null,
            old_snapshot: e.old_snapshot ?? null,
            earlier_run: e.earlier_run ?? null,
            late: e.late ?? false,
          });
        });
        const b = ng.on("error", (e) => {
          emit({ text: e.message, error: true });
        });
        return () => {
          a();
          b();
        };
      }
      case "log":
        return ng.on("log", (e) => {
          emit(e.lines);
        });
      case "rewind":
        return ng.on("rewind", (e) => {
          emit({ step: e.step, path: e.path, failed: e.failed, what: e.what, before_ms: e.before_ms });
        });
      case "download":
        return ng.on("download", (e) => {
          emit({ name: e.name, blob: e.blob });
        });
      case "mmsSent":
        return ng.on("mms_sent", (e) => {
          emit({ id: e.id, to: e.to, subject: e.subject, folder: e.folder, parts: e.parts });
        });
      case "mailSent":
        return ng.on("mail_sent", (e) => {
          emit({ id: e.id, to: e.to, subject: e.subject, text: e.text, folder: e.folder, files: e.files });
        });
      case "sync":
        return ng.on("sync", (e) => {
          emit({ stage: e.stage, counts: e.counts, kept: e.kept ?? null });
        });
      case "pcSync":
        return ng.on("pc_sync", (e) => {
          emit(untag(e));
        });
      case "cameraPreview":
        return ng.on("camera_preview", (e) => {
          emit({ width: e.width, height: e.height, rgb: e.rgb });
        });
      case "liveRight":
        return ng.on("live_right", (e) => {
          emit({ device: e.device, right: e.right });
        });
      case "imported":
        return ng.on("imported", (e) => {
          if (e.purpose !== "probe") emit({ purpose: e.purpose, path: e.path });
        });
      case "keymap":
        return ng.on("keys", (e) => {
          emit(keymapInfo(untag(e), ng.keymapText()));
        });
      case "dead":
        return ng.on("dead", (e) => {
          emit(e.message);
        });
      case "image":
        return ng.on("image", (e) => {
          emit({ id: e.id, transfer: e.transfer });
        });
      case "content":
        return ng.on("content", (e) => {
          emit(untag(e));
        });
      case "received":
        return ng.on("received", (e) => {
          emit(untag(e));
        });
      case "headset":
        return ng.on("headset", (e) => {
          emit(untag(e));
        });
      case "drag":
        return ng.on("drag", (e) => {
          emit(e.guess);
        });
      case "cardFiles":
        return ng.on("card_files", (e) => {
          emit({ folder: e.folder ?? null });
        });
      case "closeAsked":
        return ng.on("close_asked", () => {
          emit(null);
        });
      case "made":
        return ng.on("made", (e) => {
          emit({ key: e.key });
        });
      case "snapshots":
        return ng.on("snapshots", (e) => {
          emit({ key: e.key, list: e.list });
        });
      case "build":
        return ng.on("build", (e) => {
          emit({ build: e.build, progress: e.progress });
        });
      case "offered":
        return ng.on("firmware_files", (e) => {
          emit(e.files);
        });
      case "gateway":
        return ng.on("gateway", (e) => {
          emit({ health: e.health, internetOff: e.internet_off ?? null, relayOff: e.relay_off ?? null });
        });
      case "storageSilent":
        return ng.on("storage_silent", (e) => {
          emit(e.silent);
        });
      case "files":
        return ng.on("files", (e) => {
          emit(untag(e));
        });
      case "personal":
        return ng.on("personal", (e) => {
          emit({ rows: e.rows });
        });
      case "personalFound":
        return ng.on("personal_found", (e) => {
          emit(untag(e));
        });
      case "filesDeleting":
        return ng.on("files_deleting", (e) => {
          emit(untag(e));
        });
      case "filesSaving":
        return ng.on("files_saving", (e) => {
          emit(untag(e));
        });
      case "skins":
        return ng.on("skin_library", (e) => {
          emit(untag(e));
        });
    }
    return () => undefined;
  };

  const on = <E extends CoreEventName>(event: E, cb: (payload: CoreEvents[E]) => void): (() => void) => {
    const sub: { event: CoreEventName; emit: (p: unknown) => void; off: () => void } = {
      event,
      emit: cb as (p: unknown) => void,
      off: () => undefined,
    };
    sub.off = attach(event, sub.emit);
    subs.add(sub);
    return () => {
      sub.off();
      subs.delete(sub);
    };
  };

  /** Ends the running core and starts `next` (made at once, so none of its first messages is missed), with every
   *  listener moved to it. */
  const swap = (make: () => NgfxeCore) => {
    for (const s of subs) s.off();
    offStats();
    offGone();
    ng.dispose();
    gone = false;
    ng = make();
    offStats = statsOf(ng);
    offGone = goneOf(ng);
    for (const s of subs) {
      s.off = attach(s.event, s.emit);
      // what the core before waited for ended with it
      if (s.event === "storageSilent") s.emit(false);
    }
    attached = new WeakSet();
    display = false;
    others.clear();
    stats = null;
  };

  return {
    async ready() {
      const r = await ng.ready();
      const capabilities = r.capabilities;
      // the browser's own word on the storage, asking no one. The app asks only once a phone is made (`askStorage`),
      // never at start: Firefox asks the person before it answers, and a start that waited never ended
      const persisted = keepsStorage(capabilities) ? await ng.persisted() : null;
      return {
        kind: opts.kind,
        storage: r.storage,
        persisted,
        links: opts.links,
        dims: true,
        about: [
          opts.kind === "wasm"
            ? `core           ${r.host} — ngfxe ${r.version} (protocol ${r.protocol})`
            : `core           @ngfxe/core's mock (no machine: a test pattern, the keys echoed)`,
        ],
        capabilities,
        unavailable: r.unavailable,
        audioQueue: r.audio_adaptive === true ? "adaptive" : (r.audio_queue ?? null),
        left: r.resume?.key ?? null,
      };
    },
    async askStorage() {
      if (!keepsStorage((await ng.ready()).capabilities)) return null;
      storageAsks++;
      return ng.persist();
    },
    dsp: () => ng.dsp,
    family: () => family,
    families: () => opts.families ?? [],
    ...(opts.remake
      ? {
          async setDsp(dsp: DspMode) {
            const remake = opts.remake;
            if (!remake || dsp === ng.dsp) return;
            const before = ng.dsp;
            await importsAnswered();
            swap(() => remake(dsp, family));
            try {
              await ng.ready();
            } catch (e) {
              // the other module did not start: the previous one again, and the app told why
              swap(() => remake(before, family));
              throw asError(e);
            }
          },
          async setFamily(next: string | null) {
            const remake = opts.remake;
            if (!remake || next === family) return;
            const before = family;
            // an import still in flight answers first: its library can land before its answer (a phone instance whose
            // phone is the family's), and ending the core then would refuse an import that is done
            await importsAnswered();
            const dsp = ng.dsp;
            swap(() => remake(dsp, next));
            family = next;
            try {
              await ng.ready();
            } catch (e) {
              // the family's module did not start: the previous one again, and the app told why
              swap(() => remake(dsp, before));
              family = before;
              throw asError(e);
            }
          },
        }
      : {}),
    on,
    library: () => ng.library(),
    refresh() {
      void ng.refresh();
    },
    remember(key, options: PhoneOptions) {
      ng.remember(key, options);
    },
    importFiles(files: ImportFile[], purpose: ImportFor) {
      const asked = ng.import(files, purpose).catch((e: unknown) => {
        console.error("ngfxe: an import failed:", e);
      });
      imports.add(asked);
      void asked.finally(() => imports.delete(asked));
    },
    remove: (key) => {
      ng.remove(key);
    },
    reset: (key) => {
      ng.reset(key);
    },
    async exportPhone(key, options) {
      // the zip arrives as the core's `download` event (the answer is the same file: not saved twice)
      await ng.exportPhone(key, options);
    },
    async exportImage(key, name, snapshot) {
      // the file arrives as the core's `download` event, like Export phone's zip
      await ng.exportImage(key, name, snapshot);
    },
    async saveSound(name) {
      return (await ng.saveSound(name)).path ?? null;
    },
    async saveText(name, text) {
      return (await ng.saveText(name, text)).path ?? null;
    },
    makeCard: (card) => ng.makeCard(card),
    insertCard: (key, card, replace) => ng.insertCard(key, card, replace),
    takeOutCard: (key, replace) => ng.takeOutCard(key, replace),
    pickCardFiles: () => ng.pickCardFiles(),
    cardAdd: (key, folder, files) => ng.cardAdd(key, folder, files),
    cardFolder: (key, into, name) => ng.cardFolder(key, into, name),
    cardDelete: (key, files, folders) => ng.cardDelete(key, files, folders),
    finishWriting: () => ng.finishWriting(),
    async saveCard(key, name) {
      // the file arrives as the core's `download` event
      await ng.saveCard(key, name);
    },
    async open(key, options, from, fast, left) {
      // the core that took the place of one that was gone (`closePhone`) may still be starting
      const started = starting;
      starting = null;
      if (started !== null) await started;
      const face = await ng.open(key, options, from, fast, left);
      const lit = face.lights.some((l) => l.kind === "display");
      if (lit !== dims) {
        dims = lit;
        if (display) ng.setDisplay({ scale, dim: dims, margin, plain, strength });
        for (const n of others) ng.setDisplay({ display: n, dim: dims });
      }
      return face;
    },
    closePhone() {
      display = false;
      others.clear();
      ng.close();
      // the phone of a core that is gone: another core takes its place, so the phone can be started again
      const remake = opts.remake;
      if (!gone || !remake) return;
      const dsp = ng.dsp;
      swap(() => remake(dsp, family));
      starting = ng.ready();
    },
    // the screen handed to the core's worker: what the browser lacks for it, where there is one to ask
    ...(browser === undefined ? {} : { phoneLacks: () => lackingWords(lacking(browser, "phone"), "phone") }),
    attachDisplay(canvas) {
      // a canvas's control is transferred once (React's development mode mounts twice)
      if (attached.has(canvas)) return;
      attached.add(canvas);
      ng.attachDisplay(canvas, { scale, dim: dims, margin, plain, strength });
      display = true;
    },
    attachSubDisplay(n, canvas) {
      // drawn at the display's own pixels; the page sizes the canvas
      if (!attached.has(canvas)) {
        attached.add(canvas);
        ng.attachDisplay(canvas, { display: n, scale: 1, dim: dims });
        others.add(n);
      }
      // a canvas the core has cannot be given back: it is drawn on until the display's next one takes its place
      return () => undefined;
    },
    displayScale(s, m = 0, flat = false, strong = 100) {
      scale = s;
      margin = m;
      plain = flat;
      strength = strong;
      if (display) ng.setDisplay({ scale, dim: dims, margin, plain, strength });
    },
    async attachAudio(context, queueMs, destination, adaptive) {
      // a host that plays the sound itself (the desktop's) takes no page audio; the sink's motor follows the buzz's
      // model as the sound is heard
      if (!(await ng.ready()).capabilities.includes("page_audio")) return null;
      const ms = adaptive === true && opts.armedMs !== undefined ? opts.armedMs : queueMs;
      return ng.attachAudio(context, destination, ms, MOTOR, opts.floorMs, adaptive);
    },
    setAudioQueue(ms, floorMs, adaptive) {
      const armed = adaptive === true && opts.armedMs !== undefined ? opts.armedMs : ms;
      ng.setAudioQueue(armed, floorMs ?? opts.floorMs, adaptive);
    },
    onVibraHeard: (f) => ng.onVibraHeard(f),
    onVibraAhead: (f) => ng.onVibraAhead(f),
    // the page's own camera and microphone, live: `@ngfxe/core`'s LiveSource is the app's LiveAttached
    attachCamera: (stream, name) => ng.attachCamera(stream, { name }),
    attachMic: (stream, name, context) => ng.attachMic(stream, context ? { name, context } : { name }),
    keyboard(k): KeyVerdict {
      const v = ng.keyboard(k);
      return { prevent: v.prevent, shortcut: v.shortcut, lacks: v.lacks, instead: v.instead };
    },
    focusLost: () => {
      ng.focusLost();
    },
    pressKey: (key, down) => {
      ng.pressKey(key, down);
    },
    command: (c) => {
      ng.command(c);
    },
    shortcuts: () => shortcutsOf(ng.keys),
    keymap: () => Promise.resolve(keymapInfo(ng.keys, ng.keymapText())),
    async checkKeymap(text) {
      const b = await ng.checkKeymap(text);
      return { errors: b.errors, notes: b.notes, bound: b.keys.length };
    },
    async saveKeymap(text) {
      return keymapInfo(await ng.writeKeymap(text), text);
    },
    reloadKeymap() {
      ng.runShortcut("keymap-reload");
    },
    builtinKeymap: builtinKeymapText,
    skinUrl: (skin, picture) =>
      skin.installed ? installedUrl(ng, skinUrls, skin, picture) : Promise.resolve(photoUrl(skin, picture)),
    probe: (request, image, more) => ng.probe(request, image, more),
    hash: (path) => ng.hash(path),
    skinList: () => {
      ng.skinList();
    },
    skinPictureUrl: (pkg, file) =>
      pkg.built_in
        ? Promise.resolve(builtinFileUrl(pkg.id, file))
        : ng.skinFile(pkg.id, file).then(
            (blob) => URL.createObjectURL(pictureBlob(blob, file)),
            () => null,
          ),
    skinCard: (id, file, frame) => {
      const c = skinCard(file, frame);
      return c && { url: photoUrl({ package: id }, c), scale: c.scale };
    },
    skinExport: (pkg) => {
      if (!pkg.built_in || !ng.capabilities.includes("import")) {
        ng.skinExport(pkg.id);
        return;
      }
      // a built-in package's files from beside the page, as for a duplicate; a file not fetched is the core's to name
      void builtinFiles(pkg)
        .catch(() => [])
        .then((files) => {
          ng.skinExport(pkg.id, { files });
        });
    },
    skinDuplicate: async (from, id, title, replace = false) => {
      // a built-in package's files from beside the page, sent where the host takes the page's files (the browser's
      // core); the desktop's core reads the copy its app embeds
      const files = from.built_in && ng.capabilities.includes("import") ? await builtinFiles(from) : [];
      return ng.skinDuplicate(from.id, id, title, { files, replace });
    },
    skinRename: (id, title) => ng.skinRename(id, title),
    skinDiscardDraft: (id) => {
      ng.skinDiscardDraft(id);
    },
    skinKeepDraft: (id, draft) => ng.skinKeepDraft(id, draft),
    skinReadDraft: async (id) =>
      draftOpenedOf(await ng.skinReadDraft(id), async (f) =>
        URL.createObjectURL(pictureBlob(await ng.skinFile(id, f, true), f)),
      ),
    skinOpen: async (pkg) =>
      openedOf(await ng.skinOpen(pkg.id), pkg.built_in, async (f) =>
        URL.createObjectURL(pictureBlob(await ng.skinFile(pkg.id, f), f)),
      ),
    skinSave: (id, manifest, more) => ng.skinSave(id, manifest, more),
    skinSaveCopy: async (from, manifest, replace = false, more = {}) => {
      // a built-in package's files from beside the page, as for a duplicate
      const builtIn = from.built_in && ng.capabilities.includes("import") ? await builtinFiles(from) : [];
      return ng.skinSaveCopy(from.id, manifest, { ...more, builtIn, replace });
    },
    skinNew: (manifest, files) => ng.skinNew(manifest, files),
    skinCheck: (manifest, board) => ng.skinCheck(manifest, board),
    skinImportSvg: (manifest, view, svg, size, board) => ng.skinImportSvg(manifest, view, svg, size, board),
    skinExportSvg: (manifest, view, size) => ng.skinExportSvg(manifest, view, size),
    catalog: (server) => ng.catalog(server),
    imageSource: (settings) =>
      ng.imageSource ? ng.imageSource(settings) : Promise.reject(new Error("this app keeps no registries of its own")),
    fetchImage: (id, replace) => ng.fetchImage(id, { replace }),
    cancelImage: (id) => {
      ng.cancelImage(id);
    },
    install: (files, folder) => {
      ng.install(files, folder);
    },
    // the host's own services: answered by a host that announces them
    pick: (what, folder) => {
      ng.pick(what, folder);
    },
    dropInto: (folder, card) => {
      ng.dropInto(folder, card);
    },
    openFolder: (key) => {
      ng.openFolder(key);
    },
    closeWindow: () => {
      ng.closeWindow();
    },
    holdClose: (hold) => {
      ng.holdClose(hold);
    },
    async devices() {
      const d = await ng.devices();
      return { cameras: d.cameras, mics: d.mics, error: d.error ?? null };
    },
    hostCamera: (name) => {
      ng.hostCamera(name);
    },
    hostMic: (name) => {
      ng.hostMic(name);
    },
    cameraSource: (scene, path) => {
      ng.cameraSource(scene, path);
    },
    watchUses: (on) => {
      ng.watchUses(on);
    },
    previewCamera: (on) => {
      ng.previewCamera(on);
    },
    cameraCard: (lines) => {
      ng.cameraCard(lines);
    },
    keepDsp: (dsp) => {
      ng.keepDsp(dsp);
    },
    // a phone's own files (`phone_files`)
    openFiles: (key) => {
      ng.openFiles(key);
    },
    refreshFiles: (key) => {
      ng.refreshFiles(key);
    },
    closeFiles: (key) => {
      ng.closeFiles(key);
    },
    fileBytes: (key, id) => ng.fileBytes(key, id),
    saveFiles: (key, ids, personal) => ng.saveFiles(key, ids, personal),
    exportFiles: (key, what) => ng.exportFiles(key, what),
    cancelFiles: (key) => {
      ng.cancelFiles(key);
    },
    clearReceived: (ids) => {
      ng.clearReceived(ids);
    },
    headset: (cmd) => {
      ng.headset(cmd);
    },
    readPersonal: (lists) => ng.readPersonal(lists),
    stopPersonal: () => {
      ng.stopPersonal();
    },
    deleteFiles: (files, folders) => ng.deleteFiles(files, folders),
    makeFolder: (into, name) => ng.makeFolder(into, name),
    stopDelete: () => {
      ng.stopDelete();
    },
    synchronise: (how) => {
      ng.synchronise(how);
    },
    stopSynchronise: () => {
      ng.stopSynchronise();
    },
    // the desktop's page runs no module of its own: its core's host decodes
    ...(nativeCore() ? hostPictures(ng) : { pictures: browserPictures() }),
    // the phones and their snapshots, the firmware this ngfxe builds
    makePhone: (image, name, options, dsp) => ng.makePhone(image, name, options, dsp),
    editPhone: (key, change) => {
      ng.editPhone(key, change);
    },
    copyPhone: (key, name, snapshot) => ng.copyPhone(key, name, snapshot),
    snapshots: (key) => ng.snapshots(key).then((e) => ({ key: e.key, list: e.list })),
    nameSnapshot: (key, file, name) => {
      ng.nameSnapshot(key, file, name);
    },
    removeSnapshot: (key, file) => {
      ng.removeSnapshot(key, file);
    },
    firmware: () => ng.firmware(),
    firmwareFiles: (files, product) => ng.firmwareFiles(files, product),
    firmwareVariants: (build, paths) => ng.firmwareVariants(build, paths),
    buildImage: (build, paths, variant) => ng.buildImage(build, paths, variant),
    cancelBuild: (build) => {
      ng.cancelBuild(build);
    },
    letGoFirmware: (paths) => {
      ng.letGoFirmware(paths);
    },
    queue: (cmd) => {
      ng.queue(cmd);
    },
    debugState: () => ({
      kind: opts.kind,
      dsp: ng.dsp,
      stats,
      state: ng.state,
      keys_down: ng.status?.keys_down ?? null,
      // how often this page asked the browser to keep its storage (the drivers check: none on load, one at the first
      // phone made)
      storage_asks: storageAsks,
      // what the way to the core counted (the desktop's: messages given up or dropped, the post on its way)
      transport: ng.transportStats(),
    }),
    dispose() {
      ng.dispose();
    },
    // *Storage…*: the core's answer, and in a browser what the page keeps beside it (none on the desktop)
    async storage() {
      const use = await ng.storage();
      return { use, browser: nativeCore() ? null : await browserUse() };
    },
    async removeLeftovers() {
      const use = await ng.removeLeftovers();
      return { use, browser: nativeCore() ? null : await browserUse() };
    },
    async clearCache() {
      const use = await ng.clearCache();
      return { use, browser: nativeCore() ? null : await browserUse() };
    },
    // *Clear all data*: the core's files first (refused while a phone runs), then in a browser the page's, with the
    // core ended so no worker holds a file while the site clears the origin's storage; the page loads again after
    async clearData() {
      const use = await ng.clearData();
      if (use.busy != null) return { use, browser: nativeCore() ? null : await browserUse() };
      if (nativeCore()) {
        // the web view's own settings (the theme, the panels' state) go with the rest
        clearStorage();
        clearStorage("session");
        return { use, browser: null, reload: true };
      }
      ng.dispose();
      await clearBrowser();
      return { use, browser: null, reload: true };
    },
  };
}

/** The machine's core in its worker, set by the page's flags (`./flags.ts`; `env` and `flags` the page's, else read and
 *  resolved here; the query names below are their aliases):
 *  - `?store=opfs|idb|memory`: where it keeps the phones.
 *  - `?images=URL`: the pre-built images' registry (else the environment's, else the page's own `/images/`:
 *    `./env.ts`'s `imagesOf`).
 *  - the DSP its phones run with (`dspOf`): which module the worker loads.
 *  - `?xlat=off`: LLE mode's DSP translator off, the phone's DSP code interpreted alone (a diagnosis; on by default).
 *  - `?xlatmaker=off`: the core's worker makes the translator's blocks itself instead of the maker worker beside it (a
 *    diagnosis and A/B); `?xlatmaker=rounds` lets a making ask for a further round, `?xlatmaker=warm0` makes a warm
 *    start's blocks at their first meeting only, `?xlatmakers=N` starts N makers (measurements).
 *  - `?xlatring=off`: the maker answers by messages on a cross-origin isolated page (the ring's A/B).
 *  - `?secondcore=on|off`: a processor of the phone on a second worker (the 6230's audio DSP), or every one in the
 *    core's (a diagnosis and A/B); left out, as the browser and the phone's family are (`secondCoreOn`).
 *  - `?mcuxlat=on|off`: the node's speed switch `mcu-xlat`, the MCU's translator (LLE module; a measurement and a
 *    diagnosis; left out, the node as built).
 *  - `?trace-ports=on`: the firmware trace transport's message-port traffic (ports 0xED and 0xEE) kept in the phone's
 *    session log and the page's (off by default: some 200 lines a second).
 *  - `?audio.floor=MS`: what a key leaves queued of a held cushion, milliseconds (the timing legs' setting; left out,
 *    the target: the key's sound at once).
 *  - `?audio.armed=MS`: the cushion an adaptive queue arms, milliseconds (the timing legs' setting; left out, 1.5 s). */
export async function createWasmCore(
  search: string = window.location.search,
  given?: { env: EnvFile | null; flags: Flags },
): Promise<Core> {
  // what the core cannot start without, where this browser lacks it: said, and nothing started (`@ngfxe/core`'s needs;
  // the desktop's core runs natively)
  if (!nativeCore()) {
    const words = lackingWords(lacking(globalThis as BrowserScope, "start"), "start");
    if (words !== null) throw new Error(words);
  }
  const q = new URLSearchParams(search);
  // a run's key floor (`?audio.floor=MS`), or the core's own
  const floorText = q.get("audio.floor");
  const floorMs = floorText === null || !/^\d+$/.test(floorText) ? undefined : Number(floorText);
  const armedText = q.get("audio.armed");
  const armedMs = armedText === null || !/^\d+$/.test(armedText) ? undefined : Number(armedText);
  // the page's environment: the relay the phone's internet goes to, whether the links are on
  const env = given ? given.env : await loadEnv();
  const flags = given ? given.flags : resolveFlags(search, env, readStored());
  const links = linksOf(search, env, flags);
  const options: CoreOptions = { links, internet: internetOf(env, document.cookie) };
  // the host switches (LLE mode's translator; the node's speed switches: the MCU's translator; the host's log: the
  // trace transport's ports) and the worker's own setting, as the flags resolved them
  const sw = hostSwitches(flags);
  if (sw.xlat === false) options.xlat = false;
  if (sw.speed.length > 0) options.speed = sw.speed;
  if (sw.log.length > 0) options.log = sw.log;
  const mk = flagText(flags, "dsp.xlat_maker");
  if (mk === "off") options.xlatMaker = false;
  if (mk === "rounds" || mk === "warm0") options.xlatMaker = mk;
  if (flags["dsp.xlat_makers"].source !== "default") options.xlatMakers = Number(flags["dsp.xlat_makers"].value);
  if (!flagOn(flags, "dsp.xlat_ring")) options.xlatRing = false;
  const other = appleBrowser() ?? (firefoxBrowser() ? "firefox" : null);
  options.secondCore = secondCoreOn(flags, chromiumBrowser(), androidBrowser(), other);
  const store = flagText(flags, "debug.store");
  if (
    flags["debug.store"].source !== "default" &&
    (store === "opfs" || store === "idb" || store === "memory" || store === "auto")
  ) {
    options.store = store;
  }
  // the pre-built images' registry: the query's, else the environment's (with the site's cookies), else the page's own
  Object.assign(options, imagesOf(env, flags, window.location.href));
  // the families of models still being brought up the page offers (in a browser, the Release flag's), and the one whose
  // module this browser last ran for a phone it holds
  const families = offeredFamilies(flags, nativeCore());
  if (families.length > 0) options.families = families;
  const family = storedFamily(families);
  const remake = (dsp: DspMode, f: string | null) =>
    createNgCore({ ...options, dsp, ...(f === null ? {} : { family: f }) });
  // a host that keeps the DSP choice (`host_dsp`: the desktop's `dsp.toml`) wins over this page's stored choice, unless
  // the query asks for one (`?dsp=`: the tests')
  const asked = q.get("dsp") === "hle" || q.get("dsp") === "lle";
  const first = createNgCore({
    ...options,
    dsp: dspOf(search, storedDsp(search)),
    dspFromHost: !asked,
    ...(family === null ? {} : { family }),
  });
  return adaptCore(first, {
    kind: "wasm",
    links: links === "" ? "off on this site" : links,
    remake,
    family,
    families,
    // the page's browser, whose worker draws the screen; the desktop's core draws it natively
    ...(nativeCore() ? {} : { browser: globalThis as BrowserScope }),
    ...(floorMs === undefined ? {} : { floorMs }),
    ...(armedMs === undefined ? {} : { armedMs }),
  });
}

/** `@ngfxe/core`'s mock: a fake phone in the page, drawn as the core draws (no wasm, no worker). Its module is fetched
 *  only when a page asks for it (`?core=mock`), never with the product's. */
export async function createNgMockCore(): Promise<Core> {
  const { MockCore } = await import("@ngfxe/core/mock");
  return adaptCore(new MockCore(), { kind: "mock", links: "none (the mock)" });
}

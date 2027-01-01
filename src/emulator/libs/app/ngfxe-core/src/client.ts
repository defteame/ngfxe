// SPDX-License-Identifier: MPL-2.0
// The client of the real core: `NgfxeCore` over a port to it (its worker in a browser, the desktop's IPC in its web
// view, a `MessageChannel` end under Node). Every message is an envelope of the typed protocol, whose fields
// src/emulator/libs/app/ngfxe-app-proto/src/protocol.rs lists.

import type {
  CameraSource,
  CoreEvents,
  EventOf,
  CoreEventName,
  CoreOptions,
  DeadEvent,
  DevicesEvent,
  DisplayOptions,
  DownloadEvent,
  FirmwareVariantsEvent,
  SkinFileEvent,
  Endpoint,
  FetchImageOptions,
  ImagesSettings,
  HashResult,
  ImportFile,
  ImportResult,
  InstallFile,
  KeyboardOptions,
  KeyInput,
  LiveOptions,
  LiveSource,
  MadeCard,
  MicOptions,
  MicSource,
  MotorModel,
  NewMemoryCard,
  NgfxeCore,
  ProbeAnswer,
  ProbeFiles,
  Ready,
  SavedEvent,
  SkinDoc,
  SkinDraftKeep,
  SkinDraftKept,
  SkinDraftRead,
  SkinDuplicateMore,
  SkinSaveCopyMore,
  SkinSaveFiles,
  SkinSaved,
  SnapshotsEvent,
  StorageEvent,
  VibraAhead,
  VibraHeard,
} from "./api.ts";
import { abortError, failure, imageEnd, noPersonal } from "./answers.ts";
import { streamCamera } from "./camera.ts";
import { canShare } from "./can-share.ts";
import { Emitter } from "./events.ts";
import { type Builds, CoreBuilds, PageBuilds } from "./factory/builds.ts";
import { laysOf, withFamilies } from "./families.ts";
import type { Lay } from "./images/rules.ts";
import type { Factory } from "./factory/host.ts";
import { CoreFiles, type FilesExport, type PhoneFilesHost } from "./phone-files/files.ts";
import { isReceived } from "./phone-files/received.ts";
import type { About, CardChanged } from "./phone-files/messages.ts";
import { type FilesWorker, PageFiles } from "./phone-files/page.ts";
import { importFiles } from "./files.ts";
import { CameraLink, MicLink, endsWith, isStream } from "./live.ts";
import { LAYER_REQS, PROTOCOL, WEB_DEFAULT_KEYS } from "./generated/protocol.ts";
import type {
  Capability,
  ImageOffer,
  Command,
  ContentView,
  Event,
  Face,
  FilesDeleted,
  FolderMade,
  FilesSaved,
  FirmwareFile,
  ImportFor,
  ImportReport,
  KeyBindings,
  KeyVerdict,
  Model,
  PersonalData,
  PersonalList,
  PhoneCommand,
  PhoneApp,
  PhoneFile,
  PhoneFolder,
  PhoneLeft,
  PhoneOptions,
  PhoneState,
  HeadsetCmd,
  PhoneStatus,
  PickFor,
  ProbeRequest,
  QueueCmd,
  RestartFrom,
  ShortcutName,
  SkinChecked,
  SkinSvgExported,
  SkinSvgImported,
  Support,
  DspMode,
  Via,
} from "./generated/protocol.ts";
import { Held, attachKeys, onMac, reachedOn, runShortcut, verdict } from "./keys.ts";
import { noneTakenIn, reportOf } from "./report.ts";
import { aheadOf, heardAt, PAGE_PORT, vibraOfCode } from "./motor.ts";
import { Pace } from "./pace.ts";
import { broughtOf } from "./skins.ts";
import { soundMemory } from "./sound-share.ts";
import { persistStorage, persistedStorage } from "./storage.ts";
import { keyboardOn } from "./typing.ts";
import type { Transport, TransportStats } from "@ngfxe/host-web/transport";
import { errorText } from "@ngfxe/host-web/text";

/** What travels beside a command. */
interface Beside {
  files?: unknown[];
  port?: MessagePort;
  /** What the core hands its sound over in, beside its worklet's port (./sound-share.ts). */
  memory?: SharedArrayBuffer;
  canvas?: OffscreenCanvas;
  /** A live camera frame's RGBA pixels. */
  pixels?: ArrayBuffer;
  /** How a `catalog`'s registry and its downloads are asked (the images layer): `include` sends the site's cookies. */
  credentials?: RequestCredentials;
  /** Beside `catalog`: the lays whose images, those of a lay of its own, the page is offered (`./families.ts`). */
  lays?: readonly Lay[];
}

/** Bytes to send with a command: a `Blob` as is; a buffer or typed array as its own `ArrayBuffer`. */
function fileOf(v: Blob | ArrayBuffer | Uint8Array): Blob | ArrayBuffer {
  if (v instanceof Uint8Array) {
    return v.slice().buffer;
  }
  return v;
}

/** A reason said after a colon: its first word in lower case where it is a plain word (`The files need …`), a name's
 *  letters kept (`Song.mp3`, `MP3`), as the core joins a card's (`ngfxe_app_driver`'s `after_colon`). */
function afterColon(why: string): string {
  return /^[A-Z][a-z']*$/.test(why.split(" ")[0] ?? "") ? why.charAt(0).toLowerCase() + why.slice(1) : why;
}

/** Refuses a change of a memory card that names anything not on it: a phone's own memory is never written from outside. */
function onCard(held: readonly { readonly card?: boolean }[], what: "file" | "folder"): void {
  if (held.some((h) => h.card !== true)) throw new Error(`Memory card: that ${what} is not on it`);
}

/** What a memory card's change in a page's files worker comes to, its failure said as the core says a card's. */
async function cardSaid(changed: Promise<CardChanged>): Promise<CardChanged> {
  try {
    return await changed;
  } catch (e) {
    throw new Error(`Memory card: ${afterColon(errorText(e))}`, { cause: e });
  }
}

/** The default registry (no `images` option): this origin's `/images/`, where the site serves a published folder
 *  (`npm run preview` with `NGFXE_IMAGES_DIR`, the local stack, the hosted app's Worker); null without a page (Node). */
function defaultImages(): string | null {
  const loc = (globalThis as { location?: { origin?: string } }).location;
  return loc?.origin && loc.origin !== "null" ? `${loc.origin}/images/` : null;
}

/** A file message refused because its file is missing (`refuseFile`): a download by name, or a skin picture by skin and
 *  file, with the words shown to the person. */
type Refused = { why: string } & ({ download: string } | { skin: string; file: string });

/** `ngfxe bridge` on this computer, at its own ports (`ngfxe_site_policy::BRIDGE_PORTS`, which the core knows): where the
 *  PC tools' links go by default, and what `env.json` calls it. */
export const BRIDGE_LINKS = "bridge";

/** How long an export whose file is a download waits for the core, ms: a backstop for a core that died or went silent.
 *  The core bounds each stage itself (its keeper wait 30 s, then a stage over its 30 s: 60 s; *Export flash image*'s
 *  reads 30 s each, the image's and the NAND's beside it: 60 s) and names the stage that did not answer, so its words
 *  come first. 30 s more covers slow lookups, and
 *  the page still gives up 30 s before a scene's 120 s wait for the zip ends. A given-up export stays given up
 *  (`abandoned`). */
const EXPORT_SILENT_MS = 90_000;

/** How long after a phone is made its pre-built files are listed and kept, ms: its first start goes first. */
const PREPARE_MS = 15_000;

/** Takes each answer to a request (an envelope with its `req`): the event and the bytes with it (a download's file);
 *  returns whether the request is done (its id then free). */
type Take = (e: Event, blob: Blob | null) => boolean;

/** How a request is sent: `own` keeps its answers from the page's listeners (a build's import, handled here). */
interface AskOptions {
  own?: boolean;
  beside?: Beside;
  transfer?: Transferable[];
}

/** The client of a real core (module head). */
export class Client implements NgfxeCore {
  face: Face | null = null;
  status: PhoneStatus | null = null;
  state: PhoneState | null = null;
  keys: KeyBindings = WEB_DEFAULT_KEYS;
  model: Model | null = null;
  content: ContentView | null = null;
  dsp: DspMode;
  capabilities: readonly Capability[] = [];

  private readonly events = new Emitter<CoreEvents>();
  /** Requests waiting for a file (`exportPhone`, `exportImage`, `skinFile`), told when one is refused because its file
   *  is missing (`refuseFile`). */
  private readonly refused = new Set<(r: Refused) => void>();
  /** Requests waiting for answers, by id (the envelope's `req`, the page's below `LAYER_REQS`): each gets its answers in
   *  order (its events, or one `failed`); `own` keeps them from the page's listeners. */
  private readonly pending = new Map<number, { take: Take; own: boolean }>();
  /** The last request id given. */
  private lastReq = 0;
  /** The last file-bringing command's read (a skin save's, a draft's): each such command waits for the one before, so
   *  they go in the order asked whatever their files' sizes. */
  private bringing: Promise<unknown> = Promise.resolve();
  /** Exports given up (`EXPORT_SILENT_MS`) whose answer has not come, by request id, with their message prefix
   *  ("Export", "Export flash image") and whether a late file was reported. A late file is never saved, and reported
   *  once: an image's NAND that comes after it is dropped unsaid. Late failure words are shown as they come (the person
   *  was told nothing was exported). Kept until the id is given again. */
  private readonly abandoned = new Map<number, { prefix: string; told: boolean }>();
  private readonly held = new Held();
  /** The phone whose start was asked for, by the listing's face, until the core says that it opens or why not. What is
   *  pressed from there on is its: the core keeps it until the phone runs. `pose`: the position it starts in. */
  private starts: { face: Face; pose: number | undefined } | null = null;
  /** The running phone's pace as the page asked for it, held until the core's statuses agree (./pace.ts). */
  private pace = new Pace();
  private readonly readyP: Promise<Ready>;
  private dead: string | null = null;
  private text: string | null = null;
  /** What each display was last drawn by. */
  private readonly displays = new Map<number, Required<Omit<DisplayOptions, "display">>>();
  /** The live camera attached. */
  private camera: CameraLink | null = null;
  /** The page's sound node, once attached (its queue is the page's setting). */
  private sink: AudioWorkletNode | null = null;
  /** The vibra as the sound is heard (./motor.ts): listeners, the page's end of the sink's port, and whether a state is
   *  carried now. */
  private readonly hearers = new Set<(e: VibraHeard | null) => void>();
  private heardPort: MessagePort | null = null;
  private carried = false;
  /** Vibra-ons queued in the sound (./motor.ts): listeners, and the count last reported (0 when none). */
  private readonly aheadHearers = new Set<(e: VibraAhead | null) => void>();
  private ons = 0;
  private mic: MicLink | null = null;
  private readonly port: Endpoint;
  private readonly worker: Worker | null;
  private readonly images: string | null;
  /** How `images` is asked (`CoreOptions.imagesCredentials`). */
  private readonly imagesCredentials: RequestCredentials | null;
  /** Follow the host's kept DSP choice once it is ready (`CoreOptions.dspFromHost`). */
  private readonly dspFromHost: boolean;
  /** Where flash images are built (./factory/builds.ts): by the core's host, or in the page by the factory's module in
   *  its own worker when a factory is given (the browser's; none where the host builds itself, the desktop, or builds
   *  nothing, Node). */
  private readonly builds: Builds;
  /** Where a phone's own files are read (./phone-files/files.ts): by the core's host, or by this page's files workers
   *  where one is given (the browser's). */
  private readonly phoneFiles: PhoneFilesHost;
  /** Where the files the running phone sent are given and saved: by the core's side, whoever reads the phone's own. */
  private readonly sentFiles: CoreFiles;
  /** The key of the phone started last: what the empty key names. */
  private started = "";
  /** The page's network listeners, removed when the core is ended (`watchNetwork`). */
  private unwatch: () => void = () => undefined;
  /** The families the page offers (`CoreOptions.families`). */
  private readonly families: readonly string[];

  constructor(
    options: CoreOptions,
    port: Endpoint,
    worker: Worker | null,
    factory: Factory | null = null,
    files: (() => FilesWorker) | null = null,
  ) {
    this.port = port;
    this.worker = worker;
    this.sentFiles = new CoreFiles({
      send: (command) => {
        this.send(command);
      },
      ask: (command, take) => this.ask(command, take),
    });
    this.phoneFiles =
      files === null
        ? this.sentFiles
        : new PageFiles(files, {
            send: (command, port) => {
              this.send(command, port === undefined ? {} : { port }, port === undefined ? [] : [port]);
            },
            emit: (type, e) => {
              this.events.emit(type, e);
            },
            about: (key) => this.aboutPhone(key),
          });
    const core = new CoreBuilds({
      send: (command, beside) => {
        this.send(command, beside);
      },
      on: (type, f) => this.events.on(type, f),
      next: (type, pick) => this.next(type, pick),
      race: (listen) => this.race(listen),
    });
    this.builds =
      factory === null
        ? core
        : new PageBuilds(
            factory,
            {
              firmware: () => this.firmware(),
              store: (paths, files) => this.store(paths, files),
              tell: (build, progress) => {
                this.events.emit("build", { type: "build", build, progress });
              },
            },
            core,
            options.families ?? [],
          );
    this.families = options.families ?? [];
    this.images = options.images ?? null;
    this.imagesCredentials = options.imagesCredentials ?? null;
    this.dsp = options.dsp ?? "hle";
    this.dspFromHost = options.dspFromHost ?? false;
    this.port.onmessage = (ev: MessageEvent) => this.receive(ev.data);
    if (worker) {
      worker.addEventListener("error", (ev: ErrorEvent) => {
        ev.preventDefault();
        this.die(`the core's worker stopped: ${ev.message || "it did not load"}`);
      });
    }
    this.readyP = this.race<Ready>((ok, fail) => [
      this.events.on("ready", (e) => {
        if (e.protocol !== PROTOCOL) {
          fail(new Error(`the core speaks protocol ${e.protocol}; this client speaks ${PROTOCOL}`));
        } else {
          ok(e);
        }
      }),
      this.events.on("error", (e) => {
        fail(new Error(e.message));
      }),
    ]);
    // a page that never asks still learns of a refusal in its `error` listeners; this keeps an unasked rejection quiet
    this.readyP.catch(() => undefined);
    this.send({
      type: "hello",
      protocol: PROTOCOL,
      macos: options.macos ?? onMac(),
      store: options.store ?? "auto",
      links: options.links ?? BRIDGE_LINKS,
      // the internet's way, sent only when the page's environment names one
      ...(options.internet !== undefined ? { internet: options.internet } : {}),
      // LLE mode's DSP translator, sent only when turned off (on by default)
      ...(options.xlat === false ? { xlat: false } : {}),
      // the node's speed switches, sent only when the page set some
      ...(options.speed?.length ? { speed: options.speed } : {}),
      // the host's log switches, sent only when the page turned some on
      ...(options.log?.length ? { log: options.log } : {}),
      // the phones' live media kept, only where a log-taking tool's test entry asks
      ...(options.keepLiveInputs === true ? { keep_live_inputs: true } : {}),
    });
    // the page's network, for the core's path to the site's gateway (when the environment names one)
    if (options.internet?.kind === "relay") this.unwatch = this.watchNetwork();
  }

  /** Tells the core about the page's network (offline, online again, the page shown again), which its gateway path
   *  waits for or retries on at once; a module worker's own events are not relied on. Does nothing without a window
   *  (Node). Returns a function that removes the listeners. */
  private watchNetwork(): () => void {
    const win = (globalThis as { window?: Window }).window;
    const doc = (globalThis as { document?: Document }).document;
    if (win === undefined || doc === undefined) return () => undefined;
    const say = () => this.send({ type: "online", online: win.navigator.onLine });
    const shown = () => {
      if (doc.visibilityState === "visible") say();
    };
    win.addEventListener("online", say);
    win.addEventListener("offline", say);
    doc.addEventListener("visibilitychange", shown);
    if (!win.navigator.onLine) say();
    return () => {
      win.removeEventListener("online", say);
      win.removeEventListener("offline", say);
      doc.removeEventListener("visibilitychange", shown);
    };
  }

  private send(command: Command, beside: Beside = {}, transfer: Transferable[] = [], req?: number): void {
    if (this.dead !== null) {
      return;
    }
    try {
      this.port.postMessage(
        { protocol: PROTOCOL, command, ...(req !== undefined ? { req } : {}), ...beside },
        transfer,
      );
    } catch (e) {
      this.die(`a message to the core failed: ${errorText(e)}`);
    }
  }

  /** Sends `command` as a request with its own id (the envelope's `req`): `take` gets each answer with that id, in
   *  order, until it reports done; where the core is gone, its failure at once. Returns the id. */
  private ask(command: Command, take: Take, o: AskOptions = {}): number {
    this.lastReq = this.lastReq >= LAYER_REQS - 1 ? 1 : this.lastReq + 1;
    const req = this.lastReq;
    // an id given again: what a given-up request of the same id left is not this one's
    this.abandoned.delete(req);
    if (this.dead !== null) {
      take({ type: "failed", message: this.dead }, null);
      return req;
    }
    this.pending.set(req, { take, own: o.own ?? false });
    this.send(command, o.beside, o.transfer, req);
    return req;
  }

  /** Passes an answer to request `req` (`ask`), releasing the request once it is done. */
  private answer(req: number | null, e: Event, blob: Blob | null): void {
    const p = req === null ? undefined : this.pending.get(req);
    if (p !== undefined && req !== null && p.take(e, blob)) {
      this.pending.delete(req);
    }
  }

  private die(message: string): void {
    if (this.dead !== null) {
      return;
    }
    this.dead = message;
    // every request still waiting fails with the core's end
    const waiting = [...this.pending.values()];
    this.pending.clear();
    for (const p of waiting) {
      p.take({ type: "failed", message }, null);
    }
    this.phoneFiles.end(message);
    this.camera?.finish(`the core ended: ${message}`, false);
    this.mic?.finish(`the core ended: ${message}`, false);
    this.camera = null;
    this.mic = null;
    const e: DeadEvent = { type: "dead", message };
    this.events.emit("dead", e);
  }

  /** A message from the core. */
  private receive(data: unknown): void {
    if (typeof data !== "object" || data === null) {
      return;
    }
    const env = data as { protocol?: unknown; event?: unknown; blob?: unknown; req?: unknown };
    if (env.protocol !== PROTOCOL) {
      this.events.emit("error", {
        type: "error",
        message: `a message of protocol ${String(env.protocol)} from the core; this client speaks ${PROTOCOL}`,
      });
      return;
    }
    const e = env.event as Event;
    // the request this envelope answers, if any (the envelope's `req`)
    const req = typeof env.req === "number" ? env.req : null;
    const own = req !== null && this.pending.get(req)?.own === true;
    switch (e.type) {
      case "failed":
        // a request's failure: its words shown as an error notice (a given-up export's too, as they come: `abandoned`),
        // and the request rejected with them
        if (req !== null) this.abandoned.delete(req);
        if (!own) this.events.emit("notice", { type: "notice", text: e.message, error: true });
        this.answer(req, e, null);
        return;
      case "ready":
        // the page builds flash images itself where the core's host does not (./factory/builds.ts)
        // and reads a phone's own files (./phone-files/files.ts)
        for (const adds of [this.builds.adds, this.phoneFiles.adds]) {
          if (adds !== null && !e.capabilities.includes(adds)) e.capabilities = [...e.capabilities, adds];
        }
        this.capabilities = e.capabilities;
        // a host that keeps the DSP choice (`host_dsp`): the page's phones use it when the page asked to
        if (this.dspFromHost && e.dsp != null) this.dsp = e.dsp;
        break;
      case "library":
        this.model = e;
        break;
      case "config":
        if (e.name === "keymap.ini") {
          this.text = e.text;
        }
        break;
      case "keys":
        this.keys = e;
        break;
      case "opened":
        this.face = e.face;
        this.status = null;
        // what is held since its start was asked for is held on it
        if (this.starts === null) this.held.clear();
        this.starts = null;
        this.pace = new Pace();
        break;
      case "status": {
        // a status sent before the core took a pause, resume or speed change reports the old pace: the page's request
        // stands until the core's reports catch up (./pace.ts)
        const s = this.pace.report(e);
        this.status = s;
        this.events.emit("status", s);
        return;
      }
      case "state":
        this.state = e.state;
        if (
          e.state === "closed" ||
          (typeof e.state === "object" &&
            ("refused" in e.state || "camera_refused" in e.state || "old_snapshot" in e.state))
        ) {
          this.face = null;
          this.status = null;
        }
        break;
      case "download": {
        // a given-up export's file arriving after all: not saved, reported once with its export's prefix, and any file
        // of it after that (an image's NAND) dropped unsaid (`abandoned`)
        const late = req === null ? undefined : this.abandoned.get(req);
        if (late !== undefined) {
          if (!late.told) {
            late.told = true;
            this.events.emit("notice", {
              type: "notice",
              text: `${late.prefix}: ${e.name} arrived too late and was not saved: export again`,
              error: true,
            });
          }
          return;
        }
        // the file travels with the message (`blob`): a message without it is refused in words (its request too), never
        // passed on as an empty file to save; any Blob, whatever its size, is the core's file and goes on as is
        if (!(env.blob instanceof Blob)) {
          const why = `Download ${e.name}: the core's message came without its file; nothing saved`;
          this.refuseFile({ download: e.name, why });
          this.answer(req, { type: "failed", message: why }, null);
          return;
        }
        const d: DownloadEvent = { ...e, blob: env.blob };
        this.events.emit("download", d);
        this.answer(req, e, env.blob);
        return;
      }
      case "skin_file": {
        // an imported skin's picture travels with the message (`blob`), or the core says why there are no bytes
        // (`error`); a message with neither is refused in words and its place left as for a failed load, never an empty
        // picture; any Blob goes on as is
        const blob = env.blob instanceof Blob ? env.blob : null;
        if (blob === null && e.error == null) {
          this.refuseFile({
            skin: e.id,
            file: e.file,
            why: `Skin ${e.id}'s ${e.file}: the core's message came without its file; nothing shown`,
          });
          return;
        }
        const d: SkinFileEvent = { ...e, blob };
        this.events.emit("skin_file", d);
        return;
      }
      case "file_bytes":
      case "card_read":
        // a phone's file, or its memory card's, travels with the message (`blob`): its request's alone
        this.answer(req, e, env.blob instanceof Blob ? env.blob : null);
        return;
      case "probe":
        // the translators' store a probe kept travels with its answer (`blob`)
        if (!own) this.events.emit(e.type, e);
        this.answer(req, e, env.blob instanceof Blob ? env.blob : null);
        return;
      case "need_frame":
        this.camera?.ask(e.width, e.height);
        break;
      case "content":
        this.content = { phone: e.phone, items: e.items };
        break;
      default:
        break;
    }
    // a request's own answers (a build's import) are the client's alone; the page's listeners hear the rest
    if (!own) this.events.emit(e.type, e);
    this.answer(req, e, null);
    if (e.type === "panic") {
      this.die(`the core panicked: ${e.message}`);
    }
  }

  /** A request's answer: `listen` subscribes the listeners that settle it (each given `ok` and `fail`; one may just
   *  observe) and returns their removals. All are removed at the first settle; the core's death rejects it with the
   *  reason, and a core already gone rejects at once, so nothing waits forever. */
  private race<T>(listen: (ok: (v: T) => void, fail: (e: Error) => void) => (() => void)[]): Promise<T> {
    if (this.dead !== null) {
      return Promise.reject(new Error(this.dead));
    }
    return new Promise<T>((resolve, reject) => {
      const offs: (() => void)[] = [];
      const run = { settled: false };
      const settle = (then: () => void) => {
        if (run.settled) return;
        run.settled = true;
        for (const off of offs.splice(0)) off();
        then();
      };
      const fail = (e: Error) => {
        settle(() => {
          reject(e);
        });
      };
      offs.push(
        this.events.on("dead", (e) => {
          fail(new Error(e.message));
        }),
      );
      const mine = listen((v) => {
        settle(() => {
          resolve(v);
        });
      }, fail);
      // settled while `listen` subscribed: remove its listeners at once
      if (run.settled) {
        for (const off of mine) off();
      } else {
        offs.push(...mine);
      }
    });
  }

  /** The next event named `type` that `pick` accepts (all, without one); rejects when the core dies first. */
  private next<K extends CoreEventName>(type: K, pick?: (e: CoreEvents[K]) => boolean): Promise<CoreEvents[K]> {
    return this.race((ok) => [
      this.events.on(type, (e) => {
        if (!pick || pick(e)) ok(e);
      }),
    ]);
  }

  ready(): Promise<Ready> {
    return this.readyP;
  }

  transportStats(): TransportStats | null {
    const t = this.port as Partial<Transport>;
    return typeof t.stats === "function" ? t.stats() : null;
  }

  library(): Promise<Model> {
    return this.model ? Promise.resolve(this.model) : this.next("library");
  }

  refresh(): Promise<Model> {
    const m = this.next("library");
    this.send({ type: "refresh" });
    return m;
  }

  import(files: FileList | Iterable<File | ImportFile>, purpose: ImportFor = "images"): Promise<ImportResult> {
    const list = importFiles(files);
    return new Promise((ok, fail) => {
      const paths: string[] = [];
      this.ask(
        { type: "import", purpose, paths: list.map((f) => f.path) },
        (e) => {
          if (e.type === "imported") paths.push(e.path);
          else if (e.type === "import_report") ok({ report: reportOf(e), paths });
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return e.type !== "imported";
        },
        { beside: { files: list.map((f) => f.file) } },
      );
    });
  }

  /** A file message that came without its file (no `Blob`): shown to the person as an error notice (`r.why`: which file
   *  and why), and the requests waiting for it rejected with the same words; nothing to save or show. */
  private refuseFile(r: Refused): void {
    for (const f of [...this.refused]) f(r);
    this.events.emit("notice", { type: "notice", text: r.why, error: true });
  }

  /** Calls `f` for each file refused because its file is missing (`refuseFile`); returns its removal. */
  private onRefused(f: (r: Refused) => void): () => void {
    this.refused.add(f);
    return () => {
      this.refused.delete(f);
    };
  }

  remove(key: string): void {
    this.send({ type: "remove", key });
  }

  reset(key: string): void {
    this.send({ type: "reset", key });
  }

  exportPhone(key: string, options: { history?: boolean } = {}): Promise<DownloadEvent | SavedEvent> {
    return new Promise<DownloadEvent | SavedEvent>((ok, fail) => {
      let silent: ReturnType<typeof setTimeout> | undefined;
      // its answer: the zip (a download, or written where a host's own save dialog said: `host_dialogs`), or the
      // core's failure
      const without = options.history === false ? { without_history: true } : {};
      const req = this.ask({ type: "export", key, ...without }, (e, blob) => {
        if (e.type === "download" && blob !== null) ok({ ...e, blob });
        else if (e.type === "saved") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        clearTimeout(silent);
        return true;
      });
      // where the zip is a download, a core silent for `EXPORT_SILENT_MS` is given up for good, in words (a later
      // answer is not this export's outcome: `abandoned`); a host's own save dialog waits as long as the person takes
      if (!this.capabilities.includes("host_dialogs") && this.pending.has(req)) {
        silent = setTimeout(() => {
          this.pending.delete(req);
          this.abandoned.set(req, { prefix: "Export", told: false });
          fail(new Error(`Export: no zip came in ${String(EXPORT_SILENT_MS / 1000)} s: nothing exported`));
        }, EXPORT_SILENT_MS);
      }
    });
  }

  exportImage(key: string, name: string, snapshot?: string): Promise<DownloadEvent | SavedEvent> {
    return new Promise<DownloadEvent | SavedEvent>((ok, fail) => {
      let silent: ReturnType<typeof setTimeout> | undefined;
      // its answer: the file (a download, or written where a host's own save dialog said), or its failure; an image's
      // NAND comes as a download of its own just after the answer, which the page saves as it saves any
      const of = snapshot === undefined ? {} : { snapshot };
      const req = this.ask({ type: "export_image", key, name, ...of }, (e, blob) => {
        if (e.type === "download" && blob !== null) ok({ ...e, blob });
        else if (e.type === "saved") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        clearTimeout(silent);
        return true;
      });
      // as `exportPhone`: where the file is a download, a silent core is given up for good (`abandoned`); a host's own
      // save dialog waits for the person
      if (!this.capabilities.includes("host_dialogs") && this.pending.has(req)) {
        silent = setTimeout(() => {
          this.pending.delete(req);
          this.abandoned.set(req, { prefix: "Export flash image", told: false });
          fail(new Error(`Export flash image: no file came in ${String(EXPORT_SILENT_MS / 1000)} s: nothing exported`));
        }, EXPORT_SILENT_MS);
      }
    });
  }

  saveSound(name: string): Promise<SavedEvent> {
    return this.saveCopy({ type: "save_sound", name });
  }

  saveText(name: string, text: string): Promise<SavedEvent> {
    return this.saveCopy({ type: "save_text", name, text });
  }

  /** A copy the host's save dialog places: its answer, `saved` (a null path: cancelled), or the core's failure. The
   *  dialog waits for the person, so no deadline. */
  private saveCopy(command: Extract<Command, { type: "save_sound" | "save_text" }>): Promise<SavedEvent> {
    return new Promise<SavedEvent>((ok, fail) => {
      this.ask(command, (e) => {
        if (e.type === "saved") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  /** Makes a memory card to put in. In a browser `files` are what goes on it, each by its path, or the one image; the desktop's
   *  host asks for them itself, and keeps the card it made. Null: the person gave its dialog up. */
  async makeCard(card: NewMemoryCard): Promise<MadeCard | null> {
    const { from, mb = 0 } = card;
    const host = this.phoneFiles;
    if (host.newCard !== undefined) return { from, file: new File([await host.newCard(card)], "card") };
    return (await this.cardMoved({ type: "make_card", from, mb })).done ? { from } : null;
  }

  /** Puts a card into the slot of a phone that does not run: the one made, or the one taken out. */
  async insertCard(key: string, { from, file }: MadeCard, replace = false): Promise<void> {
    await this.cardMoved({ type: "insert_card", key, from, replace }, file ?? []);
  }

  /** Takes the memory card out of a phone that does not run; it is kept to be put back. */
  async takeOutCard(key: string, replace = false): Promise<void> {
    await this.cardMoved({ type: "take_out_card", key, replace });
  }

  private cardMoved(command: Command, files: File | readonly File[] = []): Promise<EventOf<"memory_card">> {
    const beside = files instanceof File ? [files] : [...files];
    return new Promise((ok, fail) => {
      this.ask(
        command,
        (e) => {
          if (e.type === "memory_card") ok(e);
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
        beside.length === 0 ? {} : { beside: { files: beside } },
      );
    });
  }

  async pickCardFiles(): Promise<boolean> {
    return (await this.cardMoved({ type: "pick_card_files" })).done;
  }

  async cardAdd(key: string, folder: PhoneFolder | null, files: readonly File[] = []): Promise<readonly string[]> {
    if (folder !== null) onCard([folder.held], "folder");
    const host = this.phoneFiles;
    if (host.changeCard === undefined) {
      const into = folder === null ? {} : { folder: folder.held };
      return (await this.cardMoved({ type: "card_add", key, ...into }, files)).put ?? [];
    }
    const read = await this.readCard(key);
    const given = files.map((f) => ({ name: f.name, time: f.lastModified, file: f }));
    const add = { folder: folder === null ? null : folder.held.path, files: given };
    const changed = await cardSaid(host.changeCard(read.card, { add }));
    await this.cardMoved({ type: "write_card", key, digest: read.digest }, new File([changed.card], "card"));
    return changed.put;
  }

  async cardFolder(key: string, folder: PhoneFolder, name: string): Promise<void> {
    onCard([folder.held], "folder");
    const host = this.phoneFiles;
    if (host.changeCard === undefined) {
      await this.cardMoved({ type: "card_folder", key, folder: folder.held, name });
      return;
    }
    const read = await this.readCard(key);
    const changed = await cardSaid(host.changeCard(read.card, { make: { folder: folder.held.path, name } }));
    await this.cardMoved({ type: "write_card", key, digest: read.digest }, new File([changed.card], "card"));
  }

  async cardDelete(key: string, files: readonly PhoneFile[], folders: readonly PhoneFolder[] = []): Promise<void> {
    const held = files.flatMap((f) => (f.held === undefined ? [] : [f.held]));
    const whole = folders.map((f) => f.held);
    onCard(held, "file");
    onCard(whole, "folder");
    const host = this.phoneFiles;
    if (host.changeCard === undefined) {
      const beside = whole.length === 0 ? {} : { folders: whole };
      await this.cardMoved({ type: "card_delete", key, files: held, ...beside });
      return;
    }
    const gone = held.map((h) => ({ folder: h.folder, name: h.name }));
    const paths = whole.map((h) => h.path);
    const read = await this.readCard(key);
    const changed = await cardSaid(host.changeCard(read.card, { delete: gone, folders: paths }));
    await this.cardMoved({ type: "write_card", key, digest: read.digest }, new File([changed.card], "card"));
  }

  finishWriting(): Promise<boolean> {
    const done = this.race<boolean>((ok) => [
      this.events.on("finished_writing", (e) => {
        ok(e.still);
      }),
      // one that stopped meanwhile writes nothing more
      this.events.on("state", (e) => {
        if (e.state !== "running" && e.state !== "opening") ok(true);
      }),
    ]);
    this.send({ type: "phone", cmd: "finish_writing" });
    return done;
  }

  /** The memory card of the phone `key`, which does not run, as its file, and the digest that puts it back changed
   *  (`write_card`): a browser's page changes its cards in a files worker, as the core's module links no reader of them. */
  private readCard(key: string): Promise<{ card: Blob; digest: string }> {
    return new Promise((ok, fail) => {
      this.ask({ type: "read_card", key }, (e, blob) => {
        if (e.type === "card_read") {
          // never an empty card in place of the file the message came without
          if (blob === null) fail(new Error("Memory card: the core's message came without the card's file"));
          else ok({ card: blob, digest: e.digest });
        } else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  /** A phone's memory card as a raw image (*Save card image…*): the file, or where the desktop's host wrote it. */
  saveCard(key: string, name: string): Promise<DownloadEvent | SavedEvent> {
    return new Promise<DownloadEvent | SavedEvent>((ok, fail) => {
      this.ask({ type: "save_card", key, name }, (e, blob) => {
        if (e.type === "download" && blob !== null) ok({ ...e, blob });
        else if (e.type === "saved") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  pick(what: PickFor, folder?: PhoneFolder): void {
    this.send({ type: "pick", what, ...(folder === undefined ? {} : { folder: folder.held }) });
  }

  dropInto(folder: PhoneFolder | null, card = false): void {
    this.send({ type: "drop_into", ...(folder === null ? {} : { folder: folder.held }), ...(card ? { card } : {}) });
  }

  openFolder(key: string): void {
    this.send({ type: "open_folder", key });
  }

  storage(): Promise<StorageEvent> {
    const p = this.next("storage");
    this.send({ type: "storage" });
    return p;
  }

  removeLeftovers(): Promise<StorageEvent> {
    const p = this.next("storage");
    this.send({ type: "remove_leftovers" });
    return p;
  }

  clearData(): Promise<StorageEvent> {
    return new Promise<StorageEvent>((ok, fail) => {
      this.ask({ type: "clear_data" }, (e) => {
        if (e.type === "storage") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  clearCache(): Promise<StorageEvent> {
    const p = this.next("storage");
    this.send({ type: "clear_cache" });
    return p;
  }

  closeWindow(): void {
    this.send({ type: "close_window" });
  }

  holdClose(hold: boolean): void {
    this.send({ type: "hold_close", hold });
  }

  /** The key of the phone `command` (`make_phone` or `copy_phone`) made (its `made`), or its failure. */
  private made(command: Command): Promise<string> {
    return new Promise((ok, fail) => {
      this.ask(command, (e) => {
        if (e.type === "made") ok(e.key);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  async makePhone(image: string, name: string, options: PhoneOptions, dsp: DspMode): Promise<string> {
    const key = await this.made({ type: "make_phone", image, name, options, dsp });
    // which of its files came with it, kept now, while its flash image is here; not while it starts
    if (this.phoneFiles.adds !== null && this.model?.phones.find((p) => p.key === key)?.files === true) {
      setTimeout(() => {
        this.phoneFiles.prepare(key);
      }, PREPARE_MS);
    }
    return key;
  }

  openFiles(key: string): void {
    this.phoneFiles.open(key);
  }

  refreshFiles(key: string): void {
    this.phoneFiles.refresh(key);
  }

  closeFiles(key: string): void {
    this.phoneFiles.close(key);
  }

  cancelFiles(key: string): void {
    this.phoneFiles.cancel(key);
  }

  fileBytes(key: string, id: string, max?: number): Promise<Blob> {
    return (isReceived(id) ? this.sentFiles : this.phoneFiles).bytes(key, id, max);
  }

  filePicture(key: string, id: string): Promise<Blob> {
    if (isReceived(id)) return this.sentFiles.picture(key, id);
    return this.phoneFiles.picture?.(key, id) ?? Promise.reject(new Error("kind"));
  }

  saveFiles(key: string, ids: readonly string[], personal?: PersonalData): Promise<FilesSaved> {
    return ids.some(isReceived) ? this.sentFiles.save("", ids) : this.phoneFiles.save(key, ids, personal);
  }

  clearReceived(ids: readonly string[]): void {
    this.send({ type: "clear_received", ids: [...ids] });
  }

  headset(cmd: HeadsetCmd): void {
    this.send({ type: "headset", cmd });
  }

  exportFiles(key: string, what: FilesExport): Promise<FilesSaved> {
    return this.phoneFiles.export(key, what);
  }

  /** The phone `key` names (empty: the one started last), as an export's README says it, and its memory card's drive. */
  private aboutPhone(key: string): About {
    const named = key === "" ? this.started : key;
    const card = this.model?.phones.find((p) => p.key === named);
    const drive = card?.card_slot?.drive;
    return {
      key,
      name: card?.name ?? "",
      model: card?.model ?? "",
      firmware: card?.firmware ?? "",
      ...(drive === undefined ? {} : { card_drive: drive }),
    };
  }

  editPhone(key: string, change: { name?: string; dsp?: DspMode }): void {
    this.send({
      type: "edit_phone",
      key,
      name: change.name ?? null,
      dsp: change.dsp ?? null,
    });
  }

  copyPhone(key: string, name: string, snapshot?: string): Promise<string> {
    return this.made({ type: "copy_phone", key, name, ...(snapshot === undefined ? {} : { snapshot }) });
  }

  snapshots(key: string): Promise<SnapshotsEvent> {
    const p = this.next("snapshots");
    this.send({ type: "snapshots", key });
    return p;
  }

  nameSnapshot(key: string, file: string, name: string): void {
    this.send({ type: "name_snapshot", key, file, name });
  }

  removeSnapshot(key: string, file: string): void {
    this.send({ type: "remove_snapshot", key, file });
  }

  firmware(): Promise<Support> {
    const p = this.next("firmware").then((e) => {
      const t: Support = withFamilies({ models: e.models, forms: e.forms }, this.families);
      this.builds.table(t);
      return t;
    });
    this.send({ type: "firmware" });
    return p;
  }

  firmwareFiles(files: Iterable<File | ImportFile> | readonly string[], product?: string): Promise<FirmwareFile[]> {
    return this.builds.files([...files], product);
  }

  firmwareVariants(build: string, paths: readonly string[]): Promise<FirmwareVariantsEvent> {
    return this.builds.variants(build, paths);
  }

  buildImage(build: string, paths: readonly string[], variant?: string): Promise<string> {
    // a core that is gone takes no image: rejected at once, without asking the factory
    if (this.dead !== null) {
      return Promise.reject(new Error(this.dead));
    }
    return this.builds.build(build, paths, variant);
  }

  /** Takes a page build's files into the core's storage with its `import` (./factory/builds.ts). The answers are the
   *  client's own, kept from the page's listeners: the report, or a failure as the first path left out with its words;
   *  a core gone before or meanwhile rejects with its words. */
  private store(paths: string[], files: ArrayBuffer[]): Promise<ImportReport> {
    return new Promise((done, fail) => {
      this.ask(
        { type: "import", purpose: "images", paths },
        (e) => {
          if (e.type === "import_report") done(reportOf(e));
          else if (e.type === "failed" && this.dead !== null) fail(new Error(e.message));
          else if (e.type === "failed") done(noneTakenIn(paths.slice(0, 1), e.message));
          else return false;
          return true;
        },
        { own: true, beside: { files } },
      );
    });
  }

  cancelBuild(build: string): void {
    this.builds.cancel(build);
  }

  letGoFirmware(paths: readonly string[]): void {
    this.builds.letGo(paths);
  }

  devices(): Promise<DevicesEvent> {
    const r = this.next("devices");
    this.send({ type: "devices" });
    return r;
  }

  hostCamera(name: string | null): void {
    this.send({ type: "live_camera", name });
  }

  hostMic(name: string | null): void {
    this.send({ type: "live_mic", name });
  }

  cameraCard(lines: readonly string[]): void {
    this.send({ type: "camera_card", lines: [...lines] });
  }

  cameraSource(scene: "pattern" | "file", path = ""): void {
    this.send({ type: "camera_source", scene, path });
  }

  watchUses(on: boolean): void {
    this.send({ type: "watch_uses", on });
  }

  previewCamera(on: boolean): void {
    this.send({ type: "preview_camera", on });
  }

  keepDsp(dsp: DspMode): void {
    this.send({ type: "dsp", dsp });
  }

  open(
    key: string,
    options: PhoneOptions,
    from: RestartFrom = "kept",
    fast?: boolean,
    left?: PhoneLeft,
  ): Promise<Face> {
    // a core that is gone answers nothing: rejected at once (`race`)
    let face: Face | null = null;
    this.started = key;
    const listed = this.model?.panels.find(([k]) => k === key)?.[1].face ?? null;
    this.held.clear();
    this.starts = listed === null ? null : { face: listed, pose: left?.pose };
    return this.race<Face>((ok, fail) => {
      // its answer: the phone opened (its face), or its refusal: a phone runs already (stop it first), or a refusal
      // before it opened (its image or options: the state's words)
      const asked = { ...(fast === undefined ? {} : { fast }), ...(left === undefined ? {} : { left }) };
      this.ask({ type: "open", key, options, from, dsp: this.dsp, ...asked }, (e) => {
        const why = e.type === "state" ? failure(e.state) : null;
        if (e.type === "opened") face = e.face;
        else if (e.type === "failed") fail(new Error(e.message));
        else if (why !== null) fail(new Error(why));
        else return false;
        this.starts = null;
        return true;
      });
      return [
        // the phone's state after its `opened`: running, or refused (its words)
        this.events.on("state", (e) => {
          const why = failure(e.state);
          if (e.state === "running" && face) ok(face);
          else if (face && why !== null) fail(new Error(why));
        }),
      ];
    });
  }

  remember(key: string, options: PhoneOptions): void {
    this.send({ type: "remember", key, options });
  }

  attachDisplay(canvas: HTMLCanvasElement, options: DisplayOptions = {}): void {
    if (typeof canvas.transferControlToOffscreen !== "function") {
      throw new Error("this browser cannot hand a canvas to a worker (no OffscreenCanvas)");
    }
    const command = this.drawn(options);
    const off = canvas.transferControlToOffscreen();
    this.send(command, { canvas: off }, [off]);
  }

  setDisplay(options: DisplayOptions): void {
    this.send(this.drawn(options));
  }

  /** A display's command with `options` taken over what it was last drawn by; the main display's number, no margin, not
   *  plain and the display's own strength are left out. */
  private drawn(options: DisplayOptions): Extract<Command, { type: "display" }> {
    const { display = 0 } = options;
    const was = this.displays.get(display) ?? { scale: 1, dim: true, margin: 0, plain: false, strength: 100 };
    const now = {
      scale: options.scale ?? was.scale,
      dim: options.dim ?? was.dim,
      margin: options.margin ?? was.margin,
      plain: options.plain ?? was.plain,
      strength: options.strength ?? was.strength,
    };
    this.displays.set(display, now);
    const { margin, plain, strength, ...rest } = now;
    return {
      type: "display",
      ...(display === 0 ? {} : { display }),
      ...rest,
      ...(margin > 0 ? { margin } : {}),
      ...(plain ? { plain } : {}),
      ...(strength === 100 ? {} : { strength }),
    };
  }

  async attachAudio(
    context: AudioContext,
    destination?: AudioNode,
    queueMs = 0,
    motor?: MotorModel,
    floorMs?: number,
    adaptive?: boolean,
  ): Promise<AudioWorkletNode> {
    const { sinkNode } = await import("./audio.ts");
    const memory = canShare() ? soundMemory() : undefined;
    const node = await sinkNode(context, destination, queueMs, motor, floorMs, adaptive, memory);
    this.sink = node;
    // the page's own port goes to the node before the core's, so the sink has it before any core message (./motor.ts)
    this.hearSink(node, context);
    this.send({ type: "audio" }, { port: node.port, ...(memory && { memory }) }, [node.port]);
    // the core's model of the worklet's ring takes the queue too, and a run's key floor
    this.send({ type: "audio_queue", ms: queueMs, floor_ms: floorMs ?? null, adaptive: adaptive ?? null });
    return node;
  }

  onVibraHeard(f: (e: VibraHeard | null) => void): () => void {
    this.hearers.add(f);
    return () => {
      this.hearers.delete(f);
    };
  }

  onVibraAhead(f: (e: VibraAhead | null) => void): () => void {
    this.aheadHearers.add(f);
    return () => {
      this.aheadHearers.delete(f);
    };
  }

  // The sink's heard states, on a port of the page's own given to `node` (./motor.ts), each on the page's clock; an
  // earlier sink is dropped and its state no longer carried. With them, the queued vibra-on count: up when the core
  // sends one (the queued sound holds it), down when its sample reaches the output.
  private hearSink(node: AudioWorkletNode, context: AudioContext): void {
    this.heardPort?.close();
    this.hearNone();
    const channel = new MessageChannel();
    node.port.postMessage({ type: PAGE_PORT }, [channel.port2]);
    channel.port1.onmessage = (ev: MessageEvent) => {
      const said: unknown = ev.data;
      const ahead = aheadOf(said);
      if (ahead !== null) {
        const now = performance.now();
        const e: VibraAhead = { ons: ahead.ons, at: ahead.ons > this.ons ? now : heardAt(ahead.t, context, now) };
        this.ons = ahead.ons;
        for (const f of this.aheadHearers) f(e);
        return;
      }
      if (!Array.isArray(said)) return;
      const state = vibraOfCode(said[0]);
      const t: unknown = said[1];
      if (state === undefined || typeof t !== "number") return;
      if (state === null) {
        this.hearNone();
        return;
      }
      this.carried = true;
      const e: VibraHeard = { on: state, at: heardAt(t, context, performance.now()) };
      for (const f of this.hearers) f(e);
    };
    this.heardPort = channel.port1;
  }

  // The vibra no longer carried by the sound: reported once to listeners, and the queued count with it.
  private hearNone(): void {
    if (this.carried) {
      this.carried = false;
      for (const f of this.hearers) f(null);
    }
    if (this.ons !== 0) {
      this.ons = 0;
      for (const f of this.aheadHearers) f(null);
    }
  }

  setAudioQueue(ms: number, floorMs?: number, adaptive?: boolean): void {
    const sink = this.sink;
    if (sink) {
      void import("./audio.ts").then(({ setSinkQueue }) => {
        setSinkQueue(sink, ms, floorMs, adaptive);
      });
    }
    // a host that plays the sound itself keeps it (`host_audio`); the web core gives it to its model of the ring
    this.send({ type: "audio_queue", ms, floor_ms: floorMs ?? null, adaptive: adaptive ?? null });
  }

  async attachCamera(source: MediaStream | CameraSource, options: LiveOptions = {}): Promise<LiveSource> {
    if (this.dead !== null) {
      throw new Error(this.dead);
    }
    const s = isStream(source) ? await streamCamera(source, options.name) : { source, track: undefined };
    const link: CameraLink = new CameraLink(
      s.source,
      options,
      (f) => this.send({ type: "camera_frame", width: f.width, height: f.height }, { pixels: f.pixels }, [f.pixels]),
      () => {
        if (this.camera === link) {
          this.camera = null;
          this.send({ type: "live_camera", name: null });
        }
      },
    );
    // one camera at a time: the previous one ends without telling the core (the new name replaces it)
    this.camera?.finish("a newer camera was attached", false);
    this.camera = link;
    endsWith(link, s.track, "camera");
    this.send({ type: "live_camera", name: link.name });
    return link;
  }

  async attachMic(source: MediaStream | MicSource, options: MicOptions = {}): Promise<LiveSource> {
    if (this.dead !== null) {
      throw new Error(this.dead);
    }
    const s = isStream(source)
      ? await (await import("./mic.ts")).streamMic(source, options.context, options.name)
      : { source, track: undefined };
    const link: MicLink = new MicLink(s.source, options, () => {
      if (this.mic === link) {
        this.mic = null;
        this.send({ type: "live_mic", name: null });
      }
    });
    this.mic?.finish("a newer microphone was attached", false);
    this.mic = link;
    endsWith(link, s.track, "microphone");
    // the port goes to the core: the sound never crosses the page
    const port = s.source.port;
    this.send({ type: "live_mic", name: link.name }, { port }, [port]);
    return link;
  }

  /** The phone that a key pressed now is for, with the position it is in: the one that starts, else the running one. */
  private shown(): { face: Face; pose: number | undefined } | null {
    if (this.dead !== null) return null;
    return this.starts ?? (this.face === null ? null : { face: this.face, pose: this.status?.pose });
  }

  private phoneShows(): boolean {
    return this.face !== null && this.dead === null;
  }

  keyboard(key: KeyInput): KeyVerdict {
    const at = this.shown();
    const v = verdict(
      this.keys,
      this.held,
      key.code,
      key.down,
      key.repeat ?? false,
      at === null ? null : reachedOn(at.face, at.pose),
      key.textFocus ?? false,
      at === null ? null : keyboardOn(at.face, at.pose),
      key.typed,
    );
    for (const c of v.send) {
      this.send({ type: "phone", ...c });
    }
    if (v.shortcut !== null) {
      this.events.emit("shortcut", {
        type: "shortcut",
        name: v.shortcut as ShortcutName,
      });
    }
    return v;
  }

  attachKeyboard(target: EventTarget, options: KeyboardOptions = {}): () => void {
    return attachKeys(this, target, options);
  }

  focusLost(): void {
    this.held.clear();
    if (this.shown() !== null) {
      this.send({ type: "phone", cmd: "focus_lost" });
    }
  }

  pressKey(key: number | string, down: boolean): void {
    const index = typeof key === "number" ? key : (this.shown()?.face.names.indexOf(key) ?? -1);
    if (down) {
      if (index >= 0) {
        this.send({ type: "phone", cmd: "press", key: index, down: true });
      }
    } else {
      this.send({
        type: "phone",
        cmd: "press",
        key: index >= 0 ? index : null,
        down: false,
      });
    }
  }

  command(c: PhoneCommand): void {
    // the requested pace is the page's from now (./pace.ts): `status` shows it at once, and no status in flight undoes
    // it
    if (this.phoneShows() && this.pace.ask(c) && this.status !== null) {
      this.status = this.pace.over(this.status);
    }
    this.send({ type: "phone", ...c });
  }

  runShortcut(name: ShortcutName): boolean {
    return runShortcut(this, name);
  }

  writeKeymap(text: string): Promise<KeyBindings> {
    const k = this.next("keys");
    this.send({ type: "write_config", name: "keymap.ini", text });
    return k;
  }

  checkKeymap(text: string): Promise<KeyBindings> {
    return new Promise((ok, fail) => {
      this.ask({ type: "check_keymap", text }, (e) => {
        if (e.type === "keymap_checked") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  keymapText(): string | null {
    return this.text;
  }

  probe(request: ProbeRequest, image: Blob | ArrayBuffer | Uint8Array, more: ProbeFiles = {}): Promise<ProbeAnswer> {
    const files: (Blob | ArrayBuffer)[] = [fileOf(image)];
    if (request.snapshot != null) {
      if (!more.snapshot) {
        return Promise.reject(new Error("the request names a snapshot: give its bytes"));
      }
      files.push(fileOf(more.snapshot));
    }
    if (request.camera != null && more.scene) {
      files.push(fileOf(more.scene));
    }
    const media = request.media ?? [];
    if ((more.media ?? []).length !== media.length) {
      return Promise.reject(new Error("the request names the die's other media: give each one's bytes"));
    }
    for (const m of more.media ?? []) {
      files.push(fileOf(m));
    }
    if (request.store != null) {
      if (!more.store) {
        return Promise.reject(new Error("the request names a translators' store: give its bytes"));
      }
      files.push(fileOf(more.store));
    }
    return new Promise((ok, fail) => {
      this.ask(
        { type: "probe", request, sliced: true },
        (e, blob) => {
          // the store kept travels beside the answer
          if (e.type === "probe") ok(blob === null ? e : { ...e, kept_store: blob });
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
        { beside: { files } },
      );
    });
  }

  hash(path: string): Promise<HashResult> {
    const r = this.next("hash", (e) => e.path === path);
    this.send({ type: "hash", path });
    return r;
  }

  skinFile(id: string, file: string, draft = false): Promise<Blob> {
    const r = this.race<Blob>((ok, fail) => [
      this.events.on("skin_file", (e) => {
        if (e.id !== id || e.file !== file) return;
        if (e.blob === null) fail(new Error(e.error ?? `Skin ${id}'s ${file}: no file`));
        else if (e.error != null) fail(new Error(e.error));
        else ok(e.blob);
      }),
      // its message came without the picture: refused, never an empty picture
      this.onRefused((x) => {
        if ("skin" in x && x.skin === id && x.file === file) fail(new Error(x.why));
      }),
    ]);
    this.send(draft ? { type: "skin_file", id, file, draft } : { type: "skin_file", id, file });
    return r;
  }

  skinList(): void {
    this.send({ type: "skin_list" });
  }

  skinExport(id: string, more: Pick<SkinDuplicateMore, "files"> = {}): void {
    const files = more.files ?? [];
    if (files.length === 0) {
      this.send({ type: "skin_export", package: id });
      return;
    }
    this.send(
      { type: "skin_export", package: id, paths: files.map((f) => f.name) },
      { files: files.map((f) => f.file) },
    );
  }

  skinDuplicate(from: string, id: string, title: string, more: SkinDuplicateMore = {}): Promise<SkinSaved> {
    const r = this.next("skin_saved", (e) => e.package === id);
    const files = more.files ?? [];
    this.send(
      { type: "skin_duplicate", from, id, title, paths: files.map((f) => f.name), replace: more.replace ?? false },
      files.length > 0 ? { files: files.map((f) => f.file) } : {},
    );
    return r;
  }

  skinRename(id: string, title: string): Promise<SkinSaved> {
    const r = this.next("skin_saved", (e) => e.package === id);
    this.send({ type: "skin_rename", package: id, title });
    return r;
  }

  skinDiscardDraft(id: string): void {
    this.send({ type: "skin_draft", op: "discard", id });
  }

  /** `files` (a file-bringing command's bytes, already read) once every such command asked before has gone. */
  private inTurn<T>(files: Promise<T>): Promise<T> {
    const turn = this.bringing.then(() => files);
    this.bringing = turn.catch(() => undefined);
    return turn;
  }

  async skinKeepDraft(id: string, draft: SkinDraftKeep): Promise<SkinDraftKept> {
    const brought = await this.inTurn(broughtOf(draft));
    return new Promise((ok, fail) => {
      this.ask(
        {
          type: "skin_draft",
          op: "keep",
          id,
          package: draft.package,
          manifest: draft.manifest,
          ...(draft.editor === undefined ? {} : { editor: draft.editor }),
          ...brought,
        },
        (e) => {
          if (e.type === "skin_draft_kept") ok(e);
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
      );
    });
  }

  skinReadDraft(id: string): Promise<SkinDraftRead> {
    return new Promise((ok, fail) => {
      this.ask({ type: "skin_draft", op: "read", id }, (e) => {
        if (e.type === "skin_draft_read") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  skinOpen(id: string): Promise<SkinDoc> {
    return new Promise((ok, fail) => {
      this.ask({ type: "skin_open", package: id }, (e) => {
        if (e.type === "skin_doc") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  async skinSave(id: string, manifest: string, more: SkinSaveFiles = {}): Promise<SkinSaved> {
    const brought = await this.inTurn(broughtOf(more));
    return new Promise((ok, fail) => {
      this.ask({ type: "skin_save", package: id, manifest, ...brought }, (e) => {
        if (e.type === "skin_saved") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  async skinSaveCopy(from: string, manifest: string, more: SkinSaveCopyMore = {}): Promise<SkinSaved> {
    const files = more.builtIn ?? [];
    const brought = await this.inTurn(broughtOf(more));
    return new Promise((ok, fail) => {
      this.ask(
        {
          type: "skin_save_copy",
          from,
          manifest,
          paths: files.map((f) => f.name),
          replace: more.replace ?? false,
          ...brought,
        },
        (e) => {
          if (e.type === "skin_saved") ok(e);
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
        files.length > 0 ? { beside: { files: files.map((f) => f.file) } } : {},
      );
    });
  }

  async skinNew(manifest: string, files: { name: string; file: Blob }[] = []): Promise<SkinSaved> {
    const brought = await this.inTurn(broughtOf({ files }));
    return new Promise((ok, fail) => {
      this.ask(
        { type: "skin_new", manifest, ...(brought.files === undefined ? {} : { files: brought.files }) },
        (e) => {
          if (e.type === "skin_saved") ok(e);
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
      );
    });
  }

  skinCheck(manifest: string, board?: string): Promise<SkinChecked> {
    return new Promise((ok, fail) => {
      this.ask(
        board === undefined ? { type: "skin_check", manifest } : { type: "skin_check", manifest, board },
        (e) => {
          if (e.type === "skin_checked") ok(e);
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
      );
    });
  }

  skinImportSvg(
    manifest: string,
    view: string,
    svg: string,
    size: [number, number],
    board?: string,
  ): Promise<SkinSvgImported> {
    return new Promise((ok, fail) => {
      this.ask(
        board === undefined
          ? { type: "skin_import_svg", manifest, view, svg, size }
          : { type: "skin_import_svg", manifest, view, svg, size, board },
        (e) => {
          if (e.type === "skin_svg_imported") ok(e);
          else if (e.type === "failed") fail(new Error(e.message));
          else return false;
          return true;
        },
      );
    });
  }

  skinExportSvg(manifest: string, view: string, size: [number, number]): Promise<SkinSvgExported> {
    return new Promise((ok, fail) => {
      this.ask({ type: "skin_export_svg", manifest, view, size }, (e) => {
        if (e.type === "skin_svg_exported") ok(e);
        else if (e.type === "failed") fail(new Error(e.message));
        else return false;
        return true;
      });
    });
  }

  catalog(server?: string): Promise<ImageOffer> {
    // a host that keeps the registries itself (`image_server`) is asked for its own with an empty one
    const own = this.capabilities.includes("image_server");
    const s = server ?? this.images ?? (own ? "" : defaultImages());
    if (s === null || (s === "" && !own)) {
      return Promise.reject(new Error("no registry: name one (none is built in)"));
    }
    // the answer for this registry (another call's may still be coming); the host's own is whatever it names
    const r = this.next("catalog", (e) => e.server === s || s === "");
    // the `images` registry is asked with its credentials (the site's cookies: an environment's own, behind its gate);
    // any other with the browser's default
    const credentials = s === this.images ? this.imagesCredentials : null;
    // the lays of the families the page offers: their images are listed too
    const lays = laysOf(this.families);
    this.send(
      { type: "catalog", server: s },
      { ...(credentials === null ? {} : { credentials }), ...(lays.length === 0 ? {} : { lays }) },
    );
    return r;
  }

  imageSource(settings: ImagesSettings): Promise<ImageOffer> {
    if (!this.capabilities.includes("image_server")) {
      return Promise.reject(new Error("this host keeps no registries of its own"));
    }
    const r = this.next("catalog", () => true);
    this.send({
      type: "catalog",
      server: settings.server ?? "",
      ...(settings.enabled === undefined ? {} : { enabled: settings.enabled }),
      ...(settings.banner === undefined ? {} : { banner: settings.banner }),
      ...(settings.change === undefined ? {} : { change: settings.change }),
    });
    return r;
  }

  fetchImage(id: string, options: FetchImageOptions = {}): Promise<string> {
    const p = this.race<string>((ok, fail) => [
      this.events.on("image", (e) => {
        const end = e.id === id ? imageEnd(e) : null;
        if (end === null) return;
        if ("key" in end) ok(end.key);
        else fail(end.error);
      }),
    ]);
    this.send({ type: "fetch_image", id, replace: options.replace ?? false });
    return p;
  }

  cancelImage(id: string): void {
    this.send({ type: "cancel_image", id });
  }

  install(files: FileList | Iterable<InstallFile>, folder?: PhoneFolder): void {
    const names: string[] = [];
    const beside: (Blob | ArrayBuffer)[] = [];
    for (const f of Array.from(files as Iterable<InstallFile>)) {
      names.push(f.name);
      beside.push(f instanceof Blob ? f : fileOf(f.bytes));
    }
    if (names.length > 0) {
      const into = folder === undefined ? {} : { folder: folder.held };
      this.send({ type: "install", names, ...into }, { files: beside });
    }
  }

  queue(cmd: QueueCmd): void {
    this.send({ type: "content", cmd });
  }

  readPersonal(lists: readonly PersonalList[]): Promise<PersonalData> {
    const left = new Set(lists);
    const data = noPersonal();
    if (left.size === 0) {
      return Promise.resolve(data);
    }
    const read = this.race<PersonalData>((ok, fail) => [
      this.events.on("personal_found", (e) => {
        if (!left.delete(e.list)) return;
        data.found = { ...data.found, [e.list]: e.found[e.list] };
        if (e.no_sim !== undefined) data.no_sim = e.no_sim;
        data.lost += e.lost;
        if (left.size === 0) ok(data);
      }),
      this.events.on("personal", (e) => {
        for (const r of e.rows) {
          if (!left.has(r.list)) continue;
          if (r.state === "failed") fail(new Error(r.why ?? "It could not be read."));
          else if (r.state === "stopped") fail(abortError("stopped"));
        }
      }),
      this.events.on("state", (e) => {
        if (e.state !== "running") fail(new Error("The phone was stopped."));
      }),
    ]);
    this.send({ type: "read_personal", lists: [...lists] });
    return read;
  }

  stopPersonal(): void {
    this.send({ type: "stop_personal" });
  }

  deleteFiles(files: readonly (PhoneFile | PhoneApp)[], folders: readonly PhoneFolder[] = []): Promise<FilesDeleted> {
    const held = files.flatMap((f) => (f.held === undefined ? [] : [f.held]));
    if (held.length + folders.length === 0) {
      return Promise.resolve({ files: 0 });
    }
    const done = this.race<FilesDeleted>((ok) => [
      this.events.on("files_deleted", ({ type: _, ...d }) => {
        ok(d);
      }),
      this.events.on("state", (e) => {
        if (e.state !== "running") ok({ files: 0, error: "The phone was stopped." });
      }),
    ]);
    const inside = folders.length === 0 ? {} : { folders: folders.map((f) => f.held) };
    this.send({ type: "delete_files", files: held, ...inside });
    return done;
  }

  makeFolder(into: PhoneFolder, name: string): Promise<FolderMade> {
    const done = this.race<FolderMade>((ok) => [
      this.events.on("folder_made", ({ type: _, ...m }) => {
        ok(m);
      }),
      this.events.on("state", (e) => {
        if (e.state !== "running") ok({ error: "The phone was stopped." });
      }),
    ]);
    this.send({ type: "make_folder", folder: into.held, name });
    return done;
  }

  stopDelete(): void {
    this.send({ type: "stop_delete" });
  }

  synchronise({ restart = false, air = false, over }: { restart?: boolean; air?: boolean; over?: Via } = {}): void {
    this.send({
      type: "synchronise",
      ...(restart ? { restart } : {}),
      ...(air ? { air } : {}),
      ...(over === undefined ? {} : { over }),
    });
  }

  stopSynchronise(): void {
    this.send({ type: "stop_synchronise" });
  }

  persist(): Promise<boolean | null> {
    return persistStorage();
  }

  persisted(): Promise<boolean | null> {
    return persistedStorage();
  }

  on<K extends CoreEventName>(type: K, cb: (e: CoreEvents[K]) => void): () => void {
    return this.events.on(type, cb);
  }

  close(): void {
    this.starts = null;
    this.send({ type: "phone", cmd: "close" });
  }

  dispose(): void {
    this.unwatch();
    this.heardPort?.close();
    this.heardPort = null;
    this.hearNone();
    this.hearers.clear();
    this.aheadHearers.clear();
    this.die("the core was ended");
    this.port.onmessage = null;
    this.worker?.terminate();
    (this.port as { close?: () => void }).close?.();
    this.events.clear();
  }
}

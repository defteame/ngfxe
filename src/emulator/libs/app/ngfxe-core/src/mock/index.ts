// SPDX-License-Identifier: MPL-2.0
// The mock core (`@ngfxe/core/mock`, its own module, so the package's index and a product's page do not carry it):
// `NgfxeCore` with no wasm and no worker, a fake phone in the page, so the app and its unit tests run without the core.
// It keeps the protocol's shapes and order: `ready`, the key map, a library of two rows (one runs, one cannot),
// `opened` then `state: running`, a status four times a second, notices, logs and downloads; and a pre-built images
// offer of three rows (one in storage, one to fetch, one another machine made) whose downloads come down in four steps,
// then list their image in the library as the core does. Its screen is a test pattern drawn as the core draws the LCD
// (./screen.ts: 128 × 128, an integer scale, dimmed by the backlight), and its keys echo: the last key the phone got is
// written on the screen, logged, and held in `status.keys_down`. The key map is the web's built-in one (a map written
// is kept as text and changes nothing). A live camera attached shows on the screen at four frames a second, and a live
// microphone's sound is taken and dropped; the status names both, as the core's does.

import type {
  CameraSource,
  CoreEvents,
  CoreEventName,
  CoreOptions,
  DeadEvent,
  DevicesEvent,
  DisplayOptions,
  DownloadEvent,
  FirmwareVariantsEvent,
  FetchImageOptions,
  HashResult,
  ImportFile,
  ImportResult,
  InstallFile,
  KeyboardOptions,
  KeyInput,
  LiveOptions,
  LiveSource,
  MicOptions,
  MicSource,
  MotorModel,
  NgfxeCore,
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
} from "../api.ts";
import { failure, imageEnd } from "../answers.ts";
import { streamCamera } from "../camera.ts";
import { Emitter } from "../events.ts";
import { importFiles } from "../files.ts";
import { CameraLink, MicLink, endsWith, isStream } from "../live.ts";
import { pcmMessage } from "../pcm.ts";
import { MAX_SCALE, PROTOCOL, WEB_CAPABILITIES, WEB_DEFAULT_KEYS } from "../generated/protocol.ts";
import type { Skin5Package } from "../generated/skin-5.ts";
import firmwareTable from "../generated/firmware.json" with { type: "json" };
import type {
  Capability,
  ImageOffer,
  ImageOfferRow,
  ContentView,
  Event,
  Face,
  FilesDeleted,
  FolderMade,
  FilesSaved,
  FirmwareFile,
  ImageCard,
  ImageTransfer,
  PhoneCard,
  Support,
  ImportFor,
  ItemView,
  KeyBindings,
  KeyVerdict,
  Model,
  PersonalData,
  PhoneCommand,
  PhoneOptions,
  PhoneState,
  PhoneStatus,
  PickFor,
  ProbeRequest,
  ProbeResult,
  QueueCmd,
  RestartFrom,
  ShortcutName,
  SkinChecked,
  SkinPackage,
  SkinSvgExported,
  SkinSvgImported,
  DspMode,
} from "../generated/protocol.ts";
import { Held, attachKeys, onMac, reachedOn, runShortcut, targetOf, verdict } from "../keys.ts";
import { persistStorage, persistedStorage } from "../storage.ts";
import { keyboardOn } from "../typing.ts";
import { dimFactor } from "../display.ts";
import type { TransportStats } from "@ngfxe/host-web/transport";
import { notJson } from "@ngfxe/host-web/text";
import {
  DEMO_SKIN_PACKAGE,
  IDLE,
  MOCK_BEHAVIOUR,
  MOCK_ENTRY,
  MOCK_FACE,
  MOCK_IMAGES,
  MOCK_KEYS,
  MOCK_OPTIONS,
  type MockEntry,
  type MockPhone,
  attachedOf,
  mockRow,
  panelOf,
} from "./fixtures.ts";
import { MOCK_LCD, type Picture, bmp, mockLcd, render } from "./screen.ts";

// the mock's public fixtures and its screenshot's encoder
export { MOCK_BEHAVIOUR, MOCK_FACE, MOCK_IMAGES, MOCK_KEYS } from "./fixtures.ts";
export { bmp } from "./screen.ts";

/** The mock core (module head). */
export class MockCore implements NgfxeCore {
  face: Face | null = null;
  status: PhoneStatus | null = null;
  state: PhoneState | null = null;
  keys: KeyBindings;
  model: Model | null = null;
  /** The DSP asked for: the mock's fake phone is the same with either. */
  readonly dsp: DspMode;
  /** The web's host's (the mock stands in for the web core). */
  readonly capabilities: readonly Capability[] = [...WEB_CAPABILITIES];

  private readonly events = new Emitter<CoreEvents>();
  private readonly held = new Held();
  /** How many pointers hold each drawn key: a key is released when the last of them is (the core's rule). */
  private readonly pointers = new Map<number, number>();
  private readonly readyP: Promise<Ready>;
  private readonly entries: MockEntry[];
  private readonly options = new Map<string, PhoneOptions>();
  private text: string | null = null;
  private timer: ReturnType<typeof setInterval> | null = null;
  private echo = "";
  private frame = 0;
  private started = 0;
  private dead = false;
  private canvas: HTMLCanvasElement | null = null;
  private display: Required<Omit<DisplayOptions, "display">> = {
    scale: 1,
    dim: true,
    margin: 0,
    plain: false,
    strength: 100,
  };
  private picture: Picture | null = null;
  private audio: AudioWorkletNode | null = null;
  private pcmFirst = 0;
  private camera: CameraLink | null = null;
  private cameraFrame: {
    width: number;
    height: number;
    rgba: Uint8Array;
  } | null = null;
  private mic: MicLink | null = null;
  private readonly rows: ImageOfferRow[] = [
    mockRow(MOCK_IMAGES.here, "V 0.10 (01-01-26)", true, true),
    mockRow(MOCK_IMAGES.fetch, "V 0.20 (01-02-26)", false, true),
    mockRow(MOCK_IMAGES.other, "V 0.05 (01-12-25)", false, false),
  ];
  private server = "";
  private readonly fetching = new Map<string, { cancel: boolean; done: Promise<string> }>();
  /** The phones made, by key: the mock's memory. */
  private readonly phones = new Map<string, MockPhone>();
  /** The running phone's key. */
  private running: string | null = null;

  constructor(options: CoreOptions = {}) {
    this.keys = { ...WEB_DEFAULT_KEYS, macos: options.macos ?? onMac() };
    this.dsp = options.dsp ?? "hle";
    this.entries = [
      { ...MOCK_ENTRY },
      {
        key: MOCK_KEYS.broken,
        name: "not-an-image.bin",
        firmware: "?",
        machine: "not a flash image this machine runs (the mock's refusal)",
        state: "-",
        ok: false,
        kind: "recent",
      },
    ];
    // the core answers `hello` after the page's first task, as a worker does
    this.readyP = new Promise<Ready>((ok) => {
      setTimeout(() => {
        // the web core's stand-in: what the web's host can do, as the web core announces it
        const ready: Ready = {
          type: "ready",
          protocol: PROTOCOL,
          version: "mock",
          storage: "memory (the mock)",
          host: "the mock, in the page",
          capabilities: [...WEB_CAPABILITIES],
          // the internet through this computer is a relay's, which the mock has not
          unavailable: [
            {
              capability: "internet",
              reason: "The mock core has no internet: it runs no phone",
            },
          ],
        };
        this.emit(ready);
        this.text = "[keys]\n; the mock reads no key map: the web's built-in bindings serve\n";
        this.emit({ type: "config", name: "keymap.ini", text: this.text });
        this.emit({ type: "keys", ...this.keys });
        this.publishModel();
        ok(ready);
      }, 0);
    });
  }

  private emit(e: Event): void {
    if (this.dead) {
      return;
    }
    this.events.emit(e.type, e as never);
  }

  private publishModel(): void {
    const m: Model = {
      panels: this.entries.map((e) => [
        e.key,
        panelOf(e, e.ok ? MOCK_FACE : null, e.ok ? null : "not a flash image this machine runs"),
      ]),
      options: this.entries.map((e) => [e.key, this.options.get(e.key) ?? MOCK_OPTIONS]),
      defaults: MOCK_OPTIONS,
      sources: "The mock's memory: nothing is kept (@ngfxe/core's mock)",
      busy: false,
      machine_behaviour: MOCK_BEHAVIOUR,
      kept_behaviours: [],
      phones: [...this.phones.entries()].map(([key, p]) => this.phoneCard(key, p)),
      images: this.entries.map((e) => this.imageCard(e)),
      used: 0,
    };
    for (const [key, p] of this.phones) {
      m.panels.push([
        key,
        {
          ...panelOf(this.entries[0] ?? MOCK_ENTRY, MOCK_FACE, null),
          kept: p.memory,
        },
      ]);
      m.options.push([key, p.options]);
    }
    this.model = m;
    this.emit({ type: "library", ...m });
  }

  private phoneCard(key: string, p: MockPhone): PhoneCard {
    return {
      key,
      name: p.name,
      model: "Mock Phone (MOCK-1)",
      product: "MOCK-1",
      revision: "",
      board: "mock",
      firmware: "V 0.10",
      image: this.entries.some((e) => e.key === p.image) ? p.image : null,
      made: p.made,
      started: p.started,
      snapshots: p.snapshots.length,
      lle: p.lle,
      memory: p.memory,
      why: null,
    };
  }

  private imageCard(e: MockEntry): ImageCard {
    return {
      key: e.key,
      model: e.ok ? "Mock Phone (MOCK-1)" : "?",
      product: e.ok ? "MOCK-1" : "",
      board: e.ok ? "mock" : "",
      revision: "",
      firmware: e.ok ? "V 0.10" : "?",
      source: e.kind === "cache" ? "cache" : "file",
      size: 16 << 20,
      sha256: "0".repeat(64),
      build: "",
      used_by: [...this.phones.entries()].filter(([, p]) => p.image === e.key).map(([k]) => k),
      whole: true,
      why: e.ok ? null : "not a flash image this machine runs",
    };
  }

  private snapshotsOf(key: string): SnapshotsEvent {
    return {
      type: "snapshots",
      key,
      list: [...(this.phones.get(key)?.snapshots ?? [])].reverse(),
    };
  }

  async makePhone(image: string, name: string, options: PhoneOptions, dsp: DspMode): Promise<string> {
    await this.readyP;
    const e = this.entries.find((x) => x.key === image);
    if (!e?.ok) {
      const text = `${image} is not a flash image this machine runs`;
      this.notice(text, true);
      throw new Error(text);
    }
    const names = [...this.phones.values()].map((p) => p.name.toLowerCase());
    const base = name.trim() === "" ? "Mock Phone (MOCK-1) V 0.10" : name.trim();
    let unique = base;
    for (let n = 2; names.includes(unique.toLowerCase()); n++) unique = `${base} ${n}`;
    const key = `phone:mock-${this.phones.size + 1}`;
    this.phones.set(key, {
      name: unique,
      image,
      options,
      lle: dsp === "lle",
      made: Math.floor(Date.now() / 1000),
      started: 0,
      memory: false,
      snapshots: [],
    });
    this.publishModel();
    this.emit({ type: "made", key });
    return key;
  }

  editPhone(key: string, change: { name?: string; dsp?: DspMode }): void {
    const p = this.phones.get(key);
    if (!p) return;
    if (change.name !== undefined && change.name.trim() !== "") p.name = change.name.trim();
    if (change.dsp !== undefined) p.lle = change.dsp === "lle";
    this.publishModel();
  }

  async copyPhone(key: string, name: string, snapshot?: string): Promise<string> {
    await this.readyP;
    const p = this.phones.get(key);
    if (!p) {
      const text = `${key} is not a phone`;
      this.notice(text, true);
      throw new Error(text);
    }
    const copy = `phone:mock-${this.phones.size + 1}`;
    this.phones.set(copy, {
      ...p,
      name: name.trim() || `Copy of ${p.name}`,
      snapshots: snapshot === undefined ? [...p.snapshots] : [],
      started: 0,
    });
    this.publishModel();
    this.emit({ type: "made", key: copy });
    return copy;
  }

  async snapshots(key: string): Promise<SnapshotsEvent> {
    await this.readyP;
    const e = this.snapshotsOf(key === "" ? (this.running ?? "") : key);
    this.emit(e);
    return e;
  }

  nameSnapshot(key: string, file: string, name: string): void {
    const k = key === "" ? (this.running ?? "") : key;
    const s = this.phones.get(k)?.snapshots.find((x) => x.file === file);
    if (s) s.name = name.trim();
    this.emit(this.snapshotsOf(k));
  }

  removeSnapshot(key: string, file: string): void {
    const k = key === "" ? (this.running ?? "") : key;
    const p = this.phones.get(k);
    if (p) p.snapshots = p.snapshots.filter((x) => x.file !== file);
    this.emit(this.snapshotsOf(k));
    this.publishModel();
  }

  async firmware(): Promise<Support> {
    await this.readyP;
    // the mock's own model first (its offer's and its images'), then the table this ngfxe runs
    const t: Support = {
      models: [
        {
          product: "MOCK-1",
          model: "Mock phone",
          skin: "",
          revisions: [
            {
              board: "mock",
              name: "mock",
              title: "Mock phone (MOCK-1)",
              runs: true,
              why: null,
            },
          ],
          builds: [],
        },
        ...(firmwareTable as Support).models,
      ],
      forms: (firmwareTable as Support).forms,
    };
    this.emit({ type: "firmware", ...t });
    return t;
  }

  firmwareFiles(): Promise<FirmwareFile[]> {
    return Promise.reject(new Error("the mock builds no flash image"));
  }

  firmwareVariants(build: string): Promise<FirmwareVariantsEvent> {
    return Promise.resolve({ type: "firmware_variants", build, entries: [], why: "the mock builds no flash image" });
  }

  buildImage(): Promise<string> {
    return Promise.reject(new Error("the mock builds no flash image"));
  }

  /** The mock's phones have no flash, so no files of their own: it announces no `phone_files`. */
  openFiles(key: string): void {
    const why = "the mock's phones have no files";
    this.emit({ type: "files", key, state: "failed", source: "kept", prebuilt: false, files: [], error: why });
  }

  refreshFiles(key: string): void {
    this.openFiles(key);
  }

  closeFiles(): void {
    // nothing is open
  }

  cancelFiles(): void {
    // nothing is saved
  }

  fileBytes(): Promise<Blob> {
    return Promise.reject(new Error("the mock's phones have no files"));
  }

  filePicture(): Promise<Blob> {
    return Promise.reject(new Error("the mock's phones have no files"));
  }

  saveFiles(): Promise<FilesSaved> {
    return Promise.reject(new Error("the mock's phones have no files"));
  }

  clearReceived(): void {
    // the mock's phones send nothing
  }

  headset(): void {
    // the mock's phones have no Bluetooth
  }

  exportFiles(): Promise<FilesSaved> {
    return Promise.reject(new Error("the mock's phones have no files"));
  }

  readPersonal(): Promise<PersonalData> {
    return Promise.reject(new Error("the mock's phones hold no personal data"));
  }

  stopPersonal(): void {
    // nothing is read
  }

  deleteFiles(): Promise<FilesDeleted> {
    return Promise.resolve({ files: 0, error: "the mock's phones have no files" });
  }

  makeFolder(): Promise<FolderMade> {
    return Promise.resolve({ error: "the mock's phones have no files" });
  }

  stopDelete(): void {
    // nothing is deleted
  }

  synchronise(): void {
    this.emit({ type: "pc_sync", stage: "failed", why: "the mock's phones have no contacts" });
  }

  stopSynchronise(): void {
    // nothing is synchronised
  }

  cancelBuild(): void {
    // nothing is built
  }

  letGoFirmware(): void {
    // nothing is copied
  }

  private notice(text: string, error = false): void {
    this.emit({ type: "notice", text, error });
  }

  private log(line: string): void {
    this.emit({ type: "log", lines: [line] });
  }

  private publishStatus(): void {
    if (!this.status) {
      return;
    }
    if (!this.status.paused) {
      const ms = this.status.fast ? 1000 : 250;
      this.status = {
        ...this.status,
        guest_ms: this.status.guest_ms + ms,
        steps: this.status.steps + ms * 104_000,
      };
    }
    this.emit({ type: "status", ...this.status });
  }

  /** The screen drawn again: into the attached canvas, and kept for `picture()`. */
  private draw(): void {
    const s = this.status;
    const rgb = mockLcd({
      powered: s?.powered ?? false,
      light: s?.display_light ?? 0,
      text: this.echo,
      frame: this.frame,
      camera: this.cameraFrame,
    });
    const dim = this.display.dim ? dimFactor(s?.powered ?? false, s?.display_light ?? 0) : 100;
    const p = render(rgb, MOCK_LCD.width, MOCK_LCD.height, this.display.scale, dim);
    const grown = this.picture?.width !== p.width || this.picture.height !== p.height;
    this.picture = p;
    const c = this.canvas;
    if (c) {
      if (c.width !== p.width || c.height !== p.height) {
        c.width = p.width;
        c.height = p.height;
      }
      const ctx = c.getContext("2d");
      if (ctx && typeof ImageData !== "undefined") {
        ctx.putImageData(new ImageData(p.rgba, p.width, p.height), 0, 0);
      }
    }
    if (grown) {
      this.emit({
        type: "display",
        display: 0,
        width: p.width,
        height: p.height,
        scale: this.display.scale,
      });
    }
  }

  /** The mock's screen as the canvas holds it now (tests, and an app that wants a still). */
  screen(): Picture | null {
    return this.picture;
  }

  ready(): Promise<Ready> {
    return this.readyP;
  }

  /** The mock counts nothing of a way to a core (it is the core). */
  transportStats(): TransportStats | null {
    return null;
  }

  async library(): Promise<Model> {
    await this.readyP;
    return this.model ?? Promise.reject(new Error("no library"));
  }

  async refresh(): Promise<Model> {
    await this.readyP;
    this.publishModel();
    return this.model ?? Promise.reject(new Error("no library"));
  }

  async import(files: FileList | Iterable<File | ImportFile>, purpose: ImportFor = "images"): Promise<ImportResult> {
    await this.readyP;
    const list = importFiles(files);
    if (purpose !== "images") {
      const paths = list.map((f) => `media/${f.path.split("/").pop() ?? "file"}`);
      for (const path of paths) {
        this.emit({ type: "imported", purpose, path });
      }
      const report = { images: 0, phones: 0, left_out: [], notes: paths.map((p) => `${purpose}: ${p}`) };
      this.emit({ type: "import_report", ...report });
      return { report, paths };
    }
    for (const f of list) {
      const name = f.path.split("/").pop() ?? f.path;
      this.entries.push({
        key: `images/${name}`,
        name,
        firmware: "MOCK V 0.10",
        machine: "mock -- a fake phone (no machine)",
        state: "new",
        ok: true,
        kind: "recent",
      });
    }
    const report = { images: list.length, phones: 0, left_out: [], notes: [] };
    this.emit({ type: "import_report", ...report });
    this.publishModel();
    return { report, paths: [] };
  }

  remove(key: string): void {
    if (key.startsWith("skin:")) {
      this.skinsMine = this.skinsMine.filter((p) => p.id !== key.slice("skin:".length));
      this.skinList();
      return;
    }
    if (key.startsWith("phone:")) {
      if (this.running === key) {
        this.notice("Stop it first", true);
        return;
      }
      this.phones.delete(key);
      this.publishModel();
      return;
    }
    const i = this.entries.findIndex((e) => e.key === key && e.key.startsWith("images/"));
    if (i >= 0) {
      this.entries.splice(i, 1);
    }
    this.publishModel();
  }

  reset(key: string): void {
    const p = this.phones.get(key);
    if (p) p.memory = false;
    const e = this.entries.find((x) => x.key === key);
    if (e?.state === "kept") {
      e.state = "new";
    }
    this.publishModel();
  }

  async exportPhone(key: string): Promise<DownloadEvent> {
    await this.readyP;
    const e = this.entries.find((x) => x.key === key) ?? (key === "" && this.face ? this.entries[0] : undefined);
    if (!e) {
      const text = `Export: ${key} is not in the mock's memory`;
      this.notice(text, true);
      throw new Error(text);
    }
    const d: DownloadEvent = {
      type: "download",
      name: `${e.name.replace(/[^A-Za-z0-9._-]/g, "_")}.zip`,
      blob: new Blob(["the mock keeps no phone folder\n"], {
        type: "application/zip",
      }),
    };
    this.events.emit("download", d);
    return d;
  }

  async makeCard(): Promise<null> {
    await this.readyP;
    return null;
  }

  async insertCard(): Promise<void> {
    await this.readyP;
    throw new Error("Memory card: the mock's phones have no slot for one");
  }

  async takeOutCard(): Promise<void> {
    await this.insertCard();
  }

  async saveCard(): Promise<DownloadEvent> {
    await this.readyP;
    throw new Error("Save card image: there is no memory card");
  }

  async pickCardFiles(): Promise<boolean> {
    await this.readyP;
    return false;
  }

  async cardAdd(): Promise<readonly string[]> {
    await this.insertCard();
    return [];
  }

  async finishWriting(): Promise<boolean> {
    await this.readyP;
    return true;
  }

  async cardFolder(): Promise<void> {
    await this.insertCard();
  }

  async cardDelete(): Promise<void> {
    await this.insertCard();
  }

  async exportImage(key: string, name: string, snapshot?: string): Promise<DownloadEvent> {
    await this.readyP;
    if (snapshot === undefined && !this.entries.some((x) => x.key === key)) {
      const text = `Export flash image: ${key} is not in the mock's memory`;
      this.notice(text, true);
      throw new Error(text);
    }
    const d: DownloadEvent = {
      type: "download",
      name,
      blob: new Blob(["the mock keeps no flash image\n"], { type: "application/octet-stream" }),
    };
    this.events.emit("download", d);
    return d;
  }

  /** The web's host has no dialogs of its own, no folders, no devices and keeps no DSP choice: the mock refuses these,
   *  as the web core does. */
  private notTheWebs(what: string): void {
    this.emit({
      type: "error",
      message: `${what} is a desktop host's: the mock stands in for the web's`,
    });
  }

  pick(what: PickFor): void {
    this.notTheWebs(`a host's own dialog (${what})`);
  }

  saveSound(name: string): Promise<SavedEvent> {
    this.notTheWebs(`a host's own save dialog (${name})`);
    return Promise.reject(new Error("a host's own save dialog is a desktop host's"));
  }

  saveText(name: string): Promise<SavedEvent> {
    this.notTheWebs(`a host's own save dialog (${name})`);
    return Promise.reject(new Error("a host's own save dialog is a desktop host's"));
  }

  dropInto(): void {
    this.notTheWebs("a drop onto a host's window");
  }

  openFolder(): void {
    this.notTheWebs("a phone folder opened");
  }

  /** The mock keeps its phones in memory: nothing kept, nothing left over. */
  private stored(): Promise<StorageEvent> {
    return Promise.resolve({ type: "storage", parts: [], leftovers: 0, leftover_files: 0, folders: [] });
  }

  storage(): Promise<StorageEvent> {
    return this.stored();
  }

  removeLeftovers(): Promise<StorageEvent> {
    return this.stored();
  }

  clearData(): Promise<StorageEvent> {
    return this.stored();
  }

  clearCache(): Promise<StorageEvent> {
    return this.stored();
  }

  closeWindow(): void {
    this.notTheWebs("a host's window closed");
  }

  holdClose(): void {
    this.notTheWebs("a host's window's close held");
  }

  devices(): Promise<DevicesEvent> {
    return Promise.resolve({
      type: "devices",
      cameras: [],
      mics: [],
      error: "the mock's host lists no devices",
    });
  }

  hostCamera(): void {
    this.notTheWebs("the host's camera");
  }

  hostMic(): void {
    this.notTheWebs("the host's microphone");
  }

  cameraCard(): void {
    // the mock's phone has no camera to see a card
  }

  cameraSource(): void {
    // nor a source of its own to choose
  }

  watchUses(): void {
    // nor a use of a camera or a microphone to watch
  }

  previewCamera(): void {
    // nor a lens to preview
  }

  keepDsp(): void {
    // the web's choice is the page's own
  }

  remember(key: string, options: PhoneOptions): void {
    const phone = this.phones.get(key);
    if (phone) {
      phone.options = { ...options };
    } else if (this.entries.some((e) => e.key === key)) {
      this.options.set(key, options);
    }
  }

  async open(key: string, options: PhoneOptions, from: RestartFrom = "kept"): Promise<Face> {
    await this.readyP;
    if (this.face) {
      const text = "A phone runs already: stop it first";
      this.notice(text, true);
      throw new Error(text);
    }
    const phone = this.phones.get(key);
    const e = phone ? this.entries.find((x) => x.key === phone.image) : this.entries.find((x) => x.key === key);
    if (phone) {
      phone.options = options;
      phone.memory ||= options.keep_state;
      phone.started = Math.floor(Date.now() / 1000);
    }
    this.options.set(key, options);
    this.running = key;
    if (!e?.ok) {
      const state: PhoneState = {
        refused: [e ? "This flash image cannot run: not a flash image this machine runs." : `${key}: no such row`],
      };
      this.state = state;
      this.emit({ type: "state", state });
      throw new Error(failure(state) ?? "refused");
    }
    if (typeof from === "object" || from === "newest_snapshot") {
      this.log("the mock keeps no snapshot: it starts afresh");
    }
    e.state = "kept";
    this.emit({ type: "opened", face: MOCK_FACE, folder: "the mock's memory" });
    this.face = MOCK_FACE;
    this.held.clear();
    this.pointers.clear();
    this.echo = "READY";
    this.status = {
      ...IDLE,
      powered: true,
      drawn: true,
      display_light: 100,
      keypad_light: 100,
      net: "registered",
      net_name: "Mock cell",
      live_camera: this.camera?.name ?? null,
      live_mic: this.mic?.name ?? null,
    };
    this.state = "running";
    this.emit({ type: "state", state: "running" });
    this.emit({ type: "status", ...this.status });
    this.started = Date.now();
    this.draw();
    this.timer = setInterval(() => {
      this.frame++;
      // the live camera's newest frame, four a second: the top of the screen shows it
      this.camera?.ask(MOCK_LCD.width, MOCK_LCD.height);
      this.publishStatus();
      this.draw();
    }, 250);
    return MOCK_FACE;
  }

  /** The status's live sources as they are now, told. */
  private live(): void {
    if (this.status) {
      this.status = {
        ...this.status,
        live_camera: this.camera?.name ?? null,
        live_mic: this.mic?.name ?? null,
      };
      this.emit({ type: "status", ...this.status });
    }
  }

  async attachCamera(source: MediaStream | CameraSource, options: LiveOptions = {}): Promise<LiveSource> {
    const s = isStream(source) ? await streamCamera(source, options.name) : { source, track: undefined };
    const link: CameraLink = new CameraLink(
      s.source,
      options,
      (f) => {
        this.cameraFrame = {
          width: f.width,
          height: f.height,
          rgba: new Uint8Array(f.pixels),
        };
        this.draw();
      },
      () => {
        if (this.camera === link) {
          this.camera = null;
          this.cameraFrame = null;
          this.notice("Live camera off");
          this.live();
          this.draw();
        }
      },
    );
    this.camera?.finish("a newer camera was attached", false);
    this.camera = link;
    endsWith(link, s.track, "camera");
    this.notice(`Live camera: ${link.name} (the mock's screen shows it)`);
    this.live();
    if (this.status) {
      link.ask(MOCK_LCD.width, MOCK_LCD.height);
    }
    return link;
  }

  async attachMic(source: MediaStream | MicSource, options: MicOptions = {}): Promise<LiveSource> {
    const s = isStream(source)
      ? await (await import("../mic.ts")).streamMic(source, options.context, options.name)
      : { source, track: undefined };
    const inner = s.source;
    const port = inner.port;
    // the mock hears nothing: the sound is taken and dropped, so nothing queues on the port
    port.onmessage = () => undefined;
    const held: MicSource = {
      name: inner.name,
      ...(inner.description === undefined ? {} : { description: inner.description }),
      port,
      close: () => {
        inner.close?.();
        port.close();
      },
    };
    const link: MicLink = new MicLink(held, options, () => {
      if (this.mic === link) {
        this.mic = null;
        this.notice("Live microphone off");
        this.live();
      }
    });
    this.mic?.finish("a newer microphone was attached", false);
    this.mic = link;
    endsWith(link, s.track, "microphone");
    this.notice(`Live microphone: ${link.name} (the mock hears nothing)`);
    this.live();
    return link;
  }

  attachDisplay(canvas: HTMLCanvasElement, options: DisplayOptions = {}): void {
    // the mock's phones have one display
    if ((options.display ?? 0) !== 0) return;
    this.canvas = canvas;
    this.setDisplay(options);
  }

  setDisplay(options: DisplayOptions): void {
    if ((options.display ?? 0) !== 0) return;
    this.display = {
      scale: Math.min(MAX_SCALE, Math.max(1, Math.trunc(options.scale ?? this.display.scale))),
      dim: options.dim ?? this.display.dim,
      // the mock's phones have colour displays, with no glass to draw round them or to show from near
      margin: 0,
      plain: false,
      strength: 100,
    };
    this.picture = null;
    this.draw();
  }

  async attachAudio(
    context: AudioContext,
    destination?: AudioNode,
    queueMs = 0,
    motor?: MotorModel,
  ): Promise<AudioWorkletNode> {
    const { sinkNode } = await import("../audio.ts");
    this.audio = await sinkNode(context, destination, queueMs, motor);
    return this.audio;
  }

  /** The mock's phone carries no vibra in its sound: never called. */
  onVibraHeard(_f: (e: VibraHeard | null) => void): () => void {
    return () => undefined;
  }

  /** The mock's phone carries no vibra in its sound: never called. */
  onVibraAhead(_f: (e: VibraAhead | null) => void): () => void {
    return () => undefined;
  }

  setAudioQueue(ms: number): void {
    const sink = this.audio;
    if (sink) {
      void import("../audio.ts").then(({ setSinkQueue }) => {
        setSinkQueue(sink, ms);
      });
    }
  }

  /** A short beep through the attached sound, for a key the phone got (the mock's keys echo). */
  private beep(): void {
    if (!this.audio) {
      return;
    }
    const n = 1600; // 100 ms at 16 kHz
    const s = new Int16Array(n);
    for (let i = 0; i < n; i++) {
      s[i] = Math.round(6000 * Math.sin((2 * Math.PI * 1000 * i) / 16000));
    }
    const msg = pcmMessage(s, this.pcmFirst);
    this.pcmFirst += n;
    this.audio.port.postMessage(msg, [msg]);
  }

  private keyEdge(name: string, down: boolean): void {
    const i = MOCK_FACE.names.indexOf(name);
    if (i < 0 || !this.status) {
      return;
    }
    if (MOCK_FACE.kinds[i] === "plug") {
      if (down) {
        this.plug(name);
      }
      return;
    }
    const { keys_down } = this.status;
    if (keys_down.includes(i) === down) {
      return;
    }
    this.status = {
      ...this.status,
      keys_down: down ? [...keys_down, i].sort((a, b) => a - b) : keys_down.filter((k) => k !== i),
    };
    this.echo = `${name} ${down ? "down" : "up"}`;
    this.log(`KEY       ${name} ${down ? "down" : "up"} (the mock's echo)`);
    this.emit({ type: "status", ...this.status });
    this.draw();
    if (down) {
      this.beep();
    }
  }

  private plug(name: string): void {
    if (!this.status) {
      return;
    }
    const s = this.status;
    if (name === "charger") {
      this.status = { ...s, charger: !s.charger, charging: !s.charger };
    } else if (name === "headset") {
      this.status = { ...s, headset: !s.headset, hook: false };
    } else {
      this.status = { ...s, sim: s.sim === "in" ? "out" : "in" };
    }
    this.status = { ...this.status, attached: attachedOf(this.status) };
    this.echo = `${name} plug`;
    this.emit({ type: "status", ...this.status });
    this.draw();
  }

  private phoneShows(): boolean {
    return this.face !== null && !this.dead;
  }

  keyboard(key: KeyInput): KeyVerdict {
    const v = verdict(
      this.keys,
      this.held,
      key.code,
      key.down,
      key.repeat ?? false,
      this.phoneShows() && this.face !== null ? reachedOn(this.face, this.status?.pose) : null,
      key.textFocus ?? false,
      this.face === null ? null : keyboardOn(this.face, this.status?.pose),
      key.typed,
    );
    for (const c of v.send) {
      this.command(c);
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
    this.pointers.clear();
    if (this.status) {
      for (const i of this.status.keys_down) {
        this.keyEdge(MOCK_FACE.names[i] ?? "", false);
      }
    }
  }

  pressKey(key: number | string, down: boolean): void {
    const i = typeof key === "number" ? key : MOCK_FACE.names.indexOf(key);
    const name = MOCK_FACE.names[i];
    if (name === undefined) {
      return;
    }
    // each pointer's press counted on its key until its own release (a plug: one press, never held)
    if (MOCK_FACE.kinds[i] === "plug") {
      if (down) {
        this.keyEdge(name, true);
      }
      return;
    }
    const n = this.pointers.get(i) ?? 0;
    if (down) {
      this.pointers.set(i, n + 1);
      if (n === 0) {
        this.keyEdge(name, true);
      }
    } else if (n > 0) {
      if (n > 1) {
        this.pointers.set(i, n - 1);
      } else {
        this.pointers.delete(i);
        this.keyEdge(name, false);
      }
    }
  }

  command(c: PhoneCommand): void {
    if (!this.status || !this.face) {
      if (c.cmd !== "key" && c.cmd !== "focus_lost" && c.cmd !== "press") {
        this.notice("No phone is running", true);
      }
      return;
    }
    switch (c.cmd) {
      case "key": {
        const target = targetOf(this.keys, c.code, c.mods, reachedOn(this.face, this.status.pose));
        if (target !== null && !c.repeat) {
          this.keyEdge(target, c.down);
        }
        break;
      }
      case "focus_lost":
        this.focusLost();
        break;
      case "press":
        if (c.key != null) {
          this.pressKey(c.key, c.down);
        } else if (!c.down) {
          // a release naming no key: every pointer's key is released
          for (const k of [...this.pointers.keys()]) {
            this.pointers.delete(k);
            this.keyEdge(MOCK_FACE.names[k] ?? "", false);
          }
        }
        break;
      case "hold":
      case "power_tap": {
        const name = c.cmd === "hold" ? (MOCK_FACE.names[c.key] ?? "") : "power";
        this.keyEdge(name, true);
        setTimeout(() => this.keyEdge(name, false), 200);
        break;
      }
      case "power":
      case "telephone_on":
        this.status = {
          ...this.status,
          powered: !this.status.powered,
          drawn: !this.status.powered,
          display_light: this.status.powered ? 0 : 100,
        };
        this.echo = this.status.powered ? "POWER ON" : "";
        this.emit({ type: "status", ...this.status });
        this.draw();
        break;
      case "headset_button":
        if (this.status.headset) {
          this.status = { ...this.status, hook: true };
          this.emit({ type: "status", ...this.status });
          setTimeout(() => {
            if (this.status) {
              this.status = { ...this.status, hook: false };
              this.emit({ type: "status", ...this.status });
            }
          }, 300);
        }
        break;
      case "plug": {
        // the accessory at its connector: the plug key that carries it
        const key = MOCK_FACE.connectors
          .find((x) => x.id === c.connector)
          ?.options.find((o) => o.id === c.accessory)?.key;
        const name = key === null || key === undefined ? undefined : MOCK_FACE.names[key];
        if (name !== undefined) {
          this.plug(name);
        }
        break;
      }
      case "sms":
        this.notice(`Text message from ${c.from} on its way (the mock shows it: ${c.text})`);
        break;
      case "call":
        this.status = { ...this.status, call: "ringing", call_peer: c.from };
        this.emit({ type: "status", ...this.status });
        this.notice(`Call from ${c.from} (the mock's)`);
        break;
      case "settings": {
        const what = {
          all: "settings",
          internet: "internet settings",
          mms: "multimedia settings",
          ptt: "push-to-talk settings",
          mail: "e-mail settings",
          sync: "Sync settings",
        };
        this.notice(`The operator sends its ${what[c.what]} (the mock's)`);
        break;
      }
      case "hangup":
        if (this.status.call === "none") {
          this.notice("There is no call to hang up", true);
        } else {
          this.status = { ...this.status, call: "none", call_peer: "" };
          this.emit({ type: "status", ...this.status });
          this.notice("The other party hung up");
        }
        break;
      case "pause":
      case "resume":
        this.status = { ...this.status, paused: c.cmd === "pause" };
        this.emit({ type: "status", ...this.status });
        this.notice(c.cmd === "pause" ? "Paused" : "Running");
        break;
      case "full_speed":
        this.status = { ...this.status, fast: c.on };
        this.emit({ type: "status", ...this.status });
        this.notice(c.on ? "Speed: Unlimited" : "Speed: Realtime");
        break;
      case "save_snapshot": {
        const p = this.running === null ? undefined : this.phones.get(this.running);
        if (p && this.running !== null) {
          const t = new Date();
          const stamp = t.toISOString().replace(/[-:]/g, "").replace("T", "-").slice(0, 15);
          const file = `phones/${this.running.slice("phone:".length)}/snapshots/snap-${stamp}-${p.snapshots.length + 1}.snap`;
          p.snapshots.push({
            file,
            name: c.name?.trim() ?? "",
            taken: Math.floor(t.getTime() / 1000),
            size: 1024,
            lle: false,
            rewind: false,
          });
          this.notice("Snapshot saved");
          this.emit(this.snapshotsOf(this.running));
          this.publishModel();
        } else {
          this.notice("Snapshot saved: the mock's memory (nothing is kept)");
        }
        break;
      }
      case "load_snapshot":
        this.notice("The mock keeps no snapshot", true);
        break;
      case "screenshot": {
        const p = render(
          mockLcd({
            powered: this.status.powered,
            light: 100,
            text: this.echo,
            frame: this.frame,
          }),
          MOCK_LCD.width,
          MOCK_LCD.height,
          c.scale,
          100,
        );
        const d: DownloadEvent = {
          type: "download",
          name: "screen-mock.bmp",
          blob: bmp(p),
        };
        this.events.emit("download", d);
        this.notice("Screenshot: screen-mock.bmp (the mock's)");
        break;
      }
      case "battery":
        this.notice(
          "The battery can't change while the phone runs. Stop it, set the battery in Configuration, then start it again",
          true,
        );
        break;
      case "persist":
        break;
      case "finish_writing":
        this.events.emit("finished_writing", { type: "finished_writing", still: true });
        break;
      case "close":
        this.close();
        break;
    }
  }

  runShortcut(name: ShortcutName): boolean {
    return runShortcut(this, name);
  }

  async writeKeymap(text: string): Promise<KeyBindings> {
    await this.readyP;
    this.text = text;
    this.emit({ type: "config", name: "keymap.ini", text });
    this.emit({ type: "keys", ...this.keys });
    return this.keys;
  }

  async checkKeymap(_text: string): Promise<KeyBindings> {
    await this.readyP;
    const b: KeyBindings = {
      ...this.keys,
      errors: [],
      notes: ["the mock reads no key map: every text passes"],
    };
    this.emit({ type: "keymap_checked", ...b });
    return b;
  }

  keymapText(): string | null {
    return this.text;
  }

  probe(request: ProbeRequest, _image: Blob | ArrayBuffer | Uint8Array, _more: ProbeFiles = {}): Promise<ProbeResult> {
    const r: ProbeResult = {
      steps: 0,
      ran: 0,
      folds: [],
      lines: 0,
      lines_fnv: "",
      screen_fnv: "",
      snapshot_sha256: "",
      die_sha256: "",
      stop: null,
      slices: 0,
      ms: 0,
      msteps_per_s: 0,
      error: `the mock runs no machine (${request.steps} steps asked)`,
    };
    this.emit({ type: "probe", ...r });
    return Promise.resolve(r);
  }

  /** The mock's own skins (duplicates), kept while the page lives. */
  private skinsMine: SkinPackage[] = [];
  /** The drafts the mock keeps, by id: what each edits, its document and block, when it was kept. */
  private skinDrafts = new Map<string, { package: string; manifest: string; editor: string | null; changed: number }>();

  skinList(): void {
    this.emit({
      type: "skin_library",
      packages: [DEMO_SKIN_PACKAGE, ...this.skinsMine],
      drafts: [...this.skinDrafts].map(([id, d]) => {
        // the phones its document fits (`ngfxe.skin/5`'s list; a document that names none: none)
        const doc = JSON.parse(d.manifest) as { title?: string; fits?: unknown };
        const fits = Array.isArray(doc.fits) ? doc.fits.filter((f): f is string => typeof f === "string") : [];
        return { id, package: d.package, title: doc.title ?? d.package, fits, changed: d.changed };
      }),
      used: (this.skinsMine.length + this.skinDrafts.size) * 1024,
      notices: [],
      running: null,
    });
  }

  skinExport(id: string): void {
    // the mock's export: a file named by the skin's id (nothing is zipped here)
    const blob = new Blob([id], { type: "application/zip" });
    this.emit({ type: "download", name: `${id}.ngfxe-skin`, blob } as never);
  }

  skinDuplicate(from: string, id: string, title: string, more: SkinDuplicateMore = {}): Promise<SkinSaved> {
    const source = [DEMO_SKIN_PACKAGE, ...this.skinsMine].find((p) => p.id === from);
    let e: SkinSaved;
    if (source === undefined) {
      e = { type: "skin_saved", package: id, error: `${from} is no skin`, mine: false };
    } else if (id === DEMO_SKIN_PACKAGE.id) {
      e = {
        type: "skin_saved",
        package: id,
        error: `\`${id}\` is a built-in skin's id: give yours another`,
        mine: false,
      };
    } else if (this.skinsMine.some((p) => p.id === id) && more.replace !== true) {
      e = {
        type: "skin_saved",
        package: id,
        error: `\`${id}\` is one of your skins already: replace it, or give the new one another id`,
        mine: true,
      };
    } else {
      this.skinsMine = [...this.skinsMine.filter((p) => p.id !== id), { ...source, id, title, built_in: false }].sort(
        (a, b) => a.id.localeCompare(b.id),
      );
      e = { type: "skin_saved", package: id, error: null, mine: false };
    }
    this.emit(e);
    if (e.error === null) this.skinList();
    return Promise.resolve(e);
  }

  skinRename(id: string, title: string): Promise<SkinSaved> {
    const found = this.skinsMine.some((p) => p.id === id);
    this.skinsMine = this.skinsMine.map((p) => (p.id === id ? { ...p, title } : p));
    const e: SkinSaved = {
      type: "skin_saved",
      package: id,
      error: found ? null : `no imported skin ${id}`,
      mine: false,
    };
    this.emit(e);
    if (found) this.skinList();
    return Promise.resolve(e);
  }

  skinDiscardDraft(id: string): void {
    this.skinDrafts.delete(id);
    this.skinList();
  }

  skinKeepDraft(id: string, draft: SkinDraftKeep): Promise<SkinDraftKept> {
    // the mock keeps no pictures or copies: a draft's document and block, as the core keeps them (refusing with the
    // core's words what the core refuses)
    let doc: unknown;
    try {
      doc = JSON.parse(draft.manifest);
    } catch (e) {
      return Promise.reject(new Error(notJson("the draft's document", e)));
    }
    if (typeof doc !== "object" || doc === null || Array.isArray(doc)) {
      return Promise.reject(new Error("the draft's document is not a manifest: a manifest is a JSON object"));
    }
    if (id === DEMO_SKIN_PACKAGE.id) {
      return Promise.reject(
        new Error(`\`${id}\` is a built-in skin: it is edited as a copy, its draft kept under the copy's id`),
      );
    }
    const changed = Date.now();
    this.skinDrafts.set(id, {
      package: draft.package,
      manifest: draft.manifest,
      editor: draft.editor ?? null,
      changed,
    });
    const e: SkinDraftKept = { type: "skin_draft_kept", id, changed };
    this.emit(e);
    this.skinList();
    return Promise.resolve(e);
  }

  skinReadDraft(id: string): Promise<SkinDraftRead> {
    const d = this.skinDrafts.get(id);
    if (d === undefined) return Promise.reject(new Error(`no skin draft ${id}`));
    const e: SkinDraftRead = { type: "skin_draft_read", id, ...d, files: [], copies: [] };
    this.emit(e);
    return Promise.resolve(e);
  }

  skinOpen(id: string): Promise<SkinDoc> {
    // the mock holds no skin's files: a skin it lists opens as a manifest of its title (`ngfxe.skin/5`) with one
    // Generic look in the page's own colours
    const p = [DEMO_SKIN_PACKAGE, ...this.skinsMine].find((x) => x.id === id);
    if (p === undefined) return Promise.reject(new Error(`no skin \`${id}\` is built in or imported`));
    const manifest: Skin5Package = {
      schema: "ngfxe.skin/5",
      id,
      title: p.title,
      version: 1,
      author: "the mock",
      fits: [...p.fits],
      looks: [{ kind: "generic", id: "plain", title: "Plain", colours: {} }],
    };
    const e: SkinDoc = { type: "skin_doc", package: id, manifest: JSON.stringify(manifest), files: [], builtin: [] };
    this.emit(e);
    return Promise.resolve(e);
  }

  skinSave(id: string, manifest: string, _more?: SkinSaveFiles): Promise<SkinSaved> {
    // the mock keeps no package's files (nor those a save brings): one it lists of the person's is saved a version up
    // from the one sent
    if (id === DEMO_SKIN_PACKAGE.id) {
      return Promise.reject(new Error(`\`${id}\` is a built-in skin: it is saved as a copy, under an id of your own`));
    }
    if (!this.skinsMine.some((p) => p.id === id)) return Promise.reject(new Error(`no imported skin ${id}`));
    const version = (JSON.parse(manifest) as { version?: number }).version ?? 1;
    const e: SkinSaved = { type: "skin_saved", package: id, error: null, mine: false, version: version + 1 };
    this.emit(e);
    this.skinList();
    return Promise.resolve(e);
  }

  skinNew(manifest: string, _files: { name: string; file: Blob }[] = []): Promise<SkinSaved> {
    // the mock keeps no package's files: the new skin is listed under the manifest's id and title with its looks,
    // refused as the core refuses a built-in skin's id or one of the person's own
    const m = JSON.parse(manifest) as Skin5Package;
    if (m.id === DEMO_SKIN_PACKAGE.id) {
      return Promise.reject(new Error(`\`${m.id}\` is a built-in skin's id: give yours another`));
    }
    if (this.skinsMine.some((p) => p.id === m.id)) {
      return Promise.reject(
        new Error(`\`${m.id}\` is one of your skins already: replace it, or give the new one another id`),
      );
    }
    const mine: SkinPackage = {
      id: m.id,
      title: m.title,
      built_in: false,
      skins: m.looks.map((l) => ({ id: l.id, title: l.title, kind: l.kind, swatch: null })),
      fits: [...m.fits],
      findings: [],
      files: [],
      front: null,
    };
    this.skinsMine = [...this.skinsMine, mine].sort((a, b) => a.id.localeCompare(b.id));
    const e: SkinSaved = { type: "skin_saved", package: m.id, error: null, mine: false, version: m.version };
    this.emit(e);
    this.skinList();
    return Promise.resolve(e);
  }

  skinSaveCopy(from: string, manifest: string, more: SkinSaveCopyMore = {}): Promise<SkinSaved> {
    // the mock keeps no package's files (nor those a save brings): the copy is listed under the manifest's id and title
    const m = JSON.parse(manifest) as { id?: string; title?: string; version?: number };
    const id = m.id ?? "";
    const source = [DEMO_SKIN_PACKAGE, ...this.skinsMine].find((p) => p.id === from);
    if (source === undefined) return Promise.reject(new Error(`no imported skin ${from}`));
    if (id === DEMO_SKIN_PACKAGE.id) {
      return Promise.reject(new Error(`\`${id}\` is a built-in skin's id: give yours another`));
    }
    if (this.skinsMine.some((p) => p.id === id) && more.replace !== true) {
      return Promise.reject(
        new Error(`\`${id}\` is one of your skins already: replace it, or give the new one another id`),
      );
    }
    this.skinsMine = [
      ...this.skinsMine.filter((p) => p.id !== id),
      { ...source, id, title: m.title ?? id, built_in: false },
    ].sort((a, b) => a.id.localeCompare(b.id));
    const e: SkinSaved = { type: "skin_saved", package: id, error: null, mine: false, version: m.version ?? 1 };
    this.emit(e);
    this.skinList();
    return Promise.resolve(e);
  }

  skinCheck(_manifest: string, board?: string): Promise<SkinChecked> {
    // the mock reads no manifest: it finds nothing, and has no face to give rows of
    const e: SkinChecked = { findings: [], board: board ?? null, views: [] };
    this.emit({ type: "skin_checked", ...e });
    return Promise.resolve(e);
  }

  skinImportSvg(manifest: string, _view: string, _svg: string, _size: [number, number]): Promise<SkinSvgImported> {
    // the mock reads no drawing: nothing is named, and the manifest comes back as it went
    const e: SkinSvgImported = {
      manifest,
      rows: [],
      unknown: [],
      lines: ["0 replaced, 0 added, 0 refused, 0 left alone"],
    };
    this.emit({ type: "skin_svg_imported", ...e });
    return Promise.resolve(e);
  }

  skinExportSvg(_manifest: string, _view: string, size: [number, number]): Promise<SkinSvgExported> {
    // the mock reads no manifest: a drawing of the picture's size holding no outline
    const [w, h] = size;
    const e: SkinSvgExported = {
      svg: `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"/>
`,
      notes: [],
    };
    this.emit({ type: "skin_svg_exported", ...e });
    return Promise.resolve(e);
  }

  skinFile(id: string): Promise<Blob> {
    return Promise.reject(new Error(`no imported skin ${id}: the mock imports none`));
  }

  hash(path: string): Promise<HashResult> {
    const h: HashResult = {
      type: "hash",
      path,
      size: null,
      sha256: null,
      error: "the mock keeps no files",
    };
    this.emit(h);
    return Promise.resolve(h);
  }

  /** The mock offer as it stands. */
  private offer(): ImageOffer {
    const here = this.rows.filter((r) => r.action === "power_on").length;
    return {
      server: this.server,
      source: `${this.server.replace(/\/?$/, "/")}manifest.json`,
      made: "2026-09-25T12:00:00Z",
      summary: `${this.rows.length} images of 1 model, ${here} in the cache`,
      error: null,
      groups: [
        {
          title: "Mock phone (MOCK-1)",
          model: "Mock phone",
          product: "MOCK-1",
          rows: this.rows.map((r) => ({ ...r })),
        },
      ],
    };
  }

  async catalog(server?: string): Promise<ImageOffer> {
    await this.readyP;
    this.server = server ?? "mock:images/";
    const c = this.offer();
    this.emit({ type: "catalog", ...c });
    return c;
  }

  fetchImage(id: string, options: FetchImageOptions = {}): Promise<string> {
    const running = this.fetching.get(id);
    if (running) {
      return running.done;
    }
    const job = { cancel: false, done: Promise.resolve("") };
    job.done = this.download(id, options.replace ?? false, job);
    this.fetching.set(id, job);
    const end = () => this.fetching.delete(id);
    job.done.then(end, end);
    return job.done;
  }

  /** The mock's download: four steps of progress, then the image listed in the library and the row here. */
  private async download(id: string, replace: boolean, job: { cancel: boolean }): Promise<string> {
    await this.readyP;
    const say = (transfer: ImageTransfer): string => {
      const e = { type: "image" as const, id, transfer };
      this.emit(e);
      const end = imageEnd(e);
      if (end !== null && "error" in end) {
        throw end.error;
      }
      return end !== null && "key" in end ? end.key : "";
    };
    const row = this.rows.find((r) => r.id === id);
    if (!row) {
      return say({
        kind: "failed",
        why: `\`${id}\` is not in the registry index: read the registry first`,
      });
    }
    if (row.key !== null && !replace) {
      return say({ kind: "done", key: row.key });
    }
    for (const step of [0, 1, 2, 3]) {
      if (job.cancel) {
        return say({ kind: "cancelled" });
      }
      say({
        kind: "running",
        done: Math.round((row.download * step) / 3),
        total: row.download,
        resumed: 0,
      });
      await new Promise((ok) => setTimeout(ok, 5));
    }
    const key = `dies/${row.build}/r3/final.nor`;
    if (!this.entries.some((e) => e.key === key)) {
      this.entries.push({
        key,
        name: row.build,
        firmware: `MOCK ${row.firmware.split(" (")[0] ?? row.firmware}`,
        machine: "mock -- a fake phone (no machine)",
        state: "new",
        ok: true,
        kind: "cache",
      });
    }
    // the row is here now: the next `catalog()` shows it (every offer answers a `catalog`, as the core's)
    Object.assign(row, { state: "in the cache", action: "power_on", key });
    this.publishModel();
    return say({ kind: "done", key });
  }

  cancelImage(id: string): void {
    const job = this.fetching.get(id);
    if (job) {
      job.cancel = true;
    }
  }

  /** The install queue as last posted. */
  content: ContentView | null = null;
  private items: ItemView[] = [];
  private nextItem = 1;

  private postContent(): void {
    this.content = {
      phone: this.face ? "the mock phone" : "",
      items: this.items.map((i) => ({ ...i })),
    };
    this.emit({ type: "content", ...this.content });
  }

  /** The mock's install: each file an item, sent in four steps over a pretend cable and then "installed" by name, with
   *  the core's queue shapes and words but no phone to file anything. A phone must run. */
  install(files: FileList | Iterable<InstallFile>): void {
    const names = Array.from(files as Iterable<InstallFile>).map((f) => f.name);
    if (names.length === 0) {
      return;
    }
    if (!this.face) {
      this.notice("No phone is running: start one first", true);
      return;
    }
    for (const name of names) {
      const item: ItemView = {
        id: this.nextItem++,
        files: [name],
        title: name,
        kind: "a file (the mock takes any)",
        bytes: 1000,
        routes: [
          {
            via: "cable",
            words: "the mock's memory (cable)",
            before: [],
            after: [],
          },
          {
            via: "infrared",
            words: "the mock's memory (infrared)",
            before: ["Turn on infrared"],
            after: [],
          },
        ],
        route: 0,
        stage: { stage: "checked" },
        warnings: [],
      };
      this.items.push(item);
      this.log(`INSTALL   ${item.id} ${name}: checked (the mock)`);
      void this.send(item.id);
    }
    this.postContent();
  }

  /** An item's pretend transfer: four steps, then installed (unless it ended meanwhile: cancelled). */
  private async send(id: number): Promise<void> {
    const going = () => {
      const item = this.items.find((i) => i.id === id);
      return item?.stage.stage === "checked" || item?.stage.stage === "sending" ? item : null;
    };
    for (const done of [0, 400, 800, 1000]) {
      await new Promise((ok) => setTimeout(ok, 5));
      const item = going();
      if (!item) {
        return;
      }
      item.stage = { stage: "sending", done, total: 1000 };
      this.postContent();
    }
    const item = going();
    if (item) {
      item.stage = {
        stage: "installed",
        words: `${item.title}: in the mock's memory`,
      };
      this.log(`INSTALL   ${id} ${item.title}: installed (the mock)`);
      this.postContent();
    }
  }

  queue(cmd: QueueCmd): void {
    const ended = (i: ItemView) =>
      i.stage.stage === "installed" || i.stage.stage === "refused" || i.stage.stage === "cancelled";
    const cancel = (i: ItemView) => {
      if (!ended(i)) {
        i.stage = { stage: "cancelled", words: "" };
        this.log(`INSTALL   ${i.id} ${i.title}: cancelled (the mock)`);
      }
    };
    switch (cmd.op) {
      case "cancel":
        this.items.filter((i) => i.id === cmd.item).forEach(cancel);
        break;
      case "cancel_all":
        this.items.forEach(cancel);
        break;
      case "clear":
        this.items = this.items.filter((i) => !ended(i));
        break;
      case "remove":
        this.items = this.items.filter((i) => i.id !== cmd.item);
        break;
      case "route": {
        const item = this.items.find((i) => i.id === cmd.item);
        if (item && cmd.route < item.routes.length) {
          item.route = cmd.route;
        }
        break;
      }
      case "retry": {
        const item = this.items.find((i) => i.id === cmd.item);
        if (item && ended(item)) {
          item.stage = { stage: "checked" };
          void this.send(item.id);
        }
        break;
      }
    }
    this.postContent();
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
    if (!this.face) {
      return;
    }
    if (this.timer !== null) {
      clearInterval(this.timer);
      this.timer = null;
    }
    this.log(`WINDOW    closed after ${Date.now() - this.started} ms (the mock)`);
    this.running = null;
    this.face = null;
    this.status = null;
    this.state = "closed";
    this.echo = "";
    this.emit({ type: "state", state: "closed" });
    this.draw();
    this.publishModel();
  }

  dispose(): void {
    if (this.timer !== null) {
      clearInterval(this.timer);
      this.timer = null;
    }
    this.camera?.finish("the core ended: the core was ended", false);
    this.mic?.finish("the core ended: the core was ended", false);
    this.camera = null;
    this.mic = null;
    if (!this.dead) {
      const d: DeadEvent = { type: "dead", message: "the core was ended" };
      this.events.emit("dead", d);
    }
    this.dead = true;
    this.events.clear();
  }
}

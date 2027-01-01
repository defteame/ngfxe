// SPDX-License-Identifier: MPL-2.0
// @ngfxe/core's public interface: what the app sees of the web core. The core runs in a worker, natively in the
// desktop app, or in the page (the mock); the app reaches it only through `NgfxeCore`, never `postMessage`. The
// protocol's types are generated from the Rust (./generated/protocol.ts).

import type {
  Capability,
  CardFrom,
  ImageOffer,
  ContentView,
  FilesDeleted,
  FolderMade,
  FilesSaved,
  FirmwareFile,
  Support,
  PickFor,
  DspMode,
  Event,
  Face,
  ImportFor,
  ImportReport,
  InternetWay,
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
  ProbeRequest,
  ProbeResult,
  QueueCmd,
  RegistryChange,
  RestartFrom,
  ShortcutName,
  SkinChecked,
  SkinFileCopy,
  SkinSvgExported,
  SkinSvgImported,
  SpeedSwitch,
  StoreChoice,
  Via,
} from "./generated/protocol.ts";
import type { FilesExport } from "./phone-files/files.ts";
import type { NewMemoryCard } from "./phone-files/messages.ts";
import type { MotorModel } from "./motor.ts";
import type { Endpoint, TransportStats } from "@ngfxe/host-web/transport";

export type { FilesExport } from "./phone-files/files.ts";
export type { NewMemoryCard } from "./phone-files/messages.ts";
export type { MotorModel } from "./motor.ts";

/** A memory card to put in: one made (`NgfxeCore.makeCard`), or (`from`: "out") the one taken out. */
export interface MadeCard {
  from: CardFrom;
  /** Its file, in a browser; the desktop's host keeps the one it made. */
  file?: File;
}

/** The vibra's state as the page's sound plays (`NgfxeCore.onVibraHeard`): on or off, and when its sample reaches the
 *  output (`performance.now()` ms). */
export interface VibraHeard {
  on: boolean;
  at: number;
}

/** Vibra-ons queued in the sound but not played yet (`NgfxeCore.onVibraAhead`). `at` (`performance.now()` ms): when
 *  the count rose (the core sent an on) or fell (its sample reached the output, with its `VibraHeard`). */
export interface VibraAhead {
  ons: number;
  at: number;
}

/** One of the core's events by its `type`. */
export type EventOf<T extends Event["type"]> = Extract<Event, { type: T }>;

/** A `download` event: its name, and the file itself. */
export type DownloadEvent = EventOf<"download"> & { blob: Blob };

/** A `skin_file` event: a picture of an imported skin, its bytes (null with an `error` saying why). */
export type SkinFileEvent = EventOf<"skin_file"> & { blob: Blob | null };

/** A `saved` event: a file written where the host's save dialog said (null: the dialog was cancelled). */
export type SavedEvent = EventOf<"saved">;

/** A `skin_library` event: the person's skins, their drafts and the storage they take. */
export type SkinLibraryEvent = EventOf<"skin_library">;

/** A `skin_saved` event: a skin saved as one of the person's own, or why not (and whether the id is one of theirs). */
export type SkinSaved = EventOf<"skin_saved">;

/** A `skin_doc` event: a skin opened for the editor: its manifest's canonical text, the files a page loads, and which
 *  of its pictures are a built-in skin's. */
export type SkinDoc = EventOf<"skin_doc">;

/** A `skin_draft_kept` event: a skin draft kept, and when (ms since 1970). */
export type SkinDraftKept = EventOf<"skin_draft_kept">;

/** A `skin_draft_read` event: a draft read back for the editor: what it edits, when it was kept, its document and
 *  editor block as kept, and its new pictures' names. */
export type SkinDraftRead = EventOf<"skin_draft_read">;

/** A draft to keep (`skinKeepDraft`): the package it edits, its document (the manifest's JSON text, unchecked), the
 *  editor's own block (JSON text, kept as given), and its new pictures and copies as a save takes them. */
export interface SkinDraftKeep extends SkinSaveFiles {
  package: string;
  manifest: string;
  editor?: string;
}

/** What a save brings beside its manifest (`skinSave`, `skinSaveCopy`, a draft's keep): new pictures by name (a name
 *  the package has replaces that picture), and copies, each a new name for a file the package has or `files` brings,
 *  so a picture's bytes travel once. The bytes go in the message (base64) on every host. */
export interface SkinSaveFiles {
  files?: { name: string; file: Blob }[];
  copies?: SkinFileCopy[];
}

/** What else `skinDuplicate` takes: a built-in skin's files by name, sent along where the host takes the page's files
 *  (`import`); `replace` overwrites one of the person's own skins with the same id. */
export interface SkinDuplicateMore {
  files?: { name: string; file: Blob }[];
  replace?: boolean;
}

/** What else `skinSaveCopy` takes: a built-in skin's files by name (`builtIn`, sent along where the host takes the
 *  page's files), `replace` to overwrite one of the person's own skins with the copy's id, and what the save brings. */
export interface SkinSaveCopyMore extends SkinSaveFiles {
  builtIn?: { name: string; file: Blob }[];
  replace?: boolean;
}

/** A `devices` event: the host's cameras and microphones, by name. */
export type DevicesEvent = EventOf<"devices">;

/** A `snapshots` event: a phone's snapshots, newest first. */
export type SnapshotsEvent = EventOf<"snapshots">;

/** A `storage` event: what the core keeps, by kind, and its leftovers (*Storage…*). */
export type StorageEvent = EventOf<"storage">;

/** The variants a build of the given files offers (`firmware_variants`). */
export type FirmwareVariantsEvent = EventOf<"firmware_variants">;

/** A window shortcut the page's keyboard handler recognised (`keyboard`, `attachKeyboard`); the app acts on it. */
export interface ShortcutEvent {
  type: "shortcut";
  /** Its name, as `[shortcuts.web]` spells it. */
  name: ShortcutName;
}

/** The core stopped: its worker failed to load, trapped after a panic, or was ended. */
export interface DeadEvent {
  type: "dead";
  /** Why. */
  message: string;
}

/** Every event a core emits, by name: the protocol's events and the client's own two. */
export type CoreEvents = {
  [K in Exclude<Event["type"], "download" | "skin_file">]: EventOf<K>;
} & {
  download: DownloadEvent;
  skin_file: SkinFileEvent;
  shortcut: ShortcutEvent;
  dead: DeadEvent;
};

/** An event's name. */
export type CoreEventName = keyof CoreEvents;

/** The answer to `hello`: the core's protocol and version, and where it keeps the phones. */
export type Ready = EventOf<"ready">;

/** A file for `import`: its bytes and its path relative to what was picked or dropped (`dies/b/r3/final.nor`). */
export interface ImportFile {
  /** The file (a picker's `File`, a `Blob`). */
  file: Blob;
  /** Its path, `/`-separated. */
  path: string;
}

/** What an import did: its report, and where a picture, sound or snapshot went. */
export interface ImportResult {
  /** What was taken in, each file left out with why, and the host's notes. */
  report: ImportReport;
  /** The stored paths of a camera picture, a microphone sound or a snapshot (a snapshot loads into the phone at once). */
  paths: string[];
}

/** A stored file's size and SHA-256, or why there is none. */
export type HashResult = EventOf<"hash">;

/** An `image` event: a pre-built image's download, its progress and its end. */
export type ImageEvent = EventOf<"image">;

/** A file to install on the phone: a picker's or drop's `File`, or bytes with a name. */
export type InstallFile = File | { name: string; bytes: Blob | ArrayBuffer | Uint8Array };

/** The registries' settings on a host that keeps them (`imageSource`); a field left out stays as it is. */
export interface ImagesSettings {
  /** ngfxe's registry on or off. */
  enabled?: boolean;
  /** A registry's address (an http(s) URL or a folder), added if the host does not list it; `""`: none. */
  server?: string;
  /** `false` closes the banner that offers to turn the registry on, for good (the offer's `banner`). */
  banner?: boolean;
  /** One change to the host's list of registries (the offer's `registries`): add, remove, turn on or off, move. */
  change?: RegistryChange;
}

/** How `fetchImage` fetches. */
export interface FetchImageOptions {
  /** Fetch it over another flash image of its build in storage (default false: such an image is refused). */
  replace?: boolean;
}

/** A PC key edge from the page, as `KeyboardEvent` has it. */
export interface KeyInput {
  /** `KeyboardEvent.code`. */
  code: string;
  /** `keydown` (true) or `keyup`. */
  down: boolean;
  /** `KeyboardEvent.repeat`. */
  repeat?: boolean;
  /** A text field has the keyboard: a press is not the phone's (its release still is). */
  textFocus?: boolean;
  /** The character a press types (`characterOf` the event), for a phone with a keyboard: the phone's keys that make it
   *  are pressed, wherever the computer's layout has it. Without one, the key counts by its place. */
  typed?: string | undefined;
}

/** How a display draws. */
export interface DisplayOptions {
  /** Which of the phone's displays, by its index in `Face.displays` (default 0, the main one): each has a canvas and
   *  options of its own. */
  display?: number;
  /** Canvas pixels per LCD pixel, 1 to `MAX_SCALE` (default 1): show the canvas at an integer multiple of its size. */
  scale?: number;
  /** Dim the screen as its backlight fades, as the desktop window does (default true). */
  dim?: boolean;
  /** Canvas pixels of a monochrome display's glass drawn round its cells, on every side (default 0: the cells alone; a
   *  colour display has none): the canvas is that much larger. */
  margin?: number;
  /** A monochrome display's pixels flat, without the lines between them, their shadow and the glass's grain (default
   *  false; a colour display is drawn the same either way). */
  plain?: boolean;
  /** How strongly those are drawn, percent of the display's own values (default 100), `LCD_STRENGTH_MIN` to
   *  `LCD_STRENGTH_MAX`. */
  strength?: number;
}

/** What `attachKeyboard` listens with. */
export interface KeyboardOptions {
  /** Whether a text field has the keyboard now (its keys are not the phone's). */
  textFocus?: () => boolean;
  /** Write the kept state when the page is hidden (default true; never at `pagehide`: `attachKeys`). */
  persistOnHide?: boolean;
}

/** A kind of browser where a second worker for one of the phone's processors is left to the phone's family
 *  (`CoreOptions.secondCore`): Chromium on a computer, where every family has one if there are processors enough for it
 *  (`Family.leastCores`); Chromium on Android; Safari's WebKit on a Mac; Firefox on a computer; any browser on an
 *  iPhone or iPad, all of them WebKit; any other browser, in which no family has one. */
export type SecondPlace = "chromium" | "android" | "safari" | "firefox" | "ios" | "other";

/** One of the two processors that a phone with an application engine may run on second workers: its modem's DSP, or the
 *  engine's. */
export type SecondPart = "modem" | "engine";

/** How to make a core. */
export interface CoreOptions {
  /** Where the phones are kept: `auto` (OPFS, else IndexedDB, else memory; the default), `opfs`, `idb`, `memory`. */
  store?: StoreChoice;
  /** Where the host links' WebSockets go (default `ngfxe bridge` on this computer, `BRIDGE_LINKS`); empty: off (a hosted
   *  site sets `links: null` in its `env.json`). */
  links?: string;
  /** How the phone reaches the internet (the page's `env.json`); left out: no relay. */
  internet?: InternetWay;
  /** macOS: a shortcut's Ctrl is the Command key (default: from `navigator`). */
  macos?: boolean;
  /** A core already running elsewhere, reached through this port (Node, tests), in place of the worker. */
  endpoint?: Endpoint;
  /** The registry `catalog()` reads when given none (default: this origin's `/images/`), an http(s) URL. A registry on
   *  another origin must send CORS headers (exposing `Content-Range`), and the page's CSP must list it in
   *  `connect-src`. */
  images?: string;
  /** How `images` is asked: `include` sends the site's cookies (an environment's own registry on another origin of the
   *  same site, which must answer with `Access-Control-Allow-Credentials: true`); else `same-origin`, which any other
   *  registry gets too. */
  imagesCredentials?: RequestCredentials;
  /** The worker to start in place of the package's own (an app that bundles it itself). */
  worker?: () => Worker;
  /** The DSP every phone this core starts runs with: `hle`, the stand-in (the default here, in the machine module), or
   *  `lle`, the phone's own DSP code on the emulated Lead3 (the LLE module, a separate download; the app's default).
   *  Under Node, `startNodeCore` (test/node-core.ts) loads the LLE module's files. */
  dsp?: DspMode;
  /** Follow the DSP choice of a host that keeps one (`host_dsp`: the desktop's `dsp.toml`) once it is ready
   *  (`ready.dsp`), over `dsp` (default false). */
  dspFromHost?: boolean;
  /** LLE mode's DSP translator (the DSP code translated to wasm as it runs): on by default where the core has one;
   *  `false` interprets the DSP code alone, for diagnosis (the app's `?xlat=off`). */
  xlat?: boolean;
  /** Where the LLE translator's blocks are made: a second worker (default, where one can start); `false`, the core's
   *  worker; `"rounds"`, a making may ask the maker for another round; `"warm0"`, a warm start's blocks only when first
   *  met. For diagnosis and measurement (the app's `?xlatmaker=`). */
  xlatMaker?: boolean | "rounds" | "warm0";
  /** How many workers make the translator's blocks (left out: one; the app's `?xlatmakers=N`, for measurement). */
  xlatMakers?: number;
  /** On a cross-origin isolated page (COOP and COEP), the makers answer through shared memory within the core's slice;
   *  `false` keeps them to messages, as on a page that is not isolated (the app's `?xlatring=off`, for diagnosis). */
  xlatRing?: boolean;
  /** `false` keeps every processor of the phone in the core's worker, where the 6230's audio DSP and the 7610's and
   *  6600's DSP else run on a second one on an isolated page and a computer with processor cores to spare (the app's
   *  `?secondcore=off`, for diagnosis); a part, that one alone, but the application engine's stays in the core's; a place, so
   *  for the families that have none there (`Family`); a number, so many threads for the phone, that worker's among
   *  them, whatever the computer has free. */
  secondCore?: boolean | SecondPart | SecondPlace | 1 | 2 | 3;
  /** The built-in sounds' folder (radio stations, a call's far end, the microphone's sample), the site's copy of
   *  `modules/ngfxe-assets/sounds/`: a URL relative to the page (default `sounds/`); `false`: none, every sound silent. */
  sounds?: string | false;
  /** The phone node's speed switches, in order (`mcu-xlat`: the MCU's translator in the LLE module; the app's
   *  `?mcuxlat=on|off`); left out or empty, the node as built. They change the speed only, never the machine. */
  speed?: SpeedSwitch[];
  /** The live camera frames and microphone sound the phones take in kept beside their replay logs, as a log-taking tool
   *  asks (`ngfxe run --log`'s rule): a test entry's alone (the live trial's), never an app's, since they are personal
   *  data. Left out: never. */
  keepLiveInputs?: boolean;
  /** The host's log switches to turn on, by name (`trace-ports`: the firmware trace transport's port traffic in the
   *  browser's log; the app's `?trace-ports=on`). They touch the host's log only, never the machine. */
  log?: string[];
  /** A family whose modules a page loads only for it (`FAMILIES`): the core runs that family's machine module, which
   *  runs every phone of either family (with the DSP `dsp` names for a phone of today's), in place of the machine or
   *  LLE module. Left out: today's modules. */
  family?: string;
  /** The families the page offers (`FAMILIES`' names): `firmware()` lists their models beside the table's, and their
   *  builds and the files given for their models go to their own factory's module. Left out: none. */
  families?: readonly string[];
}

/** A port to a core: a `Worker` or a `MessagePort` (the browser's or Node's), as `@ngfxe/host-web` defines it. */
export type { Endpoint } from "@ngfxe/host-web/transport";

/** A live camera frame: RGBA pixels, one byte per channel, rows with no padding. */
export interface RgbaFrame {
  /** Pixels across. */
  width: number;
  /** Pixels down. */
  height: number;
  /** `width × height × 4` bytes, transferred to the core (detached here once sent). */
  pixels: ArrayBuffer;
}

/**
 * A live camera for `attachCamera` other than a `MediaStream`: anything that gives frames on request (a test's moving
 * pattern), through the same path as a stream.
 */
export interface CameraSource {
  /** Its name, shown in the status's `live_camera` and in notices. */
  readonly name: string;
  /** How it runs (size and rate), for the page to show (the app's LIVE pill). */
  readonly description?: string;
  /** The newest frame in the source's own aspect, covering `width × height` (the phone's sensor; the core crops and
   *  scales it as the camera model does) where the source is that large; null when there is none yet. */
  frame(width: number, height: number): Promise<RgbaFrame | null>;
  /** Called once, when it is detached. */
  close?(): void;
}

/**
 * A live microphone for `attachMic` other than a `MediaStream`: a port carrying its sound as PCM messages
 * (`pcmMessage`: a 16-byte header with the tag 0x11, the channels, the rate and the first sample's index, then signed
 * 16-bit little-endian samples), transferred to the core. The `ngfxe-mic` worklet posts these; a test's tone uses the
 * same path.
 */
export interface MicSource {
  /** Its name, shown in the status's `live_mic` and in notices. */
  readonly name: string;
  /** How it runs (its rate). */
  readonly description?: string;
  /** The port its sound comes on (transferred to the core). */
  readonly port: MessagePort;
  /** Called once, when it is detached. */
  close?(): void;
}

/** How a live source is attached. */
export interface LiveOptions {
  /** A name to use in place of the track's label. */
  name?: string;
}

/** How a live microphone is attached. */
export interface MicOptions extends LiveOptions {
  /** The audio context its worklet runs in (the sound's, say); default: its own, closed when it detaches. A suspended
   *  context must be resumed from a user gesture before any sound flows. */
  context?: AudioContext;
}

/** A live camera or microphone attached by `attachCamera` or `attachMic`. */
export interface LiveSource {
  /** Its name, as the status shows it while the phone uses it. */
  readonly name: string;
  /** How it runs (a stream's size and rate), for the page to show (the app's LIVE pill). */
  readonly description: string;
  /** Frames sent to the core (a camera's; 0 for a microphone, whose sound goes from its worklet straight to the core). */
  readonly frames: number;
  /** Detaches it: the phone's camera sees its configured scene again, and its microphone hears its configured sound.
   *  A stream's tracks belong to the page: nothing of the stream is stopped. */
  detach(): void;
  /** Resolves with the reason once it is detached: `detach`, a newer source, its stream ending (unplugged, the
   *  permission withdrawn), a failure, or the core's end. */
  readonly ended: Promise<string>;
}

/**
 * The web core as the app sees it. Commands return at once and their effects arrive as events (`on`); requests with
 * one answer (`open`, `import`, `exportPhone`, `probe` …) also return it as a promise. What each command refuses is on
 * its variant in ngfxe-app-proto's protocol/command.rs.
 */
export interface NgfxeCore {
  /** The running phone's face once `opened` has come; null when no phone runs. */
  readonly face: Face | null;
  /** The running phone's latest status, or null. `paused` and `fast` show the page's last request at once, and an
   *  older status in flight does not undo them (./pace.ts), so a toggle can read them. The `status` events match. */
  readonly status: PhoneStatus | null;
  /** Where the running phone's session stands; null before any `open`. */
  readonly state: PhoneState | null;
  /** The key map as the page needs it: the keys to keep from the browser, and the window's shortcuts. */
  readonly keys: KeyBindings;
  /** The latest library model; null until the first arrives. */
  readonly model: Model | null;
  /** The DSP every phone this core starts runs with (`CoreOptions.dsp`), or, once ready, the host's kept choice when
   *  `CoreOptions.dspFromHost` asks for it. */
  readonly dsp: DspMode;
  /** What the core's host can do (`ready.capabilities`); empty until it is ready. */
  readonly capabilities: readonly Capability[];

  /** The core's answer to the page's `hello`; rejects when it speaks another protocol or does not start. */
  ready(): Promise<Ready>;

  /** What the path to the core counted, for diagnosis (the desktop's: messages dropped, the post in flight and the
   *  queue behind it); null where nothing is counted (a worker). Read on request. */
  transportStats(): TransportStats | null;
  /** The library model: the latest, or the first once it arrives. */
  library(): Promise<Model>;
  /** Lists and identifies everything again; resolves with the new model. */
  refresh(): Promise<Model>;
  /** Takes files into storage (a picker's `FileList`, a drop's files with their paths): flash images and folders by
   *  default, or a camera picture, a microphone sound or a snapshot for the running phone. */
  import(files: FileList | Iterable<File | ImportFile>, purpose?: ImportFor): Promise<ImportResult>;
  /** Forgets a flash image, its stored file too. */
  remove(key: string): void;
  /** Erases a phone's kept state (its flash memory and clock); snapshots and screenshots stay. */
  reset(key: string): void;
  /** A phone instance's folder as a zip (`""`: the running phone's), as a `download`; on a host with its own dialogs
   *  (`host_dialogs`), written where its save dialog says (`saved`; a null path when cancelled). `history: false`: without
   *  its snapshots and replay logs, which keep files the person deleted since. */
  exportPhone(key: string, options?: { history?: boolean }): Promise<DownloadEvent | SavedEvent>;
  /** A flash image's file as kept, named `name` (*Export flash image…*): a `download`, or written where the host's
   *  save dialog says (`saved`). An image with a NAND kept beside it (the 6230's) has it go out too, beside the image
   *  under the same name with its own extension (`RH-12 V 05.50.nand`): a second `download` just after the answer, or
   *  written beside the image's file. With `snapshot`, one of the phone `key`'s (`""`: the running phone's): its flash
   *  image as that snapshot holds it, its NAND too. */
  exportImage(key: string, name: string, snapshot?: string): Promise<DownloadEvent | SavedEvent>;
  /** A copy of the running phone's sound kept whole (`sound-lle-…wav`), written where the host's save dialog says, the
   *  Downloads folder and its name proposed (`host_dialogs`): `saved`, a null path when cancelled. A browser's page
   *  saves its own download instead. */
  saveSound(name: string): Promise<SavedEvent>;
  /** A text file the page made, written where the host's save dialog says, the Downloads folder and `name` proposed
   *  (`host_dialogs`): `saved`, a null path when cancelled. A browser's page saves its own download instead. */
  saveText(name: string, text: string): Promise<SavedEvent>;
  /** Makes a memory card to put in: a new one with the person's files on it, or one from a card's image. A phone that runs goes on
   *  running. Null: the person gave the host's dialog up. Rejects with why. */
  makeCard(card: NewMemoryCard): Promise<MadeCard | null>;
  /** Puts a memory card into the slot of a phone that does not run (`PhoneCard.card_slot`); the card that was in becomes the one
   *  taken out. `replace`: the card taken out before may be deleted. Rejects with why, the cards as they were. */
  insertCard(key: string, card: MadeCard, replace?: boolean): Promise<void>;
  /** Takes the memory card out of a phone that does not run; it is kept to be put back. `replace`: the card taken out before may be
   *  deleted. */
  takeOutCard(key: string, replace?: boolean): Promise<void>;
  /** A phone's memory card (`""`: the running phone's) as a raw image named `name` (*Save card image*): a `download`, or written
   *  where the host's save dialog says (`saved`). */
  saveCard(key: string, name: string): Promise<DownloadEvent | SavedEvent>;
  /** The host's own dialog for files to put on a memory card (`host_dialogs`), a running phone running on: whether files were
   *  picked. They go on with the next `cardAdd`. */
  pickCardFiles(): Promise<boolean>;
  /** Puts files onto the memory card of a phone that does not run, as a card reader does: into `folder`, or with null each
   *  into its kind's own (pictures into `Images`, sounds into `Sounds`, videos into `Videos`, the rest onto the card's
   *  top). `files` in a browser, else those the host's dialog gave last (`pickCardFiles`). A file beside one of its name
   *  gets a number. Resolves with where they went, their paths from the card's top. Rejects with why, the card as it was.
   *  A browser's page changes the card's file in a files worker of its own, and the core puts it back where the card in the
   *  slot is still the one it read. */
  cardAdd(key: string, folder: PhoneFolder | null, files?: readonly File[]): Promise<readonly string[]>;
  /** Makes a folder `name` in `folder` of the memory card of a phone that does not run, as a card reader does (a browser's page
   *  as for `cardAdd`). Rejects with why, the card as it was. */
  cardFolder(key: string, folder: PhoneFolder, name: string): Promise<void>;
  /** Deletes files, and folders with all there is in them, of the memory card of a phone that does not run, as a card reader
   *  does, all of them or none (a browser's page as for `cardAdd`). Rejects with why, the card as it was. */
  cardDelete(key: string, files: readonly PhoneFile[], folders?: readonly PhoneFolder[]): Promise<void>;
  /** Waits until the running phone has written what it is writing to its memory and its card, so that it can be switched
   *  off with nothing cut short; a paused phone runs on for it. False: it still writes after a minute, or was paused
   *  meanwhile. */
  finishWriting(): Promise<boolean>;
  /** Opens the host's own file dialog (`host_dialogs`); what is picked is imported by its path, answered as the page's
   *  own picker's files are. */
  pick(what: PickFor, folder?: PhoneFolder): void;
  /** The folder of the running phone's that content dropped onto the host's window goes into from now on
   *  (`host_dialogs`); null: where the phone keeps its kind. `card`: everything dropped goes onto its memory card
   *  (`card_files`), which a phone takes its content by. */
  dropInto(folder: PhoneFolder | null, card?: boolean): void;
  /** Opens a phone instance's folder (`""`: the running phone's), or with `"data:"` the host's data folder, in the
   *  system's file manager (`host_files`). */
  openFolder(key: string): void;
  /** What the core keeps, by kind, and what no phone uses (*Storage…*). */
  storage(): Promise<StorageEvent>;
  /** Removes what no phone uses; resolves with what the core keeps after. */
  removeLeftovers(): Promise<StorageEvent>;
  /** Deletes everything the core keeps (every phone, flash image, skin and setting), refused while a phone runs (the
   *  answer's `busy`); resolves with what it keeps after. Rejects with nothing deleted while another tab of the browser
   *  has a phone open, naming each such phone. */
  clearData(): Promise<StorageEvent>;
  /** Clears the start-up cache (the translators' stores and the DSP programs' profiles: nothing of the person's;
   *  each phone's next start is slower), a running phone too (it runs on and writes its own again); resolves with
   *  what the core keeps after. */
  clearCache(): Promise<StorageEvent>;
  /** Closes the host's window (the desktop's), answering `close_asked` once the phone is stopped. An error where the
   *  host has no window. */
  closeWindow(): void;
  /** Holds the host window's close while the page finishes what a close would lose (a skin draft), or releases it. A
   *  close asked meanwhile comes as `close_asked`, even with no phone running; answer it with `closeWindow`. An error
   *  where the host has no window. */
  holdClose(hold: boolean): void;
  /** The host's cameras and microphones, by name (`host_capture`). */
  devices(): Promise<DevicesEvent>;
  /** The host camera the phone sees live, by name; null returns to its configured scene (`host_capture`; at start or
   *  while it runs, kept across phones). The status names it while the phone sees it. */
  hostCamera(name: string | null): void;
  /** The host microphone the phone hears live, by name; null returns to its configured sound (`host_capture`). */
  hostMic(name: string | null): void;
  /** Lines the running phone's camera shows on its test card while no live camera is attached (a host camera asked
   *  for, or refused); none: its own scene again. */
  cameraCard(lines: readonly string[]): void;
  /** What the running phone's camera sees when no live camera or card is shown: `pattern`, its moving test card, or
   *  `file`, the picture at `path` in storage. A picture that does not read gives a notice. */
  cameraSource(scene: "pattern" | "file", path?: string): void;
  /** Whether the status reports the running phone's camera and microphone use (`camera_in_use`, `mic_in_use`), so a
   *  source can be asked for when the phone needs it. */
  watchUses(on: boolean): void;
  /** Whether to send `camera_preview` events (RGB888 in base64, at most twice a second) of what the running phone's
   *  camera sees. */
  previewCamera(on: boolean): void;
  /** Keeps the DSP choice where the host keeps it (`host_dsp`); does nothing elsewhere. */
  keepDsp(dsp: DspMode): void;
  /** Makes a phone instance from a flash image with its name (made unique), options and DSP; resolves with its key once
   *  the library lists it, rejects with the core's words when refused. */
  makePhone(image: string, name: string, options: PhoneOptions, dsp: DspMode): Promise<string>;
  /** Changes a phone instance's name or DSP (the library follows). */
  editPhone(key: string, change: { name?: string; dsp?: DspMode }): void;
  /** Duplicates a phone instance (its memory, configuration and snapshots) under a new name; resolves with the copy's
   *  key. With one of its snapshots (its file), the copy has the memory in that snapshot in place of the phone's own,
   *  and no snapshots: what a snapshot of another version still gives (the `old_snapshot` state). */
  copyPhone(key: string, name: string, snapshot?: string): Promise<string>;
  /** A phone instance's snapshots, newest first (`""`: the running phone's). */
  snapshots(key: string): Promise<SnapshotsEvent>;
  /** Names or renames a snapshot (an empty name: none); a `snapshots` event follows. */
  nameSnapshot(key: string, file: string, name: string): void;
  /** Deletes a snapshot; a `snapshots` event follows. */
  removeSnapshot(key: string, file: string): void;
  /** Opens a phone's own files (*Phone content*, `phone_files`; `""`: the running phone's, which is then followed): the
   *  listing comes as `files` events until `closeFiles`, first as being read. Asked again, it comes again. */
  openFiles(key: string): void;
  /** Reads a phone's files again now (*Refresh*); the listing comes as a `files` event. */
  refreshFiles(key: string): void;
  /** Closes a phone's files. A save of them under way goes on. */
  closeFiles(key: string): void;
  /** Stops the save or export of a phone's files under way; its promise resolves as `cancelled`. */
  cancelFiles(key: string): void;
  /** A file's bytes for a thumbnail or a preview, at most its first `max`, with its media type; rejects with the reason.
   *  The phone's files must be open. */
  fileBytes(key: string, id: string, max?: number): Promise<Blob>;
  /** A file's picture decoded by the host, for the kinds the page has no decoder for (an animated GIF, a wireless bitmap):
   *  its facts and its frames' pixels as `ngfxe_media_image`'s `Picture::pack` writes them. Rejects with a word: `kind`
   *  (also where the host decodes none: a browser), `too-large`, `damaged`; or with why the file could not be had. */
  filePicture(key: string, id: string): Promise<Blob>;
  /** Saves files of a phone, as `files_saving` events tell: in a browser a `download` (a file as it is, several as one
   *  zip); on a host with its own dialogs, where the person says. Resolves with what was written and what was left out
   *  with why; rejects only where nothing was tried. `ids`: files, multimedia messages (each into a folder of its own) and
   *  their parts; `personal`: a list or some messages that `readPersonal` gave, beside them, contacts with messages or
   *  calls for the names alone. */
  saveFiles(key: string, ids: readonly string[], personal?: PersonalData): Promise<FilesSaved>;
  /** Lets files the running phone sent go (the `received` event's, which follows); one that is coming stays. `fileBytes`,
   *  `filePicture` and `saveFiles` take them by their ids too, with no key. */
  clearReceived(ids: readonly string[]): void;
  /** The wireless headset beside the running phone (one whose face has `bluetooth`) comes near it, goes, or has its button
   *  pressed; `headset` events say how it stands. A phone just opened has none near it. */
  headset(cmd: HeadsetCmd): void;
  /** *Export all content…*: a phone's files of the kinds given with a README, in the phone's own folders; resolves as
   *  `saveFiles` does. The files need not be open. */
  exportFiles(key: string, what: FilesExport): Promise<FilesSaved>;
  /** Reads lists of the running phone's personal data over its cable (its contacts, its text messages, its calendar with
   *  the to-do list and the notes, its calls), one after another between the installs. The contacts of a phone that such
   *  a question can restart are read from its memory instead. `personal` events say how far each
   *  is and `personal_found` events carry them as they come; resolves with all of them once they are read, and rejects
   *  with the reason when one cannot be, or with an `AbortError` when they were stopped. Nothing on the phone changes. The
   *  core keeps none of it: drop it when the phone goes back to a snapshot or stops. */
  readPersonal(lists: readonly PersonalList[]): Promise<PersonalData>;
  /** Stops those reads. */
  stopPersonal(): void;
  /** Has the running phone delete files of its Gallery and Java apps, as a PC asks it over the cable (a listing's `files`
   *  and `apps`; one without `held` cannot be deleted and is passed over). The phone asks nobody: ask the person first. Each
   *  is compared with what was listed, and another in its place is left alone. An app goes with all its files, what it saved
   *  too, and counts as one. `files_deleting` events say how far it is. Resolves with what became of them, why it ended early
   *  too; the listing follows. One delete at a time. On a phone that shows its drives over a link, `folders` go too: each
   *  with every folder in it named here and every file in them among `files`; one that holds anything else is left whole. */
  deleteFiles(files: readonly (PhoneFile | PhoneApp)[], folders?: readonly PhoneFolder[]): Promise<FilesDeleted>;
  /** Makes a folder `name` in the folder `into` of the running phone, where it shows its drives over a link. Resolves with
   *  its path, or why it was not made; the listing follows. */
  makeFolder(into: PhoneFolder, name: string): Promise<FolderMade>;
  /** Stops the delete; the files before it stay deleted, and an app that was begun is finished. */
  stopDelete(): void;
  /** Synchronises the running phone's contacts and calendar with what its operator's Sync service keeps (the `sync`
   *  event's), over a cable, infrared or Bluetooth as a PC does: for a phone whose face has `sync_way`, or `over` one of
   *  its `sync_also`. `pc_sync` events say how it goes, and a `sync` event what it changed. One at a time. At the stage `needs_restart` nothing began: once the person
   *  agrees, asked for with `restart`, the phone gets what it lacks and switches itself off (`restarting`); switch it on,
   *  and ask again without it. `air`: the phone's own Sync program is to do it, over the network (a face whose `sync` is
   *  `sent_alone`): the phone is only made ready for the settings, in the same steps, and at the stage `ready` they can be
   *  sent. */
  synchronise(how?: { restart?: boolean; air?: boolean; over?: Via }): void;
  /** Stops it. Nothing is lost or doubled: the next one compares everything. */
  stopSynchronise(): void;
  /** The firmware this ngfxe runs and builds, per model and hardware revision: the factory's own table, with the
   *  models of the families the page offers (`CoreOptions.families`) where the host does not list them. */
  firmware(): Promise<Support>;
  /** Identifies files offered for a build (`build_images`): the page's files (a picked or dropped folder's
   *  `ImportFile`s count as one set), or the host's paths; `product`: the model they are offered for, where the page
   *  names one (a family's model's files go to its own factory). */
  firmwareFiles(files: Iterable<File | ImportFile> | readonly string[], product?: string): Promise<FirmwareFile[]>;
  /** The variants a build of files identified before offers (`build_images`): their package's table, or the packs
   *  among loose files, with the reference variant marked; none, with the reason, when the files hold neither. */
  firmwareVariants(build: string, paths: readonly string[]): Promise<FirmwareVariantsEvent>;
  /** Builds a flash image from files identified before (`build_images`), its variant by slug (none: the reference
   *  variant). Progress arrives as `build` events; resolves with the image's key, rejects with the reason (an
   *  `AbortError` when cancelled). */
  buildImage(build: string, paths: readonly string[], variant?: string): Promise<string>;
  /** Cancels a build. */
  cancelBuild(build: string): void;
  /** Files identified before are shown for a build no more: a host whose picker copied them deletes its copies, once no
   *  build reads them. */
  letGoFirmware(paths: readonly string[]): void;
  /** Starts a phone instance with its options, from its kept state (default) or a snapshot, with the core's DSP
   *  (`dsp`); resolves with its face once it runs, rejects with the refusal's lines (at once when the core is gone).
   *  `fast`: it starts as fast as the host can while it makes no sound, then goes at a phone's own speed; undefined:
   *  nobody chose, and its face says (`abilities.long_start_s`). `left`: how the phone was, where this start goes on from
   *  it with nobody touching it; left out, it starts from switched off.
   *  A key pressed from the call on is that phone's (`keyboard`): it waits until the phone runs. */
  open(key: string, options: PhoneOptions, from?: RestartFrom, fast?: boolean, left?: PhoneLeft): Promise<Face>;
  /** Keeps options changed while a phone instance runs (its look, say) as its options, without changing the running
   *  phone; `refresh()` lists them. */
  remember(key: string, options: PhoneOptions): void;
  /** Draws one of the phone's displays into this canvas, whose control goes to the core (attach a canvas once): the
   *  main one, or `options.display`. A display's next canvas takes the place of the one before. */
  attachDisplay(canvas: HTMLCanvasElement, options?: DisplayOptions): void;
  /** Changes how an attached display draws, its scale or dimming. */
  setDisplay(options: DisplayOptions): void;
  /** Plays the phone's sound through `context`: loads the worklet, connects a node to `destination` (default the
   *  context's) and gives its port to the core. `queueMs`: the sound queued after a silence (0 off, 400, 800, 1500,
   *  2000); `motor`: the model the node's second output follows (./motor.ts, `MOTOR_OUTPUT`); `floorMs`: what a key
   *  leaves queued of a held cushion (a run's own setting; left out, the target: the key's sound at once); `adaptive`:
   *  the queue adaptive (`setAudioQueue`). Resume the context from a user gesture. */
  attachAudio(
    context: AudioContext,
    destination?: AudioNode,
    queueMs?: number,
    motor?: MotorModel,
    floorMs?: number,
    adaptive?: boolean,
  ): Promise<AudioWorkletNode>;
  /** Calls `f` with each vibra state as its sample reaches the output (`at`, `performance.now()` ms; ./motor.ts): the
   *  current state first, then `null` once the sound stops carrying it (paused, full speed, closed, the sink replaced).
   *  Not called where the page plays none of the core's sound (a host that plays it, the mock). Returns an unsubscribe
   *  function. */
  onVibraHeard(f: (e: VibraHeard | null) => void): () => void;
  /** Calls `f` when the queued vibra-on count changes (`VibraAhead`): up when the core sends an on, so what follows the
   *  motor can be ready before its sound plays; down when its sample plays. The current count first if not 0; `null`
   *  once the sound stops carrying the vibra. Returns an unsubscribe function. */
  onVibraAhead(f: (e: VibraAhead | null) => void): () => void;
  /** Sets the sound queued after a silence, ms (0 off, 400, 800, 1500, 2000); a host that plays the sound itself keeps
   *  it (`host_audio`: `audio.toml`, reported in `ready.audio_queue`). A key's own sounds are never delayed, beyond
   *  what a run's `floorMs` keeps queued at a key (left out: the target). `adaptive`: the sound at once, in step with
   *  the picture, until a slowdown arms the queue (`ms` long), let go again once the machine keeps up. */
  setAudioQueue(ms: number, floorMs?: number, adaptive?: boolean): void;
  /** Attaches a live camera: a `getUserMedia` stream (read through `MediaStreamTrackProcessor`, else a muted
   *  `<video>`) or a `CameraSource`. When the phone's camera has taken the last frame, the core asks for the newest
   *  (`need_frame`), at most 15 a second. One at a time, kept across phones; `status.live_camera` names it while the
   *  phone sees it. */
  attachCamera(source: MediaStream | CameraSource, options?: LiveOptions): Promise<LiveSource>;
  /** Attaches a live microphone: a `getUserMedia` stream through the `ngfxe-mic` AudioWorklet, whose port goes to the
   *  core (the sound never crosses the page), or a `MicSource`. One at a time, kept across phones; `status.live_mic`
   *  names it. */
  attachMic(source: MediaStream | MicSource, options?: MicOptions): Promise<LiveSource>;
  /** Handles a PC key edge, sending the phone's commands, and returns what the page does with the event: `prevent` its
   *  default (a bound key, a shortcut), and the `shortcut` it is (also emitted as `shortcut`). */
  keyboard(key: KeyInput): KeyVerdict;
  /** Listens for keys on `target` (the display, the page) and for blur and visibility changes; returns a function
   *  that removes the listeners. */
  attachKeyboard(target: EventTarget, options?: KeyboardOptions): () => void;
  /** The page lost the keyboard: every held phone key goes up. */
  focusLost(): void;
  /** A pointer pressed (down) or released (up) a drawn key, by face index or name. An up names the key its press went
   *  to, so a key two pointers hold stays down until both release; an up naming no key releases every key a pointer
   *  holds. */
  pressKey(key: number | string, down: boolean): void;
  /** A command for the running phone (pause, resume, full speed, snapshots, a screenshot, plugs, power …). */
  command(c: PhoneCommand): void;
  /** Does what a shortcut does where the core can (power, pause, speed, hangup, save, load-last, screenshot,
   *  keymap-reload); false for the app's own (sms, call, load, keymap, zoom-in, zoom-out, zoom-fit, close). */
  runShortcut(name: ShortcutName): boolean;
  /** Writes `keymap.ini` (the web's key map); resolves with the bindings, whose `errors` say why a map was refused
   *  (the previous one stays). */
  writeKeymap(text: string): Promise<KeyBindings>;
  /** Checks a key map's text without writing or using it (an editor as the text changes): the bindings it would make,
   *  against the running phone's keys if one runs, with its `errors` (any would refuse it) and `notes`. Answers come
   *  in the order asked. */
  checkKeymap(text: string): Promise<KeyBindings>;
  /** The key map's text as stored; null until the core has sent it. */
  keymapText(): string | null;
  /** A measurement: a session run unpaced to a step count, given the image (and the snapshot, camera picture and
   *  translators' store the request names) as bytes or blobs. */
  probe(request: ProbeRequest, image: Blob | ArrayBuffer | Uint8Array, more?: ProbeFiles): Promise<ProbeAnswer>;
  /** A stored file's size and SHA-256 (tests). */
  hash(path: string): Promise<HashResult>;
  /** A picture of an imported skin, checked by the core against its manifest: its bytes, or rejects with the reason.
   *  A built-in skin's pictures are beside the page (`skinImageUrl`). With `draft`, a draft's new picture as kept. */
  skinFile(id: string, file: string, draft?: boolean): Promise<Blob>;
  /** Asks for the person's skin library again (`skin_library`, which also follows every change). */
  skinList(): void;
  /** Exports a skin as `<id>.ngfxe-skin`, the zip `ngfxe-skin` makes of it as stored or as a built-in one ships: a
   *  `download` in a browser, written where the desktop's save dialog says (`saved`) there. A built-in skin's files
   *  travel along (`files`) where the host takes the page's files; the desktop reads its embedded copy. */
  skinExport(id: string, more?: Pick<SkinDuplicateMore, "files">): void;
  /** Copies a skin as one of the person's own under `id` and `title`; resolves with the core's answer (`skin_saved`).
   *  A built-in skin's files travel along where the host takes the page's files; the desktop reads its embedded copy. */
  skinDuplicate(from: string, id: string, title: string, more?: SkinDuplicateMore): Promise<SkinSaved>;
  /** Changes an imported skin's title, keeping its id and files; resolves with the core's answer (`skin_saved`). */
  skinRename(id: string, title: string): Promise<SkinSaved>;
  /** Discards a skin draft (the library follows). */
  skinDiscardDraft(id: string): void;
  /** Keeps a skin draft under `id` (the skin's, or an unsaved copy's) with its new pictures and copies, replacing the
   *  previous draft; resolves with `skin_draft_kept`. Rejects with the core's words when it is not kept, leaving the
   *  previous draft. */
  skinKeepDraft(id: string, draft: SkinDraftKeep): Promise<SkinDraftKept>;
  /** Reads a skin draft back (`skin_draft_read`); its new pictures come through `skinFile` with `draft`. Rejects with
   *  the core's words when there is none or it does not read. */
  skinReadDraft(id: string): Promise<SkinDraftRead>;
  /** Opens a skin for the editor (`skin_doc`): a built-in one from the core's copy, else an imported one, whose
   *  pictures come through `skinFile`. Rejects with the core's words when no skin has that id. */
  skinOpen(id: string): Promise<SkinDoc>;
  /** Saves an imported skin with the manifest an editor kept, against the version it opened, with the pictures and
   *  copies in `more`; resolves with `skin_saved` (its new `version`). Checked whole first: on a refusal it rejects
   *  with the core's words and writes nothing. */
  skinSave(id: string, manifest: string, more?: SkinSaveFiles): Promise<SkinSaved>;
  /** Saves a skin as a copy with the manifest an editor kept, its id and title the copy's; resolves with `skin_saved`.
   *  A built-in skin's files travel along where the host takes the page's files (`more.builtIn`); one of the person's
   *  own skins with the copy's id is replaced only with `more.replace`. On a refusal it rejects with the core's words
   *  and writes nothing. */
  skinSaveCopy(from: string, manifest: string, more?: SkinSaveCopyMore): Promise<SkinSaved>;
  /** Makes a new skin of the person's own from a manifest the page made, with the pictures it names (`files`, by
   *  name); resolves with `skin_saved` (its id and version). Checked whole first: on a refusal (an id of a built-in
   *  skin or of one of the person's own, a picture missing, a check error) it rejects with the core's words and writes
   *  nothing. */
  skinNew(manifest: string, files?: { name: string; file: Blob }[]): Promise<SkinSaved>;
  /** Checks a skin's manifest as an editor keeps it, without writing or using it (`skin_checked`): its findings, and
   *  each picture view's rows against the face of `board` (else chosen as `Command::SkinCheck` says). Rejects with the
   *  core's words when `board` is not registered. */
  skinCheck(manifest: string, board?: string): Promise<SkinChecked>;
  /** Imports outlines from an SVG drawing into one view of a manifest as an editor keeps it
   *  (`docs/formats/skin.md#outlines-from-svg`): shapes named by the face's names (`key-5`, `screen-main` …) replace
   *  the view's outlines. `view` is `<look>/<side>` or `<look>/<side>@<pose>`; `size` is the picture's size in pixels,
   *  which the drawing's units must match. Nothing is written or used: resolves with the manifest after the import and
   *  a row per shape and item (`skin_svg_imported`); rejects with the core's words when no import can be made. */
  skinImportSvg(
    manifest: string,
    view: string,
    svg: string,
    size: [number, number],
    board?: string,
  ): Promise<SkinSvgImported>;
  /** Exports one view's outlines as an SVG drawing sized to its picture (`size`, pixels), each item a shape named as
   *  the import reads it; resolves with the drawing and the items left out (`skin_svg_exported`). Rejects with the
   *  core's words for a manifest that does not read or a view it lacks. */
  skinExportSvg(manifest: string, view: string, size: [number, number]): Promise<SkinSvgExported>;
  /** The pre-built images' offer (`docs/formats/images-manifest.md`) from the registry at `server`, else the `images`
   *  option, else this origin's `/images/`. On a host that keeps the registries itself (`image_server`), the host's
   *  when `server` is left out; a given one is kept as the host's. The core has no built-in registry. Resolves with the
   *  offer (`error` says why one did not load); each row says what storage holds of it. */
  catalog(server?: string): Promise<ImageOffer>;
  /** Changes the registries' settings on a host that keeps them (`image_server`: the desktop's; ngfxe's registry is off
   *  until turned on); the host keeps them and reads the offer again. Resolves with the offer, which lists the
   *  registries (all off: nothing is asked and the offer is `off`). */
  imageSource?(settings: ImagesSettings): Promise<ImageOffer>;
  /** Downloads an image of the last offer into storage, every byte checked by its SHA-256 before use; a broken
   *  download resumes. Progress arrives as `image` events; resolves with the new flash image's key (for `open`),
   *  rejects when it fails or is cancelled. */
  fetchImage(id: string, options?: FetchImageOptions): Promise<string>;
  /** Cancels an image's download (`fetchImage` rejects; the partial file stays and the next fetch resumes it). */
  cancelImage(id: string): void;
  /** Installs content on the running phone as a PC does over its cable: a Java app (a JAR, with or without its JAD), a
   *  picture, a tone, a card. Each is checked against the build's content caps, queued, and sent by the browser's
   *  virtual PC (its own module, loaded the first time) over the phone's link. The queue arrives as `content` events.
   *  With `folder` (a listing's `folders`), a picture or a sound goes into it, over the cable; anything else goes where
   *  the phone keeps its kind. */
  install(files: FileList | Iterable<InstallFile>, folder?: PhoneFolder): void;
  /** Changes the install queue: another route for an item, an item sent again or removed, the finished cleared. */
  queue(cmd: QueueCmd): void;
  /** The install queue as the latest `content` event had it; null before any. */
  readonly content: ContentView | null;
  /** Asks the browser to keep this origin's storage (`navigator.storage.persist()`); null where it cannot say. A
   *  browser may ask the person first (Firefox's prompt) and answer only once they do. */
  persist(): Promise<boolean | null>;
  /** Whether the browser keeps this origin's storage now (`navigator.storage.persisted()`, which never asks the
   *  person); null where it cannot say. */
  persisted(): Promise<boolean | null>;
  /** Calls `cb` with every event named `type`; returns a function that removes it. */
  on<K extends CoreEventName>(type: K, cb: (e: CoreEvents[K]) => void): () => void;
  /** Closes the running phone, keeping its state. */
  close(): void;
  /** Ends the core: its worker terminated and every listener removed. */
  dispose(): void;
}

/** The files a probe's request names besides its image. */
export interface ProbeFiles {
  /** `request.snapshot`'s bytes. */
  snapshot?: Blob | ArrayBuffer | Uint8Array;
  /** `request.camera`'s picture. */
  scene?: Blob | ArrayBuffer | Uint8Array;
  /** The die's other media, in `request.media`'s order. */
  media?: (Blob | ArrayBuffer | Uint8Array)[];
  /** `request.store`'s bytes: a translators' store an earlier probe kept (`ProbeAnswer.kept_store`). */
  store?: Blob | ArrayBuffer | Uint8Array;
}

/** What a probe came to, and the translators' store it kept where its request kept one (`keep_store`), which travels
 *  beside the answer. */
export interface ProbeAnswer extends ProbeResult {
  /** The store kept (`store_bytes` long): for a later probe's `ProbeFiles.store`. */
  kept_store?: Blob;
}

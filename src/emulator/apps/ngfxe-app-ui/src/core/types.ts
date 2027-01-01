// SPDX-License-Identifier: MPL-2.0
// The app's view of the core. The machine, its display and its sound run in the web core (`@ngfxe/core`); the app is
// the rest. The app reaches a core only through the `Core` interface below, the machine's (`./wasm.ts`: `@ngfxe/core`'s
// client or its mock, adapted) or this package's demo core (`./mock.ts`), so components never see which.
//
// The data types are the protocol's, generated from the Rust (`ngfxe_app_proto::protocol`) into `@ngfxe/core`:
// snake_case fields, lowercase variants, `{ cmd: … }` phone commands. The app adds only its own: the key map as the
// help shows it, the menus' shortcuts, a download, the core's description of itself.

import type {
  ContentView,
  DragGuess,
  FilesDeleted,
  FolderHeld,
  FolderMade,
  FilesDeleting,
  FilesExport,
  FilesSaved,
  FilesSaving,
  FilesView,
  HeadsetCmd,
  HeadsetView,
  ImageTransfer,
  KeyInput as CoreKeyInput,
  LiveRight,
  Model,
  NgfxeCore,
  PersonalData,
  PersonalFound,
  PersonalList,
  PersonalView,
  PhoneApp,
  PhoneFile,
  PhoneFolder,
  ProbeFiles,
  ProbeRequest,
  ProbeResult,
  ReceivedView,
  RelayHealth,
  SkinRect,
  StorageUse,
  MadeCard,
  NewMemoryCard,
  Via,
} from "@ngfxe/core";
import type { Decoder, FileView } from "@ngfxe/preview";

export type {
  CardFrom,
  CardSlot,
  MadeCard,
  NewMemoryCard,
  BatteryChoice,
  BuildProgress,
  BuildSupport,
  Calendar,
  CalendarEvent,
  Call,
  LiveRight,
  Contact,
  ContactNumberKind,
  MessagePicture,
  MultimediaMessage,
  MultimediaPart,
  NoSim,
  Personal,
  PersonalData,
  PersonalFound,
  PersonalKept,
  PersonalList,
  PersonalRow,
  PersonalView,
  TextMessage,
  BuzzerChoice,
  DieSupport,
  DriveFile,
  DriveList,
  DriveName,
  DriveView,
  EarlierRun,
  ConfigApplies,
  ConfigGroup,
  ConfigItem,
  ConfigKind,
  ContentChoice,
  FileFrom,
  FileGroup,
  FileKind,
  FileRole,
  FilesDeleted,
  FilesDeleting,
  FolderMade,
  FilesExport,
  FilesSaved,
  FilesSaving,
  FilesView,
  FirmwareFile,
  EngineFiles,
  FlashMember,
  FormSupport,
  ImageCard,
  ImageRefusal,
  ImportReport,
  LeftOut,
  ImageSource,
  ImageVariant,
  ModelSupport,
  OfferKind,
  OfferLanguage,
  OfferRow,
  Trial,
  VariantOffer,
  VibraAhead,
  VibraHeard,
  PackageFile,
  PhoneApp,
  PhoneCard,
  PhoneFile,
  PhoneFolder,
  FolderHeld,
  RevisionSupport,
  Space,
  SnapshotInfo,
  Support,
  PcSync,
  SyncCounts,
  SyncKept,
  SyncStage,
  Capability,
  CallView,
  CameraChoice,
  ImageOffer,
  ImagesSettings,
  ImageOfferAction,
  ImageOfferGroup,
  ImageOfferRow,
  RegistryChange,
  RegistryRow,
  ContentView,
  HeadsetCmd,
  HeadsetView,
  ImageTransfer,
  ItemView,
  ReceivedFile,
  ReceivedView,
  Face,
  ImportFor,
  InternetView,
  LinkStatus,
  LinkView,
  LinksView,
  KeyFunction,
  KeyKind,
  KeyMark,
  KeyPlace,
  Look,
  MailFile,
  MmsPartView,
  NetView,
  Notice,
  OldSnapshot,
  Panel,
  PhoneCommand,
  PhoneLeft,
  PhoneOptions,
  PhoneState,
  PhoneStatus,
  PickFor,
  PowerKey,
  FaceAccessory,
  FaceConnector,
  FaceDisplay,
  FaceEdge,
  DrawnLight,
  FaceLight,
  FacePose,
  FaceLightKind,
  FaceSensor,
  LightLevel,
  LightsReport,
  ProbeFiles,
  ProbeRequest,
  ProbeResult,
  QueueCmd,
  RefusedBy,
  RelayHealth,
  RestartFrom,
  RouteView,
  SimChoice,
  SimHolder,
  Skin,
  SkinCap,
  SkinFormat,
  SkinKey,
  SkinKind,
  SkinLight,
  SkinOutline,
  SkinPicture,
  SkinRect,
  SkinSide,
  SkinView,
  Stage,
  Unavailable,
  Via,
  DspMode,
} from "@ngfxe/core";

import type {
  BuildProgress,
  Capability,
  Face,
  LightsReport,
  FirmwareFile,
  ImportFor,
  ImportReport,
  MailFile,
  MmsPartView,
  Notice,
  PhoneCommand,
  PhoneState,
  PhoneStatus,
  ShortcutName,
  Skin,
  SkinFileCopy,
  SkinLibrary,
  SkinPackage,
  SkinPicture,
  SkinSaveFiles,
  SkinSaved,
  SnapshotInfo,
  PcSync,
  SyncCounts,
  SyncKept,
  SyncStage,
  Unavailable,
  DspMode,
} from "@ngfxe/core";

/** A package opened for the editor (`Core.skinOpen`): the manifest's canonical text from the core (the page parses it;
 *  only the core checks and writes packages), each picture's URL by its file, and which pictures are built-in. Built-in
 *  is judged by bytes, so a duplicate's pictures count too; their credit, licence and terms stay as their publisher
 *  gave them. */
export interface SkinOpened {
  manifest: string;
  pictures: Readonly<Record<string, string>>;
  builtin: readonly string[];
}

/** A skin draft read back for the editor (`Core.skinReadDraft`): what it edits, when it was kept (ms since 1970), its
 *  document (the manifest's JSON text as kept, unchecked), the editor's own block (JSON text, or null), each new
 *  picture's URL by its file, and its copies (each a new name for a file the package or the draft has). */
export interface SkinDraftOpened {
  id: string;
  package: string;
  changed: number;
  manifest: string;
  editor: string | null;
  pictures: Readonly<Record<string, string>>;
  copies: readonly SkinFileCopy[];
}

/** The variants a build of the files given offers: the protocol's `firmware_variants` event's fields. */
export interface Variants {
  build: string;
  entries: import("@ngfxe/core").VariantOffer[];
  why?: string;
}

/** A file's kind as the previews know it. */
export type FileKindShown = FileView["kind"];

/** The host's cameras and microphones (`host_capture`), by name. */
export interface HostDevices {
  cameras: string[];
  mics: string[];
  /** Why a list could not be had. */
  error: string | null;
}

/** The launcher's model, whole (the protocol's `Model`). */
export type Library = Model;

/** A PC key edge as the page saw it (`KeyboardEvent.code`, down or up, `.repeat`). `textFocus`: another part of the
 *  page has the keyboard, so a press is not the phone's (its release still is) and the shortcuts are asked. */
export type KeyInput = CoreKeyInput;

/** What the core made of a key edge (the protocol's `KeyVerdict`, less the commands it already sent). */
export interface KeyVerdict {
  /** Keep the key from the browser (`preventDefault()`): a shortcut, or a key the map binds. */
  prevent: boolean;
  /** The window shortcut it is, by name (for the app to run). */
  shortcut: string | null;
  /** The character it types, where the phone's keyboard lacks it, and the letter the phone types in its stead (another
   *  alphabet's: the one at its place), or nothing. */
  lacks?: string | undefined;
  instead?: string | undefined;
}

/** A file handed to the core with its path relative to what was picked or dropped (a folder's files keep theirs). */
export interface ImportFile {
  file: File;
  path: string;
}

/** A file the core made for the person: a screenshot, a snapshot, an exported phone. */
export interface Download {
  name: string;
  blob: Blob;
}

/** What is in front of the running phone's camera, small (the protocol's `camera_preview`). */
export interface CameraPreview {
  width: number;
  height: number;
  /** `width × height` pixels, RGB888, in base64. */
  rgb: string;
}

/** A multimedia message the phone sent (the protocol's `mms_sent`): the MMSC's number for it, its recipients as the
 *  phone addressed them, its subject, the folder the core wrote its parts to (for people), and its parts in order: a
 *  text's words, a picture as a `data:` URL. */
export interface MmsSent {
  id: number;
  to: string[];
  subject: string;
  folder: string;
  parts: MmsPartView[];
}

/** An e-mail the phone sent (the protocol's `mail_sent`): the mail service's number for it, its recipients' addresses,
 *  its subject and text, the folder the core wrote it to (for people), and its files, each a `data:` URL. */
export interface MailSent {
  id: number;
  to: string[];
  subject: string;
  text: string;
  folder: string;
  files: MailFile[];
}

/** What the operator's Sync service tells (the protocol's `sync`): how the phone's last synchronisation went, and what
 *  the service keeps, where that may have changed. */
export interface SyncTold {
  stage: SyncStage;
  counts: SyncCounts[];
  kept: SyncKept | null;
}

/** The phone's command that puts an e-mail into its mailbox (`mail_in`). */
export type MailIn = Extract<PhoneCommand, { cmd: "mail_in" }>;

/** The phone's command that sends it a multimedia message (`mms_in`). */
export type MmsIn = Extract<PhoneCommand, { cmd: "mms_in" }>;

/** The window's commands, by their `[shortcuts.web]` names: the menus' and the shortcuts'. The app runs them. They are
 *  the core's shortcut names (`SHORTCUT_NAMES`, generated from `ngfxe_app_model::shortcuts::ShortcutCmd`). */
export type WindowCommand = ShortcutName;

/** A window command's shortcuts, as the menus show them. */
export interface ShortcutInfo {
  command: WindowCommand;
  /** Its keys, for people (`Alt+Shift+T`), the first the menus show. */
  keys: string[];
  /** What it does. */
  what: string;
}

/** The key map in use and its words (the Keyboard map page). */
export interface KeymapInfo {
  /** Where it is kept, for people. */
  path: string;
  /** Its text (`keymap.ini`: the built-in map with the web's `[keys.web]` and `[shortcuts.web]`, or the person's). */
  text: string;
  /** The errors of the last read, when it was refused (the map in use is the one before). */
  errors: string[];
  notes: string[];
  /** Each phone key's PC keys, for people (`5`, `Numpad5`), by the phone key's name. */
  bindings: Record<string, string[]>;
  /** How many PC keys the map binds. */
  bound: number;
}

/** A key-map text checked (the editor's live check). */
export interface KeymapCheck {
  errors: string[];
  notes: string[];
  bound: number;
}

/** A live camera or microphone given to the core: the browser's own, through `getUserMedia`. */
export interface LiveAttached {
  /** Its name (the track's label), as the phone's status names it while the phone has it. */
  readonly name: string;
  /** How it runs (a camera's size and rate, a microphone's), for the phone bar's LIVE pill. */
  readonly description: string;
  /** Takes it back: the phone's camera sees its options' scene again, the microphone hears its options' sound. */
  detach(): void;
  /** Resolves, with why, once the core no longer has it (taken back, replaced, its stream ended, the core ended). */
  readonly ended: Promise<string>;
}

/** What the core says of itself once it is ready. */
export interface CoreInfo {
  /** `wasm` (the machine), `mock` (`@ngfxe/core`'s mock: no machine) or `demo` (this package's made-up library). */
  kind: "wasm" | "mock" | "demo";
  /** Where the phones are kept (`OPFS`, `IndexedDB`, …). */
  storage: string;
  /** Whether the browser promised to keep the page's storage: its word as the core starts
   *  (`navigator.storage.persisted()`), then its answer to `askStorage` (null: a host that keeps its own files, or no
   *  word). */
  persisted: boolean | null;
  /** Where the host links' WebSockets go. */
  links: string;
  /** The core dims the screen itself as its light goes (else the page lays a veil over it). */
  dims: boolean;
  /** Lines for the About dialog (the build, the audio, the storage). */
  about: string[];
  /** What the core's host can do (the page's sound or the host's, the page's camera, downloads, the pre-built images,
   *  installing content …): the app shows what the host has, never asking which host it is. */
  capabilities: readonly Capability[];
  /** What the host could do but cannot now, and why (the internet through this computer without a relay, or without the
   *  site's access code): the app shows the option disabled with the reason. */
  unavailable: readonly Unavailable[];
  /** How much sound the host queues before it plays, milliseconds, or "adaptive" (`host_audio`: the desktop's
   *  `audio.toml`); null where the page keeps its own (per browser). */
  audioQueue: number | "adaptive" | null;
  /** The phone that ran when the program was ended without closing it, by its card's key: it goes on from the moment it
   *  was left in as the page starts (null: none, or a host that keeps no such moment). */
  left: string | null;
}

/** The rewind ring's capture a failure left in the phone's folder, and the failure. */
export interface FailureCapture {
  /** The step it was taken at. */
  step: number;
  /** Its file. */
  path: string;
  /** The step the phone failed at. */
  failed: number;
  /** What failed, as the log names it (`reset 0x1A`, `data abort`). */
  what: string;
  /** How long before the failure it was taken, by the phone's clock, ms. */
  before_ms: number;
}

/** What the core tells the app, by event name. */
export interface CoreEvents {
  /** The launcher's model changed. */
  library: Library;
  /** What an import did. */
  report: ImportReport;
  /** A phone is starting: its face and its folder, for people. */
  opened: { face: Face; folder: string };
  status: PhoneStatus;
  /** The phone's lights while they change: each of the face's lights, in order, over the window since the last report
   *  (its level now, its highest, its mean), at most every 20 ms of host time. */
  lights: LightsReport;
  state: PhoneState;
  notice: Notice;
  /** Lines the session printed. */
  log: string[];
  /** The rewind ring's capture a failure left in the folder. */
  rewind: FailureCapture;
  /** A file for the person (a screenshot, a snapshot, an exported phone). */
  download: Download;
  /** A multimedia message the phone sent: its parts are in the phone's folder too. */
  mmsSent: MmsSent;
  mailSent: MailSent;
  sync: SyncTold;
  /** How a synchronisation with the computer goes (`Core.synchronise`). */
  pcSync: PcSync;
  /** What is in front of the running phone's camera, small, while previews are wanted (`previewCamera`): `width ×
   *  height` pixels, RGB888 in base64. */
  cameraPreview: CameraPreview;
  /** The system asks the person whether the app may use the host's camera or microphone, or has their answer
   *  (`host_asks`). */
  liveRight: { device: "camera" | "mic"; right: LiveRight };
  /** A picker's file taken into storage (a camera picture, a WAV): what for, and where it is now. */
  imported: { purpose: ImportFor; path: string };
  /** The key map in use changed (read again, saved, refused). */
  keymap: KeymapInfo;
  /** The core stopped (its worker failed or trapped): why. A new `open` starts it again. */
  dead: string;
  /** A pre-built image's download: its progress, then its end. */
  image: { id: string; transfer: ImageTransfer };
  /** The install queue changed: each item's route, where it stands, the phone's words. */
  content: ContentView;
  /** What the running phone sent to the PC changed: a file comes, is here, broke off or was cleared; first sent, empty,
   *  once the PC listens to the phone. */
  received: ReceivedView;
  /** The wireless headset beside the running phone came, went, or the phone took it up or let it go. */
  headset: HeadsetView;
  /** Files dragged over the host's window (the desktop's shell, whose own drop handling hides the page's drag events):
   *  what their drop would do, or null once they left or were dropped. */
  drag: DragGuess | null;
  /** Files dropped onto the host's window for the memory card, kept by the host for `cardAdd`: the card's folder shown,
   *  or null, each where the phones keep its kind. */
  cardFiles: { folder: FolderHeld | null };
  /** The host's window was asked to close while a phone runs (the desktop's close button): the app asks as Stop asks,
   *  and closes the window (`closeWindow`) once the phone has stopped. */
  closeAsked: null;
  /** A phone made (`makePhone`, `copyPhone`): its key, once the library lists it. */
  made: { key: string };
  /** A phone's snapshots, newest first (asked for, or after one was saved, named or deleted). */
  snapshots: { key: string; list: SnapshotInfo[] };
  /** A firmware image's build: its progress, then its end. */
  build: { build: string; progress: BuildProgress };
  /** Files offered for a build, identified (a host's own dialog's: `pick("firmware")`). */
  offered: FirmwareFile[];
  /** The way to the site's gateway changed (the web core's alone). */
  gateway: GatewayView;
  /** The browser's database, where a browser without file storage keeps the phones, has fallen silent (true: what the
   *  core asked of it waits, and nothing was answered for 15 seconds), or answers again (false). The web core's alone;
   *  it may come before the core is ready. */
  storageSilent: boolean;
  /** A phone's own files, while they are open (`Core.openFiles`): as they are read, and whenever they change. */
  files: FilesView;
  /** A save or an export of a phone's files under way. */
  filesSaving: FilesSaving;
  /** A delete of the running phone's files that waits or is under way. */
  filesDeleting: FilesDeleting;
  /** How far the reads of the running phone's personal data are (`Core.readPersonal`), and a list of it once read. */
  personal: PersonalView;
  personalFound: PersonalFound;
  /** The person's skins: after the core is ready and after every change (an import, a deletion, a duplicate, a rename,
   *  a draft discarded). */
  skins: Omit<SkinLibrary, "type">;
}

export type CoreEventName = keyof CoreEvents;

/** The way to the site's gateway, as the web core finds it (its `gateway` event; the desktop's sends none): what the
 *  page shows of it (nothing while it works), and why the phone's internet and the page's own connections are
 *  unavailable, if so (null: as `ready` said). */
export interface GatewayView {
  health: RelayHealth;
  internetOff: string | null;
  relayOff: string | null;
}

/** What the app takes of `@ngfxe/core`'s `NgfxeCore` as it is (documented there). */
type CoreAsIs = Pick<
  NgfxeCore,
  | "library"
  | "remember"
  | "remove"
  | "reset"
  | "open"
  | "setAudioQueue"
  | "onVibraHeard"
  | "onVibraAhead"
  | "focusLost"
  | "command"
  | "skinList"
  | "skinRename"
  | "skinDiscardDraft"
  | "skinKeepDraft"
  | "skinSave"
  | "skinNew"
  | "skinCheck"
  | "skinImportSvg"
  | "skinExportSvg"
  | "imageSource"
  | "cameraCard"
  | "cameraSource"
  | "watchUses"
  | "previewCamera"
  | "makePhone"
  | "editPhone"
  | "copyPhone"
  | "nameSnapshot"
  | "removeSnapshot"
  | "firmware"
  | "dispose"
>;

/** What the app takes of `NgfxeCore` as it is, where a core may lack it (the demo core, a host without it). */
type CoreWhereHad = Partial<
  Pick<
    NgfxeCore,
    | "hash"
    | "catalog"
    | "cancelImage"
    | "queue"
    | "pick"
    | "dropInto"
    | "openFolder"
    | "closeWindow"
    | "holdClose"
    | "hostCamera"
    | "hostMic"
    | "keepDsp"
    | "buildImage"
    | "cancelBuild"
    | "letGoFirmware"
  >
>;

/** The core as the app uses it: `NgfxeCore`'s members, then those the app adapts. Calls return at once; the machine
 *  never waits for the page. */
export interface Core extends CoreAsIs, CoreWhereHad {
  /** `NgfxeCore.ready`'s answer as the app describes it. */
  ready(): Promise<CoreInfo>;
  /** Asks the browser to keep the page's storage (`NgfxeCore.persist`); null where the core's host keeps its own. The
   *  store asks once a phone is made, never on load. */
  askStorage?: () => Promise<boolean | null>;
  /** `NgfxeCore.on`, over the app's events. */
  on<E extends CoreEventName>(event: E, cb: (payload: CoreEvents[E]) => void): () => void;
  /** Lists and identifies everything again (a `library` event follows). */
  refresh(): void;
  /** Hands files to the core (`NgfxeCore.import`): images and folders to keep, a camera picture, a WAV, a snapshot. */
  importFiles(files: ImportFile[], purpose: ImportFor): void;
  /** `NgfxeCore.exportPhone`: it arrives as a `download`; rejects with why. `history: false`: without its snapshots and
   *  replay logs. */
  exportPhone(key: string, options?: { history?: boolean }): Promise<void>;
  /** `NgfxeCore.exportImage`: a `download` (or the host's save dialog); rejects with why. */
  exportImage(key: string, name: string, snapshot?: string): Promise<void>;
  /** `NgfxeCore.saveSound`: a copy of the running phone's sound where the host's save dialog says (`host_dialogs`):
   *  where it went, null when the dialog was cancelled; rejects with why. None where the host has no dialogs. */
  saveSound?(name: string): Promise<string | null>;
  /** `NgfxeCore.saveText`: a text file the page made where the host's save dialog says (`host_dialogs`): where it
   *  went, null when the dialog was cancelled; rejects with why. None where the host has no dialogs. */
  saveText?(name: string, text: string): Promise<string | null>;
  /** `NgfxeCore.makeCard`, `insertCard`, `takeOutCard`, `saveCard`: a phone's memory card. Absent where no phone has a slot (the
   *  demo). */
  makeCard?: (card: NewMemoryCard) => Promise<MadeCard | null>;
  insertCard?: (key: string, card: MadeCard, replace: boolean) => Promise<void>;
  takeOutCard?: (key: string, replace: boolean) => Promise<void>;
  saveCard?: (key: string, name: string) => Promise<void>;
  /** `NgfxeCore.pickCardFiles`, `cardAdd`, `cardFolder`, `cardDelete`: the files and folders on the memory card of a phone
   *  that does not run, changed as a card reader changes them. `cardAdd` with no folder puts each where the phones keep its
   *  kind, and gives where each went, from the card's top (`Images/Lake.jpg`). */
  pickCardFiles?: () => Promise<boolean>;
  cardAdd?: (key: string, folder: PhoneFolder | null, files: readonly File[]) => Promise<readonly string[]>;
  cardFolder?: (key: string, into: PhoneFolder, name: string) => Promise<void>;
  cardDelete?: (key: string, files: readonly PhoneFile[], folders?: readonly PhoneFolder[]) => Promise<void>;
  /** `NgfxeCore.finishWriting`: waits until the running phone has written what it was writing to its memory, so that it
   *  can be switched off; false where it still writes after a minute of its time. */
  finishWriting?: () => Promise<boolean>;
  /** The DSP every phone this core powers on runs with (`NgfxeCore.dsp`). */
  dsp(): DspMode;
  /** Runs every phone from now on with this DSP (the launcher's choice, with no phone running): the machine's core
   *  starts its other module and resolves once it answers; rejects with why, the core unchanged. The demo core only
   *  takes the choice. */
  setDsp?: (dsp: DspMode) => Promise<void>;
  /** The family whose machine module this core runs (`@ngfxe/core`'s FAMILIES), null for today's modules. */
  family?: () => string | null;
  /** The families the page offers apart (`./family.ts`): their models listed, their phones run on their own modules. */
  families?: () => readonly string[];
  /** Runs `family`'s machine module from now on (null: today's), with no phone running: the core is ended and the
   *  other module started over the same storage; resolves once it answers, rejects with why, the core unchanged. */
  setFamily?: (family: string | null) => Promise<void>;
  /** Ends the running phone's session (`NgfxeCore.close`); its state is kept. */
  closePhone(): void;
  /** What this browser lacks to show a running phone, in a person's words (null: nothing). */
  phoneLacks?: () => string | null;
  /** `NgfxeCore.attachDisplay`, the scale set apart (`displayScale`). */
  attachDisplay(canvas: HTMLCanvasElement): void;
  /** Gives the core a canvas for another of the phone's displays (`display`: its index in `Face.displays`, 1 and on),
   *  drawn at the display's own pixels; the function returned says the page shows it no more. Absent on a core that
   *  draws the main display alone: the page then marks the display as not drawn. */
  attachSubDisplay?(display: number, canvas: HTMLCanvasElement): () => void;
  /** The screen's scale, screen pixels per phone pixel; and of a monochrome display's glass, how many screen pixels on
   *  every side the core draws round its cells (`glassMargin`; none by default), whether its pixels are flat (`plain`;
   *  by default as they look on the glass), and where they aren't how strongly that shows, percent of the display's own
   *  (`strength`; 100 by default). */
  displayScale(scale: number, margin?: number, plain?: boolean, strength?: number): void;
  /** `NgfxeCore.attachAudio`: its sink, or null where the page plays none of the core's sound (the desktop's host plays
   *  it; the demo has none). */
  attachAudio(
    context: AudioContext,
    queueMs: number,
    destination?: AudioNode,
    adaptive?: boolean,
  ): Promise<AudioNode | null>;
  /** `NgfxeCore.attachCamera`, the page's stream by its name. */
  attachCamera(stream: MediaStream, name: string): Promise<LiveAttached>;
  /** `NgfxeCore.attachMic`, the page's stream by its name, in `context` (null: one of its own). */
  attachMic(stream: MediaStream, name: string, context: AudioContext | null): Promise<LiveAttached>;
  /** `NgfxeCore.keyboard`, its verdict in the app's words. */
  keyboard(key: KeyInput): KeyVerdict;
  /** `NgfxeCore.pressKey`, a key by its index in the face. */
  pressKey(key: number, down: boolean): void;
  /** The window's shortcuts, as the menus show them. */
  shortcuts(): ShortcutInfo[];
  /** The key map in use (for the open phone's keys when one runs). */
  keymap(): Promise<KeymapInfo>;
  /** `NgfxeCore.checkKeymap`, as the editor shows it: its errors and notes. */
  checkKeymap(text: string): Promise<KeymapCheck>;
  /** Saves a key-map text and uses it (a running phone reads it at once); a `keymap` event follows. */
  saveKeymap(text: string): Promise<KeymapInfo>;
  /** Reads the key map again (*Reload keyboard map*); a `keymap` event follows. */
  reloadKeymap(): void;
  /** The built-in key map's text (rejects where the core does not give it). */
  builtinKeymap(): Promise<string>;
  /** Where a picture of `skin` can be loaded from (a view's own, or one of its lights'), or null: without the view's,
   *  the drawn phone; without a light's, its glow. */
  skinUrl(skin: Skin, picture: SkinPicture): Promise<string | null>;
  /** Where a package's picture `file` can be loaded from (a card's): a built-in package's beside the page, a person's
   *  own from the core; null when there is none. */
  skinPictureUrl(pkg: SkinPackage, file: string): Promise<string | null>;
  /** Where the small copy of a built-in package's front picture `file` can be loaded from, whose phone stands in
   *  `frame`, and its size as a part of the picture's (`skinCard`); null where there is none. */
  skinCard(id: string, file: string, frame: SkinRect): { url: string; scale: number } | null;
  /** `NgfxeCore.skinExport` of a package as the library lists it (a built-in one's files sent along). */
  skinExport(pkg: Pick<SkinPackage, "id" | "built_in" | "files">): void;
  /** `NgfxeCore.skinDuplicate` of a package as the library lists it (`replace`: replaces the person's own skin of that
   *  id). */
  skinDuplicate(from: SkinPackage, id: string, title: string, replace?: boolean): Promise<SkinSaved>;
  /** `NgfxeCore.skinReadDraft`, its new pictures from the core. */
  skinReadDraft(id: string): Promise<SkinDraftOpened>;
  /** `NgfxeCore.skinOpen` of a package as the library lists it, its pictures with it. */
  skinOpen(pkg: SkinPackage): Promise<SkinOpened>;
  /** `NgfxeCore.skinSaveCopy` of a package as the library lists it (`replace` as `skinDuplicate`'s). */
  skinSaveCopy(from: SkinPackage, manifest: string, replace?: boolean, more?: SkinSaveFiles): Promise<SkinSaved>;
  /** The core's counters and anything a test driver reads, as JSON-able data. */
  debugState(): unknown;
  /** `NgfxeCore.probe` of an image as a blob; where the core runs no machine (the demo), none. */
  probe?: (request: ProbeRequest, image: Blob, more?: ProbeFiles) => Promise<ProbeResult>;
  /** `NgfxeCore.fetchImage`, `replace` the stored file's fate; the demo has none. */
  fetchImage?: (id: string, replace: boolean) => Promise<string>;
  /** `NgfxeCore.install` of the page's files, into a folder of the phone's Gallery where one is named; the demo has none. */
  install?: (files: File[], folder?: PhoneFolder) => void;
  /** `NgfxeCore.clearReceived`: files the phone sent, no longer kept. They are read and saved as the running phone's own
   *  (`fileBytes`, `saveFiles`), by their ids. */
  clearReceived?: (ids: readonly string[]) => void;
  /** `NgfxeCore.headset`: the wireless headset beside the running phone comes, goes, or has its button pressed. */
  headset?: (cmd: HeadsetCmd) => void;
  /** The host's cameras and microphones (`host_capture`). */
  devices?: () => Promise<HostDevices>;
  /** A phone's snapshots, newest first (`""`: the running phone's): also a `snapshots` event. */
  snapshots(key: string): Promise<{ key: string; list: SnapshotInfo[] }>;
  /** Files offered for a build, identified (`build_images`): the page's files, or the host's paths; `product`: the
   *  model whose page offers them. */
  firmwareFiles?: (
    files: readonly (File | ImportFile)[] | readonly string[],
    product?: string,
  ) => Promise<FirmwareFile[]>;
  /** `NgfxeCore.firmwareVariants`, in the app's shape. */
  firmwareVariants?: (build: string, paths: readonly string[]) => Promise<Variants>;
  /** Opens a phone's own files (`""`: the running phone's, followed as it keeps its memory; else a phone that does not
   *  run here, as it was last kept): `files` events, until `closeFiles`. Absent where the host reads none
   *  (`phone_files`). */
  openFiles?: (key: string) => void;
  /** Reads a phone's files again now. */
  refreshFiles?: (key: string) => void;
  closeFiles?: (key: string) => void;
  /** A file's bytes, for a thumbnail or a preview; rejects with why there are none. */
  fileBytes?: (key: string, id: string) => Promise<Blob>;
  /** Saves files of a phone, multimedia messages and their parts, and personal data beside them: in a browser a download (several as one zip), else where the host's own dialog says, never
   *  over another file. Resolves once written, or cancelled. */
  saveFiles?: (key: string, ids: readonly string[], personal?: PersonalData) => Promise<FilesSaved>;
  /** *Export all content…*, saved as `saveFiles` saves. */
  exportFiles?: (key: string, what: FilesExport) => Promise<FilesSaved>;
  /** Stops a phone's save or export under way. */
  cancelFiles?: (key: string) => void;
  /** Reads lists of the running phone's personal data over its cable, one after another: `personal` events say how far
   *  each is, `personalFound` events carry them. Resolves with them all; rejects with why one cannot be read, or with an
   *  `AbortError` when they were stopped. The core keeps none of it. */
  readPersonal?: (lists: readonly PersonalList[]) => Promise<PersonalData>;
  stopPersonal?: () => void;
  /** Has the running phone delete files of its Gallery over its cable (`held` ones; the person was asked): each only while
   *  it is the one listed. Resolves with what became of them, the listing following; one delete at a time. Where the phone
   *  shows its drives over a link, `folders` go too, each with every folder in it named and every file in them among
   *  `files`. */
  deleteFiles?: (files: readonly (PhoneFile | PhoneApp)[], folders?: readonly PhoneFolder[]) => Promise<FilesDeleted>;
  /** `NgfxeCore.makeFolder`: a folder made on the running phone, where it shows its drives over a link. Resolves with its
   *  path, or why it was not made; the listing follows. */
  makeFolder?: (into: PhoneFolder, name: string) => Promise<FolderMade>;
  stopDelete?: () => void;
  /** Synchronises the running phone with what the operator's Sync service keeps, over its face's `sync_way`, or `over` one
   *  of its `sync_also`: `pcSync` events say how it goes, and a `sync` event at its end what changed. `restart`: the person agreed to the restart the
   *  phone needs first (`needs_restart`). `air`: the phone is only made ready for its own Sync program (a face whose `sync`
   *  is `sent_alone`), whose settings can be sent once it is (`ready`). */
  synchronise?: (how?: { restart?: boolean; air?: boolean; over?: Via }) => void;
  stopSynchronise?: () => void;
  /** The host's decoder of the pictures the page has none for, and the kinds it is for; absent: the page's own alone. */
  pictures?: { readonly kinds: readonly FileKindShown[]; readonly decode: Decoder };
  /** What the core keeps, by kind, and in a browser what the page keeps beside it (*Storage…*). */
  storage(): Promise<StorageReport>;
  /** Removes what no phone uses (`NgfxeCore.removeLeftovers`); resolves with what is kept after. */
  removeLeftovers(): Promise<StorageReport>;
  /** Deletes everything the core keeps (`NgfxeCore.clearData`; refused while a phone runs: `use.busy`), then in a
   *  browser what the page keeps; the page loads again after (`StorageReport.reload`). Rejects, all of it left as it
   *  is, while another tab has a phone open. */
  clearData(): Promise<StorageReport>;
  /** Clears the start-up cache (`NgfxeCore.clearCache`; a running phone runs on); resolves with what is kept
   *  after. */
  clearCache(): Promise<StorageReport>;
}

/** What the page reads of the browser itself (none in the desktop app). */
export interface BrowserUse {
  /** The site's usage as the browser counts it (never shown: it can be wrong, `../model/storage/use.ts`), and its
   *  quota (`estimate()`); null where it cannot say. */
  usage: number | null;
  quota: number | null;
  /** The built-in sounds kept (`ngfxe-sounds/`), bytes. */
  sounds: number;
  /** The app's offline files (the service worker's caches), bytes. */
  offline: number;
  /** Anything else of the origin's file system (outside the core's and the sounds' folders), bytes. */
  other: number;
}

/** What *Storage…* shows: the core's answer, the browser's side (null on the desktop), and after *Clear all data*
 *  whether the page must load again. */
export interface StorageReport {
  use: StorageUse;
  browser: BrowserUse | null;
  reload?: boolean;
}

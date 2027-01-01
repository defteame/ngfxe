// SPDX-License-Identifier: MPL-2.0
// The store's types (`AppState` and each slice's). Slices import them from here, never from `./store.ts`, so no slice
// depends on another slice's code or on the store.

import type { StoreApi } from "zustand/vanilla";
import type { NewCardChoice } from "../model/files/memoryCard";

import type {
  SkinChecked,
  SkinDraftKeep,
  SkinDraftKept,
  SkinLibrary,
  SkinPackage,
  SkinSaved,
  SkinSaveFiles,
} from "@ngfxe/core";
import type { Hue, Mode } from "@ngfxe/ui-kit/theme";

import type { PickWhat } from "../core/files";
import type { Feel, Haptics } from "../core/haptics";
import type {
  BuildProgress,
  CameraPreview,
  ImageOffer,
  ContentView,
  CoreInfo,
  Download,
  EarlierRun,
  FilesExport,
  NewMemoryCard,
  PersonalData,
  PersonalFound,
  PersonalList,
  PersonalRow,
  PhoneFolder,
  Face,
  FailureCapture,
  FilesSaved,
  FilesView,
  FirmwareFile,
  LiveRight,
  GatewayView,
  ImageTransfer,
  ImagesSettings,
  ImportFile,
  ImportFor,
  ImportReport,
  KeymapInfo,
  Library,
  Look,
  MailSent,
  MmsSent,
  Notice,
  OldSnapshot,
  PhoneCard,
  PhoneCommand,
  PhoneOptions,
  PhoneState,
  QueueCmd,
  HeadsetView,
  ReceivedView,
  RestartFrom,
  ShortcutInfo,
  SkinDraftOpened,
  SkinOpened,
  SnapshotInfo,
  Support,
  SyncCounts,
  SyncKept,
  SyncStage,
  PcSync,
  VariantOffer,
  Via,
  DspMode,
  WindowCommand,
} from "../core/types";
import type { Listed } from "../model/files/apps";
import type { DriveLists } from "../model/files/drives";
import type { Place } from "../model/files/listing";
import type { Sort } from "../model/files/order";
import type { DropPlan } from "../model/input/dropRoute";
import type { TryFailure } from "../model/library/tryIt";
import type { TryTable } from "../model/library/tryPhones";
import type { ModelView } from "../model/library/views";
import type { StartAsk } from "../model/status/emptyBattery";
import type { Pulse, SteadyStatus } from "../model/status/pulse";
import type { VibraMotor } from "../model/feel/motor";
import type { LightsHub } from "../model/lights/lights";
import type { LogBook } from "../model/log/book";
import type { MediaStart } from "../model/options/mediaLive";
import type { PopPortNext } from "../model/options/plugs";
import type { SavedOf } from "../model/options/saved";
import type { SeenAt } from "../model/privacy/seen";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";
import type { NewSkinIn } from "../model/skin/newSkin";
import type { Measure, Size } from "../model/skin/size";
import type { AudioQueue } from "./audioQueue";
import type { SkinEditing, UiSlice } from "./ui";

/** The phone's stage: the backdrop's three settings (`./store.ts`'s `STAGES`, in the menus' order). */
export type Stage = "minimal" | "dynamic" | "lights";

// The store's own (`./store.ts`)

/** What the store asks of the page. */
export interface Deps {
  /** Saves a file for the person (a download). */
  save(d: Download): void;
  /** Makes (or gives again) the page's audio context, inside the person's click; null where there is none. */
  audio(): AudioContext | null;
  /** Tells `f` of each change of the page's sound (`../app/audio.ts`): its context (a new one once the page replaced
   *  one that could not play again) and whether its sound is held back. */
  onAudio?(f: (context: AudioContext, held: boolean) => void): void;
  /** The phone's output on a context: the node the core's sound goes through (lowered while a sound kept whole
   *  plays); none: the speakers themselves. */
  audioOutput?(context: AudioContext): AudioNode;
  /** Plays a sound kept whole through the page's sound, asked inside the person's click (one at a time); rejects where
   *  the browser cannot. */
  playSound?(wav: Blob): Promise<PlayingSound>;
  /** Opens a file picker (inside the person's click or key). */
  pick(what: PickWhat): void;
  /** Wall-clock milliseconds (a notice's six seconds). */
  now(): number;
  /** Runs `f` once at the page's next frame (the session's log is taken in once a frame), or a little later where
   *  the page has no frames (hidden). */
  frame(f: () => void): void;
  /** The person's stored preferences (the mode, the hue, ...). */
  prefs: { get(key: string): string | null; set(key: string, value: string): void };
  /** This computer's cameras and microphones; none where the page cannot reach them. */
  media?: MediaDeps;
  /** What this device can feel, and the way to it (`./feel.ts`); none: nothing felt. */
  haptics?: Haptics;
  /** The running theme's stage rule (`../app/stageRule.ts`): which stage a phone shows where the person chose none;
   *  none: the default theme's (`../model/stage/rule.ts`'s `RELEASE_STAGE`). */
  stageRule?(): ThemeStage;
  /** Tells `f` each time the page's theme changes (`data-ui-theme`); none: it never does. */
  onTheme?(f: () => void): void;
  /** The list of phones' changes outside this tab (`../app/libraryWatch.ts`); none: the list is read when asked. */
  library?: LibraryWatch;
  /** Whether every phone of `keys` has lost its folder in this browser's files (`../core/folders.ts`); none: never
   *  asked. */
  foldersGone?(keys: readonly string[]): Promise<boolean>;
}

/** The list of phones kept current with no Refresh: what may have changed it outside this tab, and the way to tell the
 *  origin's other tabs that this one did. */
export interface LibraryWatch {
  /** Tells the origin's other tabs that this tab changed the list (an import, a delete, a rename, a save). */
  changed(): void;
  /** Calls `f` when the list may have changed outside this tab (another tab changed it, or the page is back in view);
   *  gives its stop. */
  onOutside(f: () => void): () => void;
}

/** A line for the launcher's foot: news or an error. */
export interface Message {
  text: string;
  error: boolean;
}

/** The running phone as the view shows it. */
export interface PhoneSession {
  /** Its row in the library. */
  key: string;
  /** That row as last listed, once a listing came without it: its browser deleted its files, and it runs on. */
  card?: PhoneCard;
  /** Switched off for a change of its memory card, to start again after it: its state says *Off*, not *Starting*. */
  off?: boolean;
  /** The options it runs with. */
  options: PhoneOptions;
  /** What its camera and microphone started with: what decides which of their changes it takes at once
   *  (`../model/options/mediaLive.ts`). */
  started: MediaStart;
  face: Face;
  /** Its folder, for people ("" until the core says). */
  folder: string;
  /** What it reports, without what moves with every report (`AppState.pulse`): the same object while it says the same. */
  status: SteadyStatus;
  /** How often this session went back to a snapshot: the core doesn't say so, its clock going back does. What the page
   *  follows of the phone by itself starts anew with it (`../features/phone/closeup/caps.ts`). */
  restores: number;
  state: PhoneState;
  /** The rewind ring's capture its last failure left. */
  rewind: FailureCapture | null;
  /** The screen's scale shown, 1..`MAX_SCALE`: its size's (`../model/skin/size.ts`). */
  scale: number;
  /** The size the person chose (kept in this browser per stage orientation), else the options'. */
  size: Size;
  /** What the view measured of the stage last (null: not laid out yet). */
  measure: Measure | null;
  /** The picture look is shown: chosen, the face has one, and it could be had (else the drawn phone). */
  photo: boolean;
  /** The views whose pictures could not be loaded in this session: not shown, though the options keep them. */
  lostViews?: readonly string[];
  /** The pose shown, by its index in `face.poses` (none: the first, the face's default), for a phone of several poses:
   *  the one the machine is in (`PhoneStatus.pose`), or, where the phone's software is told of none, the one the
   *  person chose. */
  pose?: number;
  /** Counts the power-ons: each has its own screen canvas (a restarted core draws on a new one). */
  session: number;
  /** *Switch on or off* pressed while the phone is on: the machine's time then (ms), kept until the phone is off, or
   *  until [[SWITCH_OFF_MS]] of its time went by without that (`pressPower`). The phone's state says "Switching off…":
   *  the core presses once the phone takes it, the start's own hold over, which on some phones is seconds later. */
  poweringOff?: number | null;
  /** The same on a phone whose power key switches its telephone alone (`Face.power_key`): which way it was pressed,
   *  and the machine's time then (ms), kept until the telephone is there or the core has given it up, or as long at
   *  most ([[TELEPHONE_ON_MS]] on). */
  telephoneTo?: { on: boolean; since: number } | null;
  /** The position a person asked for while the phone starts, taken as it runs; asked for once more, it is taken back
   *  (`setPose`). Until then its lid's button and edge stay pressed. */
  poseWaits?: number | null;
  /** What was chosen for the Pop-Port while something else was in it, put in once the port has been free for a while
   *  (`../model/options/plugs.ts`'s `popPortWaits`). Its choice shows it at once. */
  popPortNext?: PopPortNext | null;
  /** The phone has been on in this session: off after that, its state says Off (before, it is still starting). */
  wasOn?: boolean;
  /** Whether it was asked to start, and shows nothing yet (`../model/status/emptyBattery.ts`): what stays dark after
   *  that with an empty battery has the page say so. And whether it only charges since. */
  startAsk?: StartAsk;
}

/** One decision of the key listener (the test drivers read the last 64). */
export interface KeyLogLine {
  code: string;
  down: boolean;
  repeat: boolean;
  route: string;
  prevented: boolean;
  action: string;
}

/** A file the page handed to the browser to save: its name and size. */
export interface DownloadLine {
  name: string;
  size: number;
}

/** A sound kept whole in LLE mode: the WAV the machine made in machine time, offered to save. */
export interface SoundTake {
  name: string;
  blob: Blob;
  /** Seconds of machine time (from the WAV's size: 16-bit mono at 16 kHz after its 44-byte header). */
  seconds: number;
  /** Handed to the browser to save, or copied where the host's save dialog said. */
  saved: boolean;
  /** Where the host's save dialog put its copy (`host_dialogs`); none in a browser, which says nothing of where. */
  savedTo?: string;
  /** When it was captured, milliseconds since 1970: its name's stamp (`../model/status/takeWords.ts`), else when it
   *  came. */
  at: number;
}

/** A sound kept whole playing in the page (`Deps.playSound`). */
export interface PlayingSound {
  /** Its length, seconds. */
  seconds: number;
  /** Resolves once it is over: played to its end, or stopped. */
  ended: Promise<void>;
  stop(): void;
}

/** A Power on that waits on a phone another tab runs (`dialog: "held"`, `core/owner.ts`): what the Power on asked,
 *  and the phone's lock. */
export interface HeldAsk {
  key: string;
  lock: string;
  keep: boolean;
  from: RestartFrom | undefined;
}

/** A Power on that waits: the kept phone of another machine behaviour asked about (`dialog: "kept"`). */
export interface KeptAsk {
  key: string;
  /** The machine behaviour it was kept under (0: before the browser recorded it). */
  behaviour: number;
  /** This core's. */
  ours: number;
}

// The pre-built images (`./premade.ts`)

/** The pre-built images as the launcher shows them. */
export interface ImagesState {
  /** The section is shown: the core serves pre-built images, and a registry answered a listing. */
  shown: boolean;
  /** A listing is under way. */
  loading: boolean;
  /** The last offer that came. */
  catalog: ImageOffer | null;
  /** Why the last listing failed (the offer before it stays). */
  error: string | null;
  /** The HTTP status of that listing, when that is why it failed. */
  status: number | null;
  /** Each download as it last stood, by image id: its progress, then how it ended. */
  transfers: Record<string, ImageTransfer>;
  /** What each download under way leads to, by image id, where a row's *Start* asked for it: the new phone's dialog
   *  (`configure`), or a phone made at once (`start`, unused). */
  then: Record<string, "start" | "configure">;
}

/** The slice's fields and actions. */
export interface PremadeSlice {
  images: ImagesState;
  /** Asks the registry for its offer (the first answer says whether there is one). */
  listImages(): Promise<void>;
  /** Fetches an image (`replace`: over the other die of its build), then lists the offer again. */
  fetchImage(id: string, replace: boolean): Promise<void>;
  /** Cancels a download (its partial file stays: the next download resumes it). */
  cancelImage(id: string): void;
  /** Gets a pre-built image not here yet (`replace`: over the other die of its build), then makes a new phone of it:
   *  started with the defaults (`start`), or its dialog opened (`configure`). Cancelled or failed, the row stays as
   *  it was (a failure's words in its transfer). */
  fetchThen(id: string, replace: boolean, then: "start" | "configure"): Promise<void>;
  /** Applies new registry settings on a host that keeps them. Resolves to the new offer, or null if the host keeps
   *  none or the change failed (`images.error` says why). */
  setImageSource(settings: ImagesSettings): Promise<ImageOffer | null>;
}

// The phones and the images (`./phones.ts`)
/** Where the app is: Home; a model's page (`flow.product`), with a new phone's dialog over it (`flow.configuring`);
 *  the Skins page (`./skins.ts`); the skin editor opened from it (`editing`). */
export type Route = "home" | "model" | "skins" | "skin-editor";

/** A model's page and the new phone made from it. */
export interface Flow {
  /** The model whose page is open (its type designator). */
  product: string | null;
  /** The hardware revision a build from your firmware is for (its board), then the new phone's. */
  board: string | null;
  /** The firmware image the new phone is made from (its key). */
  image: string | null;
  name: string;
  options: PhoneOptions;
  dsp: DspMode;
  /** The phone is being made. */
  busy: boolean;
  error: string | null;
  /** The new phone's dialog is open (a firmware image's *Start*) over the page it was asked from, until it is given
   *  up or the phone is made. */
  configuring: boolean;
  /** The memory card a new phone with a slot starts with, and the files or the image chosen for it in a browser. */
  card: NewCardChoice;
  cardFiles: readonly File[];
}

/** A sheet Home opens over itself: a phone's configuration, or its snapshots. */
export interface HomeSheet {
  kind: "configure" | "snapshots";
  key: string;
}

/** A question about a phone or a firmware image (a dialog): Stop's and *Restart now*'s are asked of the running
 *  phone; `replace-image` asks before a pre-built image is fetched over the person's own (`key`: that image's, empty
 *  where the library does not list it; `row`: the offer row to fetch; `then`: what the row's button asked for once
 *  it is here). */
export interface PhoneAsk {
  kind: "rename" | "duplicate" | "delete" | "reset" | "delete-image" | "replace-image" | "stop" | "restart";
  key: string;
  row?: string;
  then?: "start" | "configure";
}

/** A change to the running phone that waits for its restart (the restart bar): an option, or its DSP. */
export interface Pending {
  options: Partial<PhoneOptions>;
  dsp: DspMode | null;
}

export interface PhonesSlice {
  route: Route;
  /** The firmware this ngfxe runs and builds (the core's table); null until it came. */
  support: Support | null;
  flow: Flow;
  /** Each phone's snapshots as the core last listed them, by key. */
  snapshotsOf: Record<string, SnapshotInfo[]>;
  sheet: HomeSheet | null;
  ask: PhoneAsk | null;
  /** The running phone's changes waiting for its restart. */
  pending: Pending;
  /** Each phone's Save the core's listing has not carried yet, by key (`../model/options/saved.ts`): its options
   *  shown over the listing and used at Start. */
  savesWaiting: SavedOf;
  /** The files offered for a build, identified: held while the model's page deals with them, let go when it is left
   *  (`letGoFiles`). */
  offered: FirmwareFile[];
  /** Of the files offered that no build takes, those whose form their first bytes tell
   *  (`../model/library/packageForms.ts`: an archive by its signature, never by its name alone): the form's id, by
   *  file name, so its row says what it is and what to do instead. None where the page has no bytes (a host's own
   *  dialog gives paths): the core's sentence stands. */
  offeredForms: Record<string, string>;
  /** Each build as it last stood, by build. */
  builds: Record<string, BuildProgress>;
  /** When each build was last begun here, by build (ms since 1970, the page's clock): its card's time while it runs. */
  buildsSince: Record<string, number>;
  /** What each build was last given, by build: a product file with its installer, or the installer alone (which
   *  tells where the image's permanent memory comes from). */
  builtFrom: Record<string, "product_file" | "installer">;
  /** The variants each build of the offered files offers, by build: asked once its package's files are there;
   *  `loading` until the core answers. */
  variants: Record<string, { loading: true } | { loading: false; entries: VariantOffer[]; why?: string }>;
  /** The variant chosen for each build, by its slug; none: the reference variant. */
  chosenVariant: Record<string, string>;
  /** The variant each build last built, where it was not the reference one (its name): the build's end says so. */
  builtVariant: Record<string, string>;
  /** A line at the top of Home until dismissed (a retired configuration link's words). */
  banner: string | null;
  /** What each model's page last showed, this session (by type designator). */
  modelView: Record<string, ModelView>;
  /** A model's page's option chosen. */
  chooseView(product: string, view: ModelView): void;
  setBanner(text: string | null): void;

  /** Home. */
  goHome(): void;
  /** Home with nothing open over it: no dialog, no files' window, no palette. */
  startOver(): void;
  /** A model's page (the revision a build is for: its first that runs). */
  openModel(product: string): void;
  /** A firmware image's *Start* (`image`): the new phone's dialog over the page, once the library has what the dialog
   *  tells of the image (`imageFacts`); why it did not come is said. */
  configureNew(image: string): void;
  /** The flash image whose *Start* waits for that (its key): its button says so, the others' wait. On a page left
   *  meanwhile, or under what the person opened over it, no dialog opens; an image deleted meanwhile is waited for no
   *  more. */
  opening: { image: string } | null;
  /** The new phone's dialog given up. */
  closeNew(): void;
  /** Makes (and starts) a new phone of the firmware image `image` with a new phone's options and its name (`name`,
   *  else its own), on DSP `dsp` where its build offers it (else a new phone's, LLE): its key, or null where it was not
   *  made (the flow says why). */
  makeNew(image: string, start: boolean, name?: string, dsp?: DspMode): Promise<string | null>;
  /** A firmware image's *Start* with no question asked: a new phone of it with a new phone's options and name, made
   *  and started at once; what went wrong said. */
  startNewFrom(image: string): Promise<void>;
  /** Answers of the flow (the revision, the name, the DSP). */
  setFlow(patch: Partial<Flow>): void;
  /** The phone made (and started): its key, or null where it was not made (the flow says why). */
  createPhone(start: boolean): Promise<string | null>;
  /** The firmware table asked of the core. */
  loadSupport(): Promise<void>;
  /** A phone started (from its memory, or a snapshot of its). */
  startPhone(key: string, from?: RestartFrom): Promise<void>;
  /** A phone's snapshots asked of the core. */
  listSnapshots(key: string): Promise<void>;
  /** The running phone's snapshot saved, named. */
  saveSnapshot(name: string): void;
  /** Saves a snapshot (named by the time), then stops the phone once it is written (Stop's dialog); where the core
   *  says it could not be saved, the phone keeps running and the dialog says why (`stopProblem`). */
  snapshotAndStop(): Promise<void>;
  /** Switches the phone off by its own power key (its firmware shuts down as when a person holds the key), then
   *  stops it (Stop's dialog); stops it at once when it is not off within [[SWITCH_OFF_MS]] of machine time, or when
   *  the machine stands still (`switchOffWaits`). */
  switchOffAndStop(): Promise<void>;
  /** *Switch on or off*: the power key pressed by the core, as long and as late as the phone takes it. On a phone that
   *  is on, its state says "Switching off…" until it is off (`PhoneSession.poweringOff`); otherwise, and with the charger
   *  in, where the page can't know which, a notice says the key is held. Where the key switches the telephone alone, a
   *  notice says which way, once the phone has told whether it is on (`PhoneSession.telephoneTo`); where it opens a list
   *  of the phone's, a notice says to switch it off there. In a position where the phone leaves the key unanswered,
   *  nothing is pressed, and a notice says what to do first. */
  pressPower(): void;
  /** *Switch the telephone on*: in whatever position the phone is, the core moves it for the key where that is needed,
   *  and back once the telephone is on (`telephone_on`). A telephone that is on, or not told of yet, is left alone.
   *  On a phone whose key switches it whole it is `pressPower`. */
  switchTelephoneOn(): void;
  /** Stop's *Switch off and stop* under way (the dialog says so). */
  switchingOff: boolean;
  /** Stop's *Stop and delete this phone instance*: stops the phone, then, once its files are written (the core
   *  deletes no running phone), deletes it with everything in it; its flash image stays. Says when it is gone, or
   *  that it could not be deleted (the phone is then stopped and still listed). */
  stopAndDelete(): Promise<void>;
  /** The instance being deleted after its stop (its key): its row says so, and offers nothing meanwhile. */
  removing: string | null;
  /** The phone whose Start was pressed (its key), until it opens or does not start: the phone before is closed first, and
   *  its module loaded where another is. One start at a time. */
  starting: { key: string } | null;
  /** Removes a firmware image (a download's *Remove it*, a person's own or built image's *Delete it*), its question
   *  kept open and busy until the core answers. Gone once a library no longer lists it: the registry's rows are
   *  asked again (a removed download can be downloaded again) and a toast says so. Not removed when the core says
   *  why (its words: the storage's, a file in use) or does not answer: that is said, and the image is still listed.
   *  The question closes either way. */
  removeImage(key: string): Promise<void>;
  /** The firmware image being removed (its key): its question says so, and is not given up meanwhile. */
  removingImage: string | null;
  /** The last firmware image removed, in words (a toast says it). */
  removedImage: { text: string } | null;
  /** What Stop's dialog says went wrong with the choice just made (a snapshot that could not be saved: the phone
   *  still runs), until another is made or the dialog is given up. */
  stopProblem: string | null;
  /** Stop's *Save snapshot and stop* waits for its snapshot: an error the core says meanwhile is Stop's dialog's to
   *  say (`stopProblem`), with no toast and nothing on the status line. */
  stopSaving: boolean;
  /** The host's window was asked to close while the phone runs (the desktop's close button): Stop's dialog asks, and
   *  the window closes once the phone has stopped (`App`); Cancel keeps both. */
  closeAsked: boolean;
  /** The host's window asked to close (the core's `closeAsked`): asked as Stop asks (a phone that failed stops at
   *  once); with no phone running, the window closes. */
  askClose(): void;
  /** The host's window closed (`closeAsked`'s end, the phone stopped). */
  closeWindow(): void;
  /** The running phone started again from one of its snapshots (any session's). */
  restoreSnapshot(file: string): void;
  renameSnapshot(key: string, file: string, name: string): void;
  deleteSnapshot(key: string, file: string): void;
  openSheet(sheet: HomeSheet | null): void;
  openAsk(ask: PhoneAsk | null): void;
  renamePhone(key: string, name: string): void;
  duplicatePhone(key: string, name: string): Promise<void>;
  /** The phone did not start from another version's snapshot (`old_snapshot`): a new phone made from the memory in it,
   *  and started; what went wrong said, the failure view as it was. One that did not load into the running phone
   *  (`oldSnapshot`): the new phone is made, and the running one runs on. */
  phoneFromSnapshot(): Promise<void>;
  /** The phone did not start with the camera it is set to (`camera_refused`): its camera set to the test card, and
   *  started again. */
  startWithTestCard(): Promise<void>;
  /** Deletes a phone instance; said once the core answers (deleted, or why not). */
  deletePhone(key: string): Promise<void>;
  /** A stopped phone's configuration kept (its options, its DSP). */
  saveConfig(key: string, options: PhoneOptions, dsp: DspMode): void;
  /** The running phone's configuration changed: Live applied and kept, On restart held, Fixed refused. */
  changeRunning(patch: Partial<PhoneOptions>, dsp?: DspMode): void;
  /** What a slider moved on the running phone kept with it now, not once it settles. */
  keepMoved(): void;
  /** The running phone's links that did not open, tried again. */
  retryLinks(): void;
  /** The running phone's `link` on a port that nothing has, which its options then keep. */
  freeLinkPort(link: "fbus" | "ir"): void;
  /** Applies the waiting changes: the phone restarts from its memory with them (after the restart bar's *Restart
   *  now* asks; `force` is the answer). */
  restartNow(force?: boolean): Promise<void>;
  discardPending(): void;
  /** Files offered for a build: the page's own (picked, dropped) — a folder's with their paths under it. */
  offerFiles(files: readonly (File | ImportFile)[]): Promise<void>;
  /** The host's own dialog for a build's files (`host_dialogs`): what is picked comes back identified (`offered`). */
  pickFirmware(): void;
  /** The host's own dialog for a package's folder (`host_dialogs`): its files come back identified as one. */
  pickFirmwareFolder(): void;
  /** A file offered taken back (its × in the page's list): a version's card goes with its installer. */
  unofferFile(name: string): void;
  /** The files offered let go (the model's page left): with them their variants and the ends of the builds made of
   *  them; a build still running goes on, its image landing among the model's. */
  letGoFiles(): void;
  /** The variants a build of the files offered offers, asked of the core. */
  loadVariants(build: string): Promise<void>;
  /** A variant chosen for a build by its slug; none: the reference variant. */
  chooseVariant(build: string, slug: string | null): void;
  /** A build of the files offered, of its chosen variant. */
  buildImage(build: string): Promise<void>;
  cancelBuild(build: string): void;
}

// The install queue (`./content.ts`)

/** The install queue as the phone's panel shows it. */
export interface ContentState {
  /** The core installs content (the demo core does not). */
  available: boolean;
  /** The queue as the core last sent it (null before the first install on this phone). */
  view: ContentView | null;
  /** The items added last, while the panel that opened for them is open: it shows them, lit for a moment. */
  added: ReadonlySet<number> | null;
  /** Files given to the queue that it doesn't show yet: the file's name, or how many. */
  reading: string | null;
  /** The files the phone sent, and what it calls the PC; null while the PC doesn't listen to it. */
  came: ReceivedView | null;
  /** The ids of those that came last, as `added` has the items. */
  arrived: ReadonlySet<string> | null;
  /** The ids of those a person saved. */
  savedCame: ReadonlySet<string>;
  /** How the wireless headset beside the phone stands; null while the core has said nothing of one. */
  headset: HeadsetView | null;
  /** The panel is open. */
  open: boolean;
}

/** The slice's fields and actions. */
export interface ContentSlice {
  content: ContentState;
  /** Installs files on the running phone (a drop's content, the picker's), into a folder of its Gallery where one is named:
   *  the panel opens on the queue. One that takes files on its memory card alone has them there. */
  installFiles(files: File[], folder?: PhoneFolder): void;
  /** A drop, routed by what it holds: content to the running phone's install queue, firmware to the list of phones,
   *  what happened said in words. */
  dropFiles(plan: DropPlan): void;
  /** Changes the queue: another route for an item, an item again or off the list, the finished cleared. */
  contentCommand(cmd: QueueCmd): void;
  /** Send by: the way the running phone's queue sends the files to come (null: each kind's own first), kept with the
   *  phone. */
  sendBy(via: Via | null): void;
  /** Saves files the phone sent (`ids`), as its own files are saved. */
  saveReceived(ids: readonly string[]): Promise<void>;
  /** Lets files the phone sent go. */
  clearReceived(ids: readonly string[]): void;
  /** The wireless headset's button: it takes a call and ends one. */
  pressHeadset(): void;
  /** Opens or closes the panel. */
  showContent(open: boolean): void;
  /** Forgets the queue: the phone it was for closed, or another opened (the core's PC is the new phone's). */
  forgetContent(): void;
}

// The live camera and microphone (`./live.ts`)
/** A camera or a microphone. */
export type LiveKind = "camera" | "mic";

/** Where a kind asked for on demand stands. */
export type AskState = "idle" | "asking" | "live" | "denied" | "declined";

/** Why a kind asked for on demand is refused. */
export type AskRefusal = "blocked" | "missing" | "busy" | "failed";

/** A device the browser lists. */
export interface LiveDevice {
  id: string;
  label: string;
  /** The camera the browser opens when none is chosen (a phone's back one): chosen until the person chooses another. */
  given?: boolean;
}

/** What the store asks of the page for live sources (`Deps.media`). */
export interface MediaDeps {
  /** The browser's devices of a kind, allowed first (the permission's prompt); rejects with the browser's error. */
  devices(kind: LiveKind): Promise<LiveDevice[]>;
  /** A stream of one device (`""`: the browser's default; of a phone's cameras, the back one): a camera's video, or a
   *  microphone's sound without the browser's processing. Asked at once, inside the person's tap where one asked; a
   *  refusal given at once with no prompt is marked (`../model/options/mediaWhere.ts`'s `markUnasked`). */
  open(kind: LiveKind, id: string): Promise<MediaStream>;
  /** The tracks of a stream `open` gave were stopped. */
  stopped?(kind: LiveKind): void;
  /** What the browser has kept of the page's permission for a kind (`granted`: it opens with no prompt), where it says. */
  permission?(kind: LiveKind): Promise<PermissionState | "unknown">;
}

/** A kind asked for when the phone uses it. */
export interface AskSide {
  state: AskState;
  /** The phone uses it now, as its status says. */
  inUse: boolean;
  /** Asking with a prompt the person answers (the browser's, the app's own); false while one allowed before opens. */
  prompt: boolean;
  /** Why it is refused (`denied`): blocked (the browser's or the system's permission), missing (none connected),
   *  busy (another program has it) or failed (anything else, said in `refusal`). */
  reason: AskRefusal | null;
  /** What stood in the way, in words, for a reason the bar has no words of its own for (`failed`). */
  refusal: string | null;
  /** Kept to the phone's own by the person's kept answer (the desktop app's *Don't allow*): nothing says it. */
  answered: boolean;
  /** How many times in a row the browser refused it without a prompt (`../model/options/mediaWhere.ts`'s
   *  `markUnasked`); 0 once a refusal came otherwise, or it opened. */
  unasked: number;
  /** What is said of it has folded into its sign on the phone's bar, until the answer is another one or the sign is
   *  pressed: a new use by the phone doesn't say it again. */
  folded: boolean;
}

/** A line under a choice: what the browser said, or what the source is doing. */
export interface LiveOutcome {
  text: string;
  error: boolean;
  /** The browser's own name for its refusal (`NotAllowedError`), for the line's tooltip, never its words. */
  detail?: string;
}

/** One kind's state. */
export interface LiveSide {
  /** The devices listed once the browser allowed them; empty before. */
  devices: LiveDevice[];
  /** The device chosen for the next Power on (its id); null: the first listed. */
  chosen: string | null;
  /** The line under the choice; null before the browser was asked. */
  outcome: LiveOutcome | null;
  /** The browser is being asked, or the device opened. */
  asking: boolean;
  /** Given to the running phone's core: its name and how it runs, in words. */
  attached: { name: string; description: string } | null;
}

export interface LiveState {
  live: { camera: LiveSide; mic: LiveSide };
  /** Asks the browser for its cameras or microphones (the permission's prompt); with the host's own
   *  (`host_capture`), lists them and chooses the first. */
  askLive(kind: LiveKind): Promise<void>;
  /** Lists the host's own cameras or microphones without choosing one (`host_capture`: no prompt to ask). */
  listLive(kind: LiveKind): Promise<void>;
  /** Switches the running phone's camera or microphone to a host's device (its id), or back to the options' own
   *  (null) (`host_capture`: *Emulator › Camera*, *Microphone*). */
  switchLive(kind: LiveKind, id: string | null): void;
  /** Chooses a device: the options' camera or microphone becomes live. */
  chooseLive(kind: LiveKind, id: string): void;
  /** Gives the chosen devices' streams to the core (at Power on): null, or why not (said, the phone not opened). */
  attachLive(): Promise<string | null>;
  /** Takes the sources back and stops their streams (the phone closed): the browser's light goes out. */
  detachLive(): void;
  /** Each kind asked for when the phone uses it. */
  asks: { camera: AskSide; mic: AskSide };
  /** How often the browser's own question was about to come over the page: at each, every key held on the phone is let
   *  go of, for the finger's lift may go to the question and never to the page. */
  questions: number;
  /** The phone's use as its status says it (`camera_in_use`, `mic_in_use`): asked for, or let go a while after. */
  usesSaid(inUse: { camera: boolean; mic: boolean }): void;
  /** The person's Allow (the app's own prompt), Ask again (refused before) or *Use this computer's camera* (the test
   *  card kept before): opens this device's camera or microphone for the phone now. */
  allowAsked(kind: LiveKind): void;
  /** *Use the test card* / *Use the built-in sound*: the phone keeps its own for the rest of this run. */
  declineAsked(kind: LiveKind): void;
  /** What is said of a kind folds into its sign on the phone's bar, or is said again. */
  foldAsk(kind: LiveKind, folded: boolean): void;
  /** The LIVE sign: lets this device's camera and microphone go now (a kind asked for on demand keeps the phone's
   *  own for the rest of the run). */
  stopLive(): void;
  /** The page's sound context replaced (`../app/audio.ts`): the live microphone, which shares it, given to the core
   *  again on the new one, its stream as it was. */
  moveLiveSound(context: AudioContext): void;
  /** The desktop app's own question answered ("Let … use this computer's camera?"): *Allow* opens it now and from
   *  now on, *Don't allow* keeps the test card (the test sound). Kept with the phone (`camera_access`, `mic_access`;
   *  changed in Status and in the configuration). */
  answerAccess(kind: LiveKind, allow: boolean): void;
  /** The system's own question about the host's camera or microphone (`host_asks`): the person is asked, or their
   *  answer. */
  rightSaid(kind: LiveKind, right: LiveRight): void;
  /** The running phone's camera or microphone changed and taken at once (`../model/options/mediaLive.ts`): the
   *  camera's own source given to the core, a kind no longer asked for on demand let go, the phone's use watched
   *  while one is. */
  mediaChanged(before: PhoneOptions, after: PhoneOptions): void;
  /** What the camera sees, small, while previews are wanted (`wantPreview`): the core's latest; null, none yet. */
  preview: CameraPreview | null;
  /** Previews of what the running phone's camera sees wanted (Status's camera and microphone in view), or no more. */
  wantPreview(on: boolean): void;
}

// The MMS (`./mms.ts`)

/** A message the phone sent as the page keeps it: the core's, the page's own number for it (the MMSC's may start
 *  again with the phone), and whether its parts were handed to the browser. */
export interface SentMms extends MmsSent {
  key: number;
  saved: boolean;
}

/** The slice's fields and actions. */
export interface MmsSlice {
  /** The multimedia messages the running phone sent, newest last; forgotten when it closes. */
  mmsSent: SentMms[];
  /** A message's parts handed to the browser to save (those the page has: its pictures and its texts), by its `key`. */
  saveMms(key: number): void;
  /** A message sent back to the phone (`backOf`), by its `key`. */
  sendMmsBack(key: number): void;
  /** Forgets the messages: the phone they were from closed, or another opened. */
  forgetMms(): void;
}

// E-mail (`./mail.ts`)

/** An e-mail the phone sent as the page keeps it: as `SentMms`. */
export interface SentMail extends MailSent {
  key: number;
  saved: boolean;
}

/** The slice's fields and actions. */
export interface MailSlice {
  /** The e-mail the running phone sent, newest last; forgotten when it closes. */
  mailSent: SentMail[];
  /** An e-mail's text and files handed to the browser to save, by its `key`. */
  saveMail(key: number): void;
  /** An e-mail sent back to the phone (`mailBackOf`), by its `key`. */
  sendMailBack(key: number): void;
  /** Forgets them: the phone they were from closed, or another opened. */
  forgetMail(): void;
}

// The operator's Sync service (`./sync.ts`)

/** What the Sync service of the running phone's operator told last. */
export interface SyncShown {
  stage: SyncStage;
  counts: SyncCounts[];
  /** What it keeps. */
  kept: SyncKept;
  /** When the last synchronisation ended, by the page's clock, where the page saw it end. */
  at: number | null;
  /** How the last one with the computer went, until the phone's own program begins one. */
  pc: PcSync;
}

/** The slice's fields and actions. */
export interface SyncSlice {
  sync: SyncShown;
  /** Contacts and calendar files put into the service (`sync_in`), or a word why not. */
  addToSync(files: readonly File[]): Promise<void>;
  /** The phone synchronised with the computer over its face's `sync_way`, or `over` another, or for its own Sync program
   *  (`air`) made ready and sent that program's settings, after the `restart` it needs where the person agreed to that; and that stopped. */
  synchronise(how?: { restart?: boolean; air?: boolean; over?: Via }): void;
  stopSynchronise(): void;
  /** The entries that may be at the phone already (`SyncKept.unsure`) go to it with the next synchronisation. */
  sendUnsure(): void;
  /** All it keeps handed to the browser to save, as the files address books and calendars import. */
  saveSync(): void;
  /** Forgets it: the phone closed, or another opened. */
  forgetSync(): void;
}

// A phone's own files (`./files.ts`)

/** A save or an export of a phone's files under way, and how far it has come (`of` 0: not known yet). */
export interface FilesBusy {
  what: "save" | "export" | "delete";
  /** The files asked for (a save's). */
  ids: readonly string[];
  /** The lists of personal data an export reads first; then nothing is written yet. */
  reads?: readonly PersonalList[];
  /** It is of the phone's personal data: a list, or a conversation. */
  personal?: boolean;
  done: number;
  of: number;
  /** The files it waits for, by name: the phone is writing them. */
  waiting: readonly string[];
  /** What a delete waits for. */
  why?: string;
}

/** A phone's files as the page has them while something shows them. */
export interface PhoneFilesState {
  /** The core's last listing; null until the first. */
  view: FilesView | null;
  /** The lists of its drives, as far as they were read: once *All files* is opened, and again once a drive changed. */
  drives: DriveLists;
  busy: FilesBusy | null;
  /** The last export's end, until another begins or its dialog closes; `short`: what of the phone's lists is not in it. */
  exported: (FilesSaved & { short: readonly string[] }) | null;
  /** Why the last export made no file, and what helps, until another begins or its dialog closes: the browser had no
   *  room for it. */
  noRoom: string | null;
  /** The files saved while the page shows them, by id and checksum: their tick. Nothing is kept of it. */
  saved: ReadonlySet<string>;
  /** The files the phone has deleted that the listing still has, by id and checksum: it follows a moment later. */
  gone: ReadonlySet<string>;
  /** Where the browser stands. */
  place: Place;
  /** What came with the phone is shown too: on each time the browser opens. */
  prebuilt: boolean;
  /** The order of its lists: each its own again, each time the browser opens. */
  sort: Sort;
}

/** One of the running phone's lists as the page has it. */
export interface ListRead {
  /** How its last read stands; null before any. */
  row: PersonalRow | null;
  /** What was read last, and when (ms since 1970). */
  found: PersonalFound | null;
  at: number | null;
  /** How its read went on lately, for the time it still takes. */
  pace: readonly { at: number; done: number }[];
}

/** The slice of the running phone's personal data (`./personal.ts`). */
export interface PersonalSlice {
  personal: Readonly<Record<PersonalList, ListRead>>;
  /** Reads lists, one after another; null where one could not be read or they were stopped (the rows say which). */
  readPersonal(lists: readonly PersonalList[]): Promise<PersonalData | null>;
  stopPersonal(): void;
  /** Nothing of it is kept: the phone stopped, restarted or went back in time. */
  forgetPersonal(): void;
}

/** Files for the memory card of the running phone, and where they go: `folder` null, each where the phones keep its kind;
 *  `files` none where the host's dialog picked them. */
export interface CardAsk {
  key: string;
  folder: PhoneFolder | null;
  files?: File[];
}

/** The slice's fields and actions. A phone's `key` is its row's in the library, or `""` for the running phone. */
export interface FilesSlice {
  /** Each phone's files something on the page shows, by key. */
  phoneFiles: Readonly<Record<string, PhoneFilesState>>;
  /** The stopped phone whose files Home shows in a window (its key). */
  filesOpen: string | null;
  /** The phone *Export all content…* is open for (its key). */
  exportOpen: string | null;
  /** The phone *Export phone instance…* is open for (its key). */
  instanceOpen: string | null;
  /** The phone *Memory card…* is open for (its key). */
  cardOpen: string | null;
  /** A card is being made, put in, taken out or saved: one thing at a time. */
  cardBusy: boolean;
  /** What is being done to a phone's memory card while it is, in words (`Putting Summer.mp3 on the memory card…`): said
   *  in *Phone content* while the phone is off for it, and while a folder is made on a running phone over a link. */
  cardDoing: string | null;
  /** What went wrong with it, said in the dialog. */
  cardWrong: string | null;
  /** Files for the memory card of the running phone, waiting for the person to have it switched off and on again for them. */
  cardAsk: CardAsk | null;
  /** The phone (its key) files were to be added to, which has no memory card in for them. */
  cardMissing: string | null;
  /** What was last put on the card of a phone (its key), each file from the card's top: said in *Phone content* with the
   *  way to it on the phone, until it is closed. */
  cardPut: { key: string; put: readonly string[] } | null;
  /** The end of a save, where nothing else on the page says it (a toast does, under `id` where `filesLeft` has it). */
  filesSaid: { text: string; more?: string; left: boolean; id?: string } | null;
  /** The notices of what saves left out, each until all its files were asked for again: its toast, the phone (its key)
   *  and the files' ids. */
  filesLeft: readonly { id: string; key: string; files: ReadonlySet<string> }[];
  /** A copy written where the host's save dialog said (*Export outlines as SVG…*), said as a save is, in a toast. */
  saidSaved(text: string): void;
  /** Opens a phone's files for one more view of them; gives its end: the last to go closes them. */
  watchFiles(key: string): () => void;
  refreshFiles(key: string): void;
  goFiles(key: string, place: Place): void;
  /** Reads the lists of its drives that are others than those the page has. */
  readDrives(key: string): Promise<void>;
  /** A file's bytes, for a thumbnail or a preview. */
  fileBytes(key: string, id: string): Promise<Blob>;
  /** Saves files, multimedia messages and their parts (`ids`), and personal data beside them. Whether they were
   *  written: not where the person cancelled it or it failed (said). */
  saveFiles(key: string, ids: readonly string[], personal?: PersonalData): Promise<boolean>;
  /** *Export all content…*: the `lists` of the running phone's personal data read first, then all of it written. */
  exportFiles(key: string, what: FilesExport, lists?: readonly PersonalList[]): Promise<void>;
  cancelFiles(key: string): void;
  /** Deletes files of the phone `key` (`""`, the default: the running phone's), the person asked: the running phone's over its
   *  cable, a stopped phone's on its memory card as a card reader deletes them; so too those of a running phone that takes
   *  files on its card alone, switched off and on again once for all of them. */
  deleteFiles(files: readonly Listed[], key?: string): Promise<void>;
  /** Makes a folder `name` in the folder `into` of the phone `key` (`""`, the default: the running phone), the person asked:
   *  over a link where one reaches its drives, the phone on; else on its memory card, a running phone switched off and on
   *  again for it. */
  makeFolder(into: PhoneFolder, name: string, key?: string): Promise<void>;
  /** Deletes the folder with all there is in it, in the same way. */
  deleteFolder(folder: PhoneFolder, key?: string): Promise<void>;
  /** Adds files to the running phone through its install queue, into a folder of its Gallery or (none) each where the phone
   *  keeps its kind: those given, or those picked in the host's own dialog. On a phone that takes files on its memory card
   *  alone, there (`addToCard`). */
  addFiles(folder: PhoneFolder | null, files?: File[]): void;
  /** Shows what came with the phone in every list of its files, or leaves it out. */
  showPrebuilt(key: string, on: boolean): void;
  /** Puts every list of its files into an order. */
  sortFiles(key: string, sort: Sort): void;
  /** *Phone content…* of a stopped phone, in a window (null: closed). */
  showFiles(key: string | null): void;
  /** *Export all content…* of a phone (null: closed). */
  showExport(key: string | null): void;
  /** *Export phone instance…* of a phone (null: closed). */
  showInstance(key: string | null): void;
  showCard(key: string | null): void;
  /** Makes a memory card and puts it into the phone `key`, or the one taken out. A running phone is switched off and on again for
   *  it, once the card is made; `replace`: the card taken out before may be deleted. What went wrong is said. */
  insertCard(key: string, card: NewMemoryCard, replace: boolean): Promise<void>;
  /** Takes its memory card out, in the same way; `replace`: the card taken out before may be deleted. */
  takeOutCard(key: string, replace: boolean): Promise<void>;
  /** Saves its memory card as a raw image. */
  saveCard(key: string): Promise<void>;
  /** Puts files into a folder of the memory card of the phone `key` (`""`: the running phone), or (none) each where the phones
   *  keep its kind: those given, or those picked in the host's own dialog, or (`held`) those the host holds already (dropped
   *  onto its window). A running phone is switched off and on again for it, the person asked first (`cardAsk`); one with no
   *  card in says so (`cardMissing`). */
  addToCard(key: string, folder: PhoneFolder | null, files?: File[], held?: boolean): Promise<void>;
  /** The person's answer to `cardAsk`: the running phone switched off, the files put on its card, and the phone started again;
   *  or nothing done. */
  answerCardAsk(go: boolean): Promise<void>;
  /** Closes what says that there is no card (`go`: *Memory card…* opens instead). */
  answerCardMissing(go: boolean): void;
  /** Closes what says what was put on the card. */
  closeCardPut(): void;
  /** Forgets the running phone's files: it closed, or another opened. */
  forgetFiles(): void;
}

// *Try it* (`./tryIt.ts`)
/** Where a *Try it* is: looking at what this browser holds, asking the registry, downloading the row `row`, making
 *  the phone, starting it, or ended without it. */
export type TryStage =
  | { kind: "looking" }
  | { kind: "asking" }
  | { kind: "downloading"; row: string }
  | { kind: "making" }
  | { kind: "starting" }
  | { kind: "failed"; failure: TryFailure };

/** A *Try it* under way: its id, the model's name (null: the id names none) and its stage. */
export interface TryState {
  id: string;
  model: string | null;
  stage: TryStage;
}

export interface TrySlice {
  /** The *Try it* under way, or ended without its phone (its view); null: none (the phone opened, or Home). */
  tryIt: TryState | null;
  /** Opens the phone `id` names (`table`: the tests' own; the app's `TRY_PHONES` else). */
  startTry(id: string, table?: TryTable): Promise<void>;
  /** Gives up the *Try it* (a download under way cancelled) and goes Home. */
  endTry(): void;
}

// The privacy notice (`./privacy.ts`)

/** The slice's fields and actions. */
export interface PrivacySlice {
  /** Notes the notice shown at `at` (Home's, whenever Home shows it; Privacy's dialog, whenever it opens). */
  notePrivacy(at: SeenAt): void;
  /** Whether the phone view of session `session` shows its card (the notice seen nowhere in this browser when that
   *  view first asked), noted shown then; the same answer for that session however often it is asked. */
  privacyCardFor(session: number): boolean;
}

// Home's card of the vote for the next phone (`./voteCard.ts`)

export interface VoteCardSlice {
  /** The card was closed, for good, in this browser (on this computer): Home shows it no more. */
  voteCardClosed: boolean;
  /** Closes the card for good. */
  closeVoteCard(): void;
}

// Home's card of the Android app's early version (`./earlyCard.ts`)

export interface EarlyCardSlice {
  /** The card was closed, for good, on this device: Home shows it no more. */
  earlyCardClosed: boolean;
  /** Closes the card for good. */
  closeEarlyCard(): void;
}

// Home's line for a page the browser closed while a phone ran (`./closedPage.ts`)

export interface ClosedPageSlice {
  /** The phone that ran when the browser closed this tab's last page, by its key; null: nothing to say. */
  closedPhone: string | null;
  /** The phone that runs because the page started it by itself after its browser had closed it, by its key, and since
   *  when (ms since 1970): it is shown at Fit until a size is chosen. Null: none. */
  cameBack: { key: string; at: number } | null;
  /** Takes the line away. */
  dismissClosed(): void;
}

// Home's note of the phones whose files the browser deleted (`./gonePhones.ts`)

export interface GonePhonesSlice {
  /** Their names; empty: nothing to say. */
  gonePhones: string[];
  /** Takes the note away. */
  closeGone(): void;
  /** The person deletes every phone (*Clear all data…*): none of them is one the browser deleted. */
  forgetPhones(): void;
}

// The session's log (`./log.ts`)

/** The slice's fields and actions. */
export interface LogSlice {
  /** The running phone's log as the Logs section shows it, told to its view once a frame (never a render a line). */
  logBook: LogBook;
  /** The Logs section shows the developer's lines (*Developer lines*); kept per browser, off by default. */
  devDetails: boolean;
  setDevDetails(on: boolean): void;
  /** Every line the page keeps of the session's log, as it came and in order (developer's lines included, none
   *  collapsed), as a text; first says when older lines were dropped. */
  logText(): string;
  /** `logText()` saved as a file (a download). */
  saveLog(): void;
}

// What the device feels (`./feel.ts`)

/** The slice's fields and actions. */
export interface FeelSlice {
  /** What this device can do (the page's haptics; none in a page without them). */
  feel: Feel;
  /** A finger's press on the phone gives a tick, where the device has one. */
  haptics: boolean;
  /** The device vibrates with the phone's vibra, where it can. */
  vibraVibrate: boolean;
  /** The phone's edges buzz while its vibra runs (`../features/phone/face/useVibraLook.ts`). */
  vibraLook: boolean;
  /** A soft buzz plays with the phone's sound while its vibra runs. */
  vibraBuzz: boolean;
  /** The buzz's level, whole decibels (`../core/buzz.ts`'s `LEVEL`: 0 the model's own sound). */
  vibraBuzzLevel: number;
  /** Turns the key presses' tick on or off (kept). */
  setHaptics(on: boolean): void;
  /** Turns the vibration with the phone's vibra on or off (kept). */
  setVibraVibrate(on: boolean): void;
  /** Turns the vibra's look on or off (kept). */
  setVibraLook(on: boolean): void;
  /** Turns the buzz on or off (kept). */
  setVibraBuzz(on: boolean): void;
  /** Sets the buzz's level, decibels (kept; outside `LEVEL`'s range or not whole: its fallback). */
  setVibraBuzzLevel(db: number): void;
  /** The buzz heard at a level as a slider moves, not kept (`setVibraBuzzLevel` keeps it once it settles). */
  previewBuzzLevel(db: number): void;
  /** A finger pressed a phone key: its tick, if wanted (inside the finger's down). */
  tick(): void;
  /** A tap's click reached the stage's label (an iPhone's): whether it ticks — a key's tap, the tick wanted. */
  takeTap(): boolean;
}

// The whole state: the store's own and every slice's (`./store.ts` makes it)

/** The person's skins as the core last listed them (`skin_library`, its tag left out). */
export type SkinLibraryView = Omit<SkinLibrary, "type">;

/** The skins (`./skins.ts`): what the core last said of them, and the actions, each a command to the core. */
export interface SkinsSlice {
  /** The library as the core last said it; null until it has. */
  skins: SkinLibraryView | null;
  /** The last duplicate's or rename's refusal, for the dialog that asked: the id, why, and whether the id is one of
   *  the person's own (asked again with *Replace*, it is replaced). */
  skinRefusal: { id: string; words: string; mine: boolean } | null;
  /** A skin draft's keep is pending (a change waits its second, or is being written): leaving the page asks first,
   *  and the desktop's window holds its close. */
  skinKeeping: boolean;
  /** The editor closed by its way back with its changes kept as a draft: the package's title (a toast says it). */
  skinKept: { title: string } | null;
  /** The Skins page, the library asked for again. */
  openSkins(): void;
  /** The library asked for again. */
  refreshSkins(): void;
  /** Where a package's picture `file` loads from (a card's), or null. */
  skinPicture(pkg: SkinPackage, file: string): Promise<string | null>;
  /** Exports a package (`<id>.ngfxe-skin`), a built-in one as it ships: a download in a browser, the save dialog on
   *  the desktop. */
  exportSkin(pkg: Pick<SkinPackage, "id" | "built_in" | "files">): void;
  /** Copies a package as one of the person's own under `id` and `title` (`replace`: one of theirs replaced): whether
   *  it was saved (else `skinRefusal` says why). */
  duplicateSkin(from: SkinPackage, id: string, title: string, replace?: boolean): Promise<boolean>;
  /** A new package of the person's own (*New skin…*: its name, the phone it fits, a photo or colours), its id from its
   *  name, made by the core (`skinNew`) and opened in the editor from the Skins page: null once made, else the core's
   *  words why not. */
  newSkin(n: NewSkinIn): Promise<string | null>;
  /** An installed package's title changed: whether it was saved (else `skinRefusal` says why). */
  renameSkin(id: string, title: string): Promise<boolean>;
  /** An installed package deleted, its draft with it. */
  deleteSkin(id: string): void;
  /** A skin draft discarded. */
  discardSkinDraft(id: string): void;
  /** Keeps a skin draft under `id` (the core's `skinKeepDraft`): the document the editor holds and its own block; a
   *  rejection in the core's words. */
  keepSkinDraft(id: string, draft: SkinDraftKeep): Promise<SkinDraftKept>;
  /** A skin draft read back for the editor (the core's `skinReadDraft`); a rejection in the core's words. */
  readSkinDraft(id: string): Promise<SkinDraftOpened>;
  /** Whether a skin draft's keep is pending (`skinKeeping`). */
  setSkinKeeping(on: boolean): void;
  /** `skinRefusal` forgotten (its dialog closed). */
  clearSkinRefusal(): void;
  /** A package opened for the skin editor: its manifest's text and its pictures' addresses, or a rejection in words
   *  (the core's `skinOpen`). */
  openSkinPackage(pkg: SkinPackage): Promise<SkinOpened>;
  /** Checks a package's manifest as the editor holds it, neither written nor used (the core's `skinCheck`): its
   *  findings, each where it points, and its views' rows against the running phone's board, else the first it names;
   *  a rejection in the core's words. */
  checkSkin(manifest: string): Promise<SkinChecked>;
  /** Saves one of the person's own packages in place with the manifest the editor holds and the new pictures and
   *  copies it brings (`more`; the core's `skinSave`: a version up); a rejection in the core's words. */
  saveSkin(id: string, manifest: string, more?: SkinSaveFiles): Promise<SkinSaved>;
  /** Saves the package `from` as one of the person's own with the manifest the editor holds and the new pictures and
   *  copies it brings (`more`), under its id and title (the core's `skinSaveCopy`; `replace`: replaces one of theirs
   *  with that id); a rejection in the core's words. */
  saveSkinCopy(from: SkinPackage, manifest: string, replace?: boolean, more?: SkinSaveFiles): Promise<SkinSaved>;
  /** The skin editor's door: opens `pkg` for editing from `door` (`editing`), resuming the draft `draft` where given
   *  (a draft's *Resume*); from the Skins page, its route. */
  editSkin(pkg: string, door: SkinEditing["door"], draft?: string): void;
  /** Closes the skin editor, back where it was opened from (`kept`: the title of a package whose changes the way
   *  back kept as a draft, said). */
  closeSkinEditor(kept?: string): void;
}

export interface AppState
  extends
    LiveState,
    PremadeSlice,
    ContentSlice,
    PhonesSlice,
    MailSlice,
    SyncSlice,
    MmsSlice,
    FilesSlice,
    PersonalSlice,
    TrySlice,
    PrivacySlice,
    VoteCardSlice,
    EarlyCardSlice,
    ClosedPageSlice,
    GonePhonesSlice,
    LogSlice,
    FeelSlice,
    SkinsSlice,
    UiSlice {
  phase: "starting" | "ready" | "failed";
  /** The phone the program (`CoreInfo.left`) or the page (`./closedPage.ts`) was ended in is still being looked for and
   *  started: the start's view stays until then, so no start page comes and goes before it. */
  goesOn: boolean;
  startError: string | null;
  info: CoreInfo | null;
  /** The way to the site's gateway as the web core last said it (null: nothing said; it works, or the host reaches
   *  the internet itself): its state, shown only while a problem lasts, and what it found of the internet. */
  gateway: GatewayView | null;
  /** The browser's database answers nothing the core asks (`storageSilent`), so what waits for it may stand for good:
   *  said where the page waits, and of a phone that runs (`../model/status/storageWords.ts`). */
  storageSilent: boolean;
  library: Library | null;
  /** A listing or an import is under way. */
  scanning: boolean;
  /** The phone or firmware image acted on (its key), the page's own choice: the core is not told. */
  selected: string | null;
  /** The options shown for the selected phone or image (what Power on uses). */
  draft: PhoneOptions;
  message: Message | null;
  /** An error was said since the page was loaded, a save refused among them: what would say that all is kept as it was
   *  asks this first (`../app/PageFailure.tsx`). */
  errorSaid: boolean;
  /** The last import's report; null before any. */
  report: ImportReport | null;
  /** The last import of images, for the page that asked: the images it brought or changed (their keys: its model's
   *  page lists them, lit a moment; a NAND joining an image changes it) and its report (a file not imported says why);
   *  null once that page is left, but for Home's going on to the page of a model it brought. */
  lastImport: { added: readonly string[]; report: ImportReport } | null;
  phone: PhoneSession | null;
  /** What moves with every report of the running phone, apart from it (`../model/status/pulse.ts`), a new object with
   *  each: ask for the one value shown (`useApp((s) => s.pulse.speed_pct)`). */
  pulse: Pulse;
  /** The tail of what the running phone's session printed; apart from it too, as it prints several times a second. */
  phoneLog: readonly string[];
  /** The host links' own lines in it (a client connected, gone), kept apart: the log's tail may have moved past them. */
  phoneLinks: readonly string[];
  /** A phone was closed and the core is still writing its files (a snapshot or a screenshot just taken among them),
   *  which it says by listing the library again: a page reloaded meanwhile would lose them. */
  closing: boolean;
  /** The notice on the hint line: `answers` when it is the core's answer to a command the person just gave
   *  ([`ANSWERED`]); `quiet`: read out alone, for the page shows by itself what it says. */
  notice: (Notice & { id: number; until: number; answers: boolean; quiet?: boolean }) | null;
  /** The snapshot that did not load into the running phone because another version of ngfxe made it: its dialog offers a
   *  phone made from the memory in it. */
  oldSnapshot: OldSnapshot | null;
  /** The snapshot that did not load into the running phone, its own from an earlier run: its question offers the phone
   *  started again from there. */
  earlierRun: EarlierRun | null;
  keymap: KeymapInfo | null;
  shortcuts: ShortcutInfo[];
  /** The monitor's raw DPI (the desktop app's host says it; null: not said — a browser). */
  monitorDpi: number | null;
  /** The colour mode (dark unless the person chose otherwise) and the hue, each kept per browser. */
  mode: Mode;
  /** The app's opt-in counts are on (`./counts.ts`): off unless switched on, kept per browser. */
  counts: boolean;
  /** The hue chosen, kept per browser; null: none, the theme's own (`--hue-default`). */
  hue: Hue | null;
  /** The phone's stage as the running phone shows it ([`stageFor`]: the person's choice for its model, else the
   *  app's, else the phone's default); with no phone, the app's. */
  stage: Stage;
  /** The running phone's lights (`../model/lights/lights.ts`): the face's list and the core's latest report, told to
   *  the views that draw them; one hub for the page's life, its reports never a render. */
  lights: LightsHub;
  /** The lights a fitted accessory shows that the machine never drives (the Fun Shell's strip, `Face.drawn_lights`),
   *  lit by the app alone: the wave's illustration tells it the column its swing shows (`../model/status/wave.ts`);
   *  dark otherwise. A hub like the machine's lights', for the same glow layers. */
  wave: LightsHub;
  /** The running phone's vibra motor as the page shows it (`../model/feel/motor.ts`): on while the phone is on, its
   *  motor runs and its machine is not paused (`./feel.ts`'s `vibraRuns`); one for the page's life, its changes
   *  never a render. */
  vibra: VibraMotor;
  /** The sound queued before it plays after a silence (`./audioQueue.ts`): the browser's kept per browser, 1.5 s unless
   *  chosen; a host that keeps its own (the desktop's) says it. */
  audioQueue: AudioQueue;
  /** The page's sound held back by the browser: the page plays the phone's sound (the core's `page_audio`) and its
   *  AudioContext is not running (made without the person's activation, as by Try it's address, or interrupted: the
   *  page in the background, a call) or runs silent with its clock stopped. It waits for the next click, tap or key
   *  (`../app/audio.ts`); the menu's Status says so, and how to start it. */
  soundHeld: boolean;
  keyLog: KeyLogLine[];
  /** The last files handed to the browser (a snapshot, a screenshot, an exported phone). */
  downloads: DownloadLine[];
  /** The DSP the phones powered on here run with: the core's. */
  dsp: DspMode;
  /** The core is starting its other module (a DSP chosen). */
  dspBusy: boolean;
  /** The families of models still being brought up the page offers apart (`Core.families`). */
  families: readonly string[];
  /** The family whose machine module the core runs (`Core.family`), null for today's modules. */
  family: string | null;
  /** LLE mode's sounds kept whole, newest last: as many as the running phone keeps (`soundsKeptOf`; none where it
   *  keeps none, *Keep captured sounds* off). */
  sounds: SoundTake[];
  /** How many older ones were let go to keep that many (the list's footer says so). */
  soundsLetGo: number;
  /** The sound kept whole playing in the page: its name, its length, and when it started (`Deps.now`); null: none. */
  playing: { name: string; seconds: number; started: number } | null;
  /** The kept phone of another machine behaviour a Power on asks about. */
  keptAsk: KeptAsk | null;
  /** The phone another tab runs a Power on asks about. */
  heldAsk: HeldAsk | null;
  /** A Power on waits for the browser (its camera or microphone prompt): what it waits for, in words. */
  waiting: string | null;

  start(): Promise<void>;
  refresh(): void;
  select(key: string): void;
  setDraft(patch: Partial<PhoneOptions>): void;
  /** A picker: the page's own, or the host's own dialog where the host has them (`host_dialogs`). */
  pick(what: PickWhat): void;
  importFiles(files: ImportFile[], purpose: ImportFor): void;
  /** A row's phone folder (`""`: the running phone's) opened in the system's file manager (`host_files`). */
  openFolder(key: string): void;
  remove(key: string): void;
  /** A phone's kept state reset, once the library says so: true, or false with why not said (it stays as it was). */
  reset(key: string): Promise<boolean>;
  /** Exports a phone instance; `history: false`: without its snapshots, replays, screenshots, captured sounds and sent
   *  messages. */
  exportPhone(key: string, options?: { history?: boolean }): Promise<void>;
  /** *Export image…*: saves a firmware image's file for the person (a download, or the host's save dialog), named
   *  after its model and firmware. */
  exportImage(key: string): Promise<void>;
  /** *Export flash image…* of a phone's snapshot: its flash image as it was then, named after the phone and the
   *  snapshot. */
  exportSnapshotImage(key: string, s: SnapshotInfo): Promise<void>;
  /** Powers a row's phone on (`from`: its memory, the default, or one of its snapshots; `owned`: its lock is this
   *  page's to ask, another tab's asked about already). */
  powerOn(key?: string, keep?: boolean, from?: RestartFrom, owned?: boolean): Promise<void>;
  /** The phone another tab runs: taken over here (it stops there) and powered on, or left. */
  answerHeld(take: boolean): Promise<void>;
  /** The kept phone of another machine behaviour: kept as it is and powered on, or reset and powered on afresh. */
  answerKept(keep: boolean): Promise<void>;
  /** A Power on waiting for the browser's prompt, given up. */
  cancelPowerOn(): void;
  /** The DSP for the phones powered on from now on: the core's other module started. */
  setDsp(dsp: DspMode): Promise<void>;
  /** The machine module of `family` (null: today's) for the phones powered on from now on, where the page offers it:
   *  started over the same storage (a model of the family's page, its phones). */
  setFamily(family: string | null): Promise<void>;
  /** A sound kept whole handed to the browser to save; on a host with its own dialogs (`host_dialogs`) copied where its
   *  save dialog says, the Downloads folder first, and the line saying where. */
  saveSound(name: string): void;
  /** Plays a sound kept whole in the page, through the phone's own sound (its output lowered meanwhile); the one
   *  playing before stops. Asked inside the person's click. */
  playSound(name: string): void;
  /** The sound kept whole playing stopped. */
  stopSound(): void;
  /** The running phone started again (a failure's recovery, *Restart now*): from its memory or a snapshot, with new
   *  options and DSP where given. `off`: done while it is switched off. With a `change` given, which may be empty, its
   *  lid and its telephone stay as they were; without, it is a start from switched off. */
  restart(
    from: RestartFrom,
    change?: { options?: PhoneOptions; dsp?: DspMode; off?: () => Promise<void> },
  ): Promise<void>;
  /** Closes the phone (stopped at once) once its files are saved; `note`: said after the stopped line; `deleting`:
   *  it is deleted once they are (said so, not that it is saved). */
  closePhone(note?: string, deleting?: boolean): void;
  /** Stop: the phone stops and Home returns, whichever page it was started from, always asked first (Stop's dialog
   *  on every path that stops a running phone; a failed phone at once); `force`: the answer given; `note`: said
   *  after the stopped line; `deleting`: Stop's *Stop and delete this phone instance* (`stopAndDelete`). */
  stop(force?: boolean, note?: string, deleting?: boolean): void;
  phoneCommand(c: PhoneCommand): void;
  /** The running phone's Pop-Port given its one choice (`../model/options/plugs.ts`'s `popPortChoiceOf`): none, the
   *  basic headset or an identified accessory, by the plugs and pulls that take it there. */
  choosePopPort(want: string): void;
  /** Runs a window command by its name (`./windowCommands.ts`) where it can run now, as a key, a menu item and the
   *  palette do through the app's command service; for a view that runs one itself. */
  runCommand(c: WindowCommand): void;
  /** The size a person chose (the size control, the menus, the palette, the keys): shown at once and kept for the
   *  stage's orientation (a communicator's for its pose too); or, with `options`, the phone's options' size changed, so no kept size overrides it any
   *  more. */
  setScale(s: number | "fit" | "real", options?: boolean): void;
  /** The view's measure of the stage (`Measure`): the size's scale shown (a larger one only where `grow`,
   *  `nextScale`), and where the stage was first laid out or turned, or a communicator opened or closed, the size kept
   *  for that taken. */
  placeScale(m: Measure, grow: boolean): void;
  /** No size of a phone's kept (a size the address gives it). */
  forgetSizes(key: string): void;
  /** The monitor's raw DPI as the desktop app's host says it (null: none said). */
  setMonitorDpi(dpi: number | null): void;
  /** The look and its skin (its reference, `package/skin`; empty, the look's default). */
  setLook(look: Look, skin: string): void;
  /** The views of the skin shown (`PhoneOptions.views`), kept with the phone; `said`: what the notices' live region
   *  says of the change (*Showing front and back*). */
  setViews(views: readonly string[], said?: string): void;
  /** The phone brought in a pose (an index into `face.poses`; one it has not: nothing changes): its lid moved, where its
   *  software is told of it, and shown so once the machine's status says it; else the views of that pose shown alone.
   *  The notices' live region says it (*The phone is open*). While the phone starts its lid waits until it runs
   *  (`PhoneSession.poseWaits`). */
  setPose(pose: number): void;
  photoFailed(): void;
  /** A view's picture could not be loaded: the view is not shown in this session, and the page says so once. */
  viewFailed(view: string, title: string): void;
  setMode(m: Mode): void;
  /** Turns the app's opt-in counts on or off (kept). */
  setCounts(on: boolean): void;
  setHue(a: Hue): void;
  setStage(s: Stage): void;
  /** The sound's queue chosen: kept (per browser, or by a host that keeps its own) and the sound's from now. */
  setAudioQueue(q: AudioQueue): void;
  say(text: string, error?: boolean): void;
  showNotice(n: Notice & { quiet?: boolean }): void;
  /** `text` put on the clipboard, and said: "<what> copied", or why not. */
  copyText(text: string, what: string): void;
  clearNotice(id: number): void;
  /** That dialog given up: the phone runs on. */
  closeOldSnapshot(): void;
  /** That question given up: the phone runs on. */
  closeEarlierRun(): void;
  saveKeymap(text: string): Promise<KeymapInfo>;
  /** The key map read again from its file (*Reload keyboard map*). */
  reloadKeymap(): void;
  noteKey(line: KeyLogLine): void;
}

export type AppStore = StoreApi<AppState>;

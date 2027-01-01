// SPDX-License-Identifier: MPL-2.0
// The app's state (Zustand): the launcher's model as the core last sent it, the row chosen and the options shown for
// it, the running phone as the view shows it, the dialogs, the theme. Every change the person makes goes through an
// action here, and every answer of the core comes back as an event this store takes; components only read and call. The
// core and the page's side effects (downloads, the audio context, the file pickers, stored preferences) are given to
// the store, so a test drives it with the mock core and fakes. The domains come in as slices spread into this store:
// the pre-built images' offer (`./premade.ts`), the phones (`./phones.ts`), the live camera and microphone
// (`./live.ts`), the install queue (`./content.ts`), the multimedia messages (`./mms.ts`), e-mail (`./mail.ts`), a
// phone's own files (`./files.ts`), *Try it* (`./tryIt.ts`), the privacy notice (`./privacy.ts`) and the UI
// (`./ui.ts`).
//
// The DSP is each phone's own (LLE, the phone's DSP code on the core's LLE module, by default; or HLE), changed On
// restart: starting a phone of the other DSP starts the core's other module first (`Core.setDsp`), and the page's
// preference (`ngfxe.dsp`) follows the phone last started. In LLE mode each sound the phone makes is also kept whole,
// in machine time (the core's `sound-lle-*.wav`), offered to save rather than saved at once (`sounds`). Power on never
// waits without a word: a phone kept under another machine behaviour is asked about (keep it, or start afresh: `dialog:
// "kept"`), and a wait for the browser's camera or microphone prompt is said and can be cancelled.

import { createStore } from "zustand/vanilla";

import { familyOfFiles, SECOND_GONE } from "@ngfxe/core";

import type {
  Core,
  Face,
  ImportFile,
  LeftOut,
  Library,
  Look,
  PhoneCommand,
  PhoneLeft,
  PhoneOptions,
  PickFor,
  RestartFrom,
  Support,
} from "../core/types";
import { dspAllowed, firmwareOf } from "../model/library/models";
import { imageFileName, snapshotImageName } from "../model/library/imageName";
import { changedBy, imagesBefore, type ImagesBefore } from "../model/library/images";
import { snapshotName } from "../model/library/words";
import { isTake } from "../model/options/dsp";
import { takeAt } from "../model/status/takeWords";
import { keptSounds, soundsKeptOf } from "../model/options/soundsKept";
import { cardIn, hostCan, installsByCard } from "./can";
import { AUDIO_QUEUE_KEY, audioQueueOf, PAGE_DEFAULT, queueMsOf, type AudioQueue } from "./audioQueue";
import { portsFound } from "../model/options/links";
import { checkOptions, defaultOptions } from "../model/options/options";
import { errorText } from "../shared/lib/text";
import { contentSlice } from "./content";
import { filesSlice } from "./files";
import { personalSlice } from "./personal";
import { cardOf, FAMILY_WAIT_MS, phonesSlice, SWITCH_OFF_MS, TELEPHONE_ON_MS } from "./phones";
import { watchListed } from "./listed";
import { clampScale } from "../model/skin/layout";
import {
  chosen,
  keptSize,
  keptText,
  nextScale,
  optionsSize,
  sameKept,
  sameMeasure,
  sameSize,
  shownScale,
  type Size,
  sizeKey,
} from "../model/skin/size";
import { shownSkin } from "../model/skin/shown";
import { OPEN, poseWords, shownPose } from "../model/skin/views";
import { HUE_KEY, MODE_KEY, readAppearance } from "@ngfxe/ui-kit/theme";
import { VibraMotor } from "../model/feel/motor";
import { LightsHub, signals } from "../model/lights/lights";
import { RELEASE_STAGE, stageByDefault } from "../model/stage/rule";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";
import { drawnAsLights } from "../model/status/wave";
import { askAfter, startAsked } from "../model/status/emptyBattery";
import { noticeSubject } from "../model/status/noticeSubject";
import { NO_PULSE, pulseApart, settled } from "../model/status/pulse";
import { CAME_BACK_SHORT, emptyStatus, failed, notStarted, statusSeen } from "../model/status/status";
import { relayBanner } from "../model/status/relayWords";
import { unsavedOf } from "../model/status/storageWords";
import { liveSlice } from "./live";
import { logSlice } from "./log";
import type { PickWhat } from "../core/files";
import { isSkinFile } from "../model/input/dropRoute";
import { mailSlice } from "./mail";
import { mmsSlice } from "./mms";
import { premadeSlice } from "./premade";
import { privacySlice } from "./privacy";
import { closedPageSlice } from "./closedPage";
import { phoneNotes } from "./gonePhones";
import { earlyCardSlice } from "./earlyCard";
import { voteCardSlice } from "./voteCard";
import { tryItSlice } from "./tryIt";
import { COUNTS_KEY } from "./counts";
import { keptAfter, popPortSteps, popPortWaits } from "../model/options/plugs";
import { failed as failedSaves, listed, startedOrStopped, takenOver } from "../model/options/saved";
import { feelSlice, followMotor, followVibra } from "./feel";
import { runWindowCommand } from "./windowCommands";
import { freeWithin, heldElsewhere, lockOfKey, takeOver } from "../core/owner";
import { DSP_KEY } from "../core/dsp";
import { FAMILY_KEY } from "../core/family";
import { familyHeld, familyModel, familyOfferedFor, unjudged } from "../model/library/families";
import { skinsSlice } from "./skins";
import { syncSlice } from "./sync";
import { uiSlice } from "./ui";
import { diag, diagNow } from "../shared/lib/diag";
import type { AppState, AppStore, Deps, Message, PhoneSession, PlayingSound, Stage } from "./state";

/** How long a Start waits for a phone another tab holds to be let go (a tab that ended), ms: the core's own wait
 *  (`ngfxe-app-driver`'s `web/owner.rs`). */
const HELD_WAIT_MS = 30_000;

/** The core's sound attached at the queue chosen: its length, and adaptive only where it is (a fixed queue's call as
 *  before). */
function attachAt(
  core: Core,
  q: AudioQueue,
  context: AudioContext,
  destination: AudioNode | undefined,
): Promise<AudioNode | null> {
  return q === "adaptive"
    ? core.attachAudio(context, queueMsOf(q), destination, true)
    : core.attachAudio(context, q, destination);
}

export type { PickWhat };

/** The state's types (`./state.ts`), where the store's readers take them. */
export type {
  AppState,
  AppStore,
  Deps,
  DownloadLine,
  KeptAsk,
  KeyLogLine,
  Message,
  PhoneSession,
  PlayingSound,
  SoundTake,
  Stage,
} from "./state";

/** Each picker as the host's own dialog asks for it (`host_dialogs`); a memory card's is the core's own
 *  (`Core.pickCardFiles`). */
const PICK_FOR: Record<Exclude<PickWhat, "card">, PickFor> = {
  images: "images",
  folder: "folder",
  instance: "instance",
  camera: "camera",
  mic: "mic",
  snapshot: "snapshot",
  content: "content",
  skin: "skin",
  "skin-folder": "skin_folder",
};

/** The UI slice's names (`./ui.ts`), where the store's readers take them. */
export {
  BAR_KEY,
  DEVELOPER_KEY,
  DEVELOPER_SECTION,
  DITHER_AMOUNT_KEY,
  DITHER_KIND_KEY,
  ditherGainOf,
  ditherInUse,
  IMMERSIVE_KEY,
  MEDIA_GROUP,
  MENU_SECTIONS,
  menuOpenOf,
  menuSections,
  menuShown,
  stripShown,
  type DialogName,
  type MenuAt,
  type MenuSection,
  type MenuState,
} from "./ui";
/** The colour mode and the hue presets: the origin's, which the firmware studio's page shares
 *  (`@ngfxe/ui-kit/theme`). */
export { HUES, type Hue, type Mode } from "@ngfxe/ui-kit/theme";
/** The phone's stage, in the menus' order: **Minimal** (the plain backdrop and the floor), **Screen light** (stored
 *  as `dynamic`: a light behind the phone whose colours follow its screen) and **Phone lights** (`lights`: the light
 *  of the phone's own lights, offered where its face lists a light that signals). The default is the phone's
 *  ([`stageFor`]); a person's own choice is kept per model. */
export const STAGES = ["minimal", "dynamic", "lights"] as const satisfies readonly Stage[];

/** The stage's settings offered: the three while a phone whose face lists a light that signals runs, else Minimal and
 *  Screen light. */
export function offeredStages(s: Pick<AppState, "phone">): readonly Stage[] {
  return s.phone !== null && signals(s.phone.face.lights) ? STAGES : TWO_STAGES;
}

const TWO_STAGES: readonly Stage[] = ["minimal", "dynamic"];

/** Where the whole app's choice of stage is kept, per browser. */
export const STAGE_KEY = "ngfxe.stage";

/** Where a choice of stage made while a phone of the model `product` runs is kept, per browser. */
export function stageKey(product: string): string {
  return `${STAGE_KEY}.model.${product}`;
}

/** A kept stage read back: one of the three, else no choice (`null`: nothing kept, or a retired setting). */
export function keptStage(v: string | null): Stage | null {
  return v === "minimal" || v === "dynamic" || v === "lights" ? v : null;
}

/**
 * The stage a phone of the model `product` shows (`lights`: its face lists a light that signals), with the running
 * theme's rule (`rule`) giving its default. A person's own choice wins:
 *
 * 1. their choice for that model (`stageKey`), made while one ran; Phone lights only where it has lights that signal;
 * 2. else their choice for the whole app (`STAGE_KEY`, made with no phone running or before the stage had its third
 *    setting): Minimal everywhere (it outranks every phone's default); Screen light where the phone's default is
 *    Minimal, never in place of a default of Phone lights (a choice made before that setting existed says nothing of
 *    it);
 * 3. else the phone's default by the theme's rule (`../model/stage/rule.ts`): the theme's default stage, but Phone
 *    lights on the products it names where the face has lights that signal (Minimal where not).
 *
 * With no phone (`product` null, `lights` false) it is the whole app's choice, else the theme's default.
 */
export function stageFor(
  prefs: (key: string) => string | null,
  product: string | null,
  lights: boolean,
  rule: ThemeStage = RELEASE_STAGE,
): Stage {
  const own = product === null ? null : keptStage(prefs(stageKey(product)));
  if (own !== null && (own !== "lights" || lights)) return own;
  const byDefault = stageByDefault(rule, product, lights);
  const all = keptStage(prefs(STAGE_KEY));
  if (all === "minimal") return "minimal";
  if (all === "dynamic" && byDefault === "minimal") return "dynamic";
  return byDefault;
}

/** How many lines of the session's log are kept (the failure view shows the last 30). */
export const LOG_TAIL = 400;
/** How many of the links' own lines are kept. */
const LINK_TAIL = 32;

/** `old` and `more` after it, their last `n` lines (made once: no copy of the whole kept first). */
export function tailOf(old: readonly string[], more: readonly string[], n: number): string[] {
  if (more.length >= n) return more.slice(-n);
  const room = n - more.length;
  return [...(old.length > room ? old.slice(-room) : old), ...more];
}

/** What stands beside the running phone before it has said anything, and once there is none. */
const NOTHING_SAID = { pulse: NO_PULSE, phoneLog: [], phoneLinks: [] } satisfies Partial<AppState>;

/** A phone the firmware reset by itself, once it has been started again. */
export const RESET_BY_TOOL = "The phone restarted after a request from a PC tool.";
export const RESET_ALONE = "The phone restarted after a reset.";

/** A host link's own line (`FBUS client 127.0.0.1:5555 connected at step N`), not a frame (`<<`, `>>`). */
export function isLinkLine(l: string): boolean {
  return (l.startsWith("FBUS ") || l.startsWith("IR ")) && !l.includes(" << ") && !l.includes(" >> ");
}
/** How long a notice stays on the hint line, milliseconds. */
export const NOTICE_MS = 6000;
/** The phone's commands whose answer is a core notice saying what will happen: the network's (a text message, a
 *  service message, a cell broadcast, a special text, a multimedia message, an e-mail, contacts for its Sync program,
 *  a call, a hang-up, the operator's settings, a suite offered over the air, answered once the network has it at the
 *  machine's next stop). Their answer is a toast as well as the hint line's, since the person who just gave the command
 *  looks for it (`../app/Toasts.tsx`). */
const ANSWERED: ReadonlySet<PhoneCommand["cmd"]> = new Set([
  "sms",
  "service",
  "broadcast",
  "position",
  "smart",
  "mms_in",
  "mail_in",
  "sync_in",
  "call",
  "hangup",
  "settings",
  "ota_offer",
]);
/** How long after one of those commands its answer comes, at most, milliseconds: the core answers while it takes the
 *  command, so its notice is the next one the page hears. */
const ANSWER_MS = 1500;

/** The start's view waits no longer than this for the phone the program was ended in. */
const GOES_ON_MS = 8_000;

/** The windows whose commands have the network bring the phone something, answered or read on the phone: a menu that
 *  stands over it goes with the command (`showPhone`), as it does for a file sent (`./content.ts`) and for the
 *  operator's settings. */
const BRINGS: ReadonlySet<AppState["dialog"]> = new Set(["sms", "mms", "mms-sent", "mail", "mail-sent", "call", "ota"]);

/** How long a notice stands on the hint line, and as a toast where it answers a command: six seconds, or as long as
 *  its words take to read (60 ms a character; the settings' answers are 180 to 260). */
export function noticeMs(text: string, answers: boolean): number {
  return answers ? Math.max(NOTICE_MS, 60 * text.length) : NOTICE_MS;
}
/** The key log's length. */
const KEY_LOG = 64;
/** How many of the files handed to the browser are remembered (the test drivers read them). */
const DOWNLOADS_KEPT = 16;

/** The options a row's phone runs with: its own, else the library's defaults. */
function optionsFor(lib: Library | null, key: string): PhoneOptions {
  const own = lib?.options.find(([k]) => k === key)?.[1];
  return { ...(own ?? lib?.defaults ?? defaultOptions()) };
}

/** A row's machine panel. */
export function panelOf(lib: Library | null, key: string | null) {
  if (key === null) return undefined;
  return lib?.panels.find(([k]) => k === key)?.[1];
}

/** Whether a person is editing the store's draft: a phone's Configure sheet open, or a new phone's dialog configuring. */
export function editingDraft(s: Pick<AppState, "sheet" | "flow">): boolean {
  return s.sheet?.kind === "configure" || s.flow.configuring;
}

/** The phone or firmware image to act on: the one chosen if it is still listed, else the first firmware image that
 *  can run, else the first phone that can, else the first listed. The choice is the page's own; the core keeps none. */
function reconcile(lib: Library, selected: string | null): string | null {
  const keys = [...lib.images.map((i) => i.key), ...lib.phones.map((p) => p.key)];
  if (selected !== null && selected !== "" && keys.includes(selected)) return selected;
  return lib.images.find((i) => i.why == null)?.key ?? lib.phones.find((p) => p.why == null)?.key ?? keys[0] ?? null;
}

/** A phone's or a firmware image's name, for people: the phone's own, else the image's model and firmware (as *New
 *  phone* names one), else its key. */
export function nameOf(lib: Library | null, key: string, support: Support | null): string {
  const phone = lib?.phones.find((p) => p.key === key);
  if (phone) return phone.name;
  const image = lib?.images.find((i) => i.key === key);
  return image ? `${image.model} ${firmwareOf(support, image.build, image.firmware)}` : key;
}

/** The whole app's stage as kept: what [`stageFor`] gives with no phone running, by `rule` (the release's: the default
 *  theme's). */
export function stageOf(v: string | null, rule: ThemeStage = RELEASE_STAGE): Stage {
  return stageFor((k) => (k === STAGE_KEY ? v : null), null, false, rule);
}

/** Whether a phone shows a photo for its look and its skin's reference (`shownSkin`'s choice). */
function photoShown(face: Face, look: Look, ref: string): boolean {
  return shownSkin(face, look, ref).presenter.kind === "picture";
}

/** What a settled listing says of the list a person sees (the phones, the images' keys, the options), to tell a
 *  listing that changed it from one that only says it again. */
export function listingMark(lib: Library): string {
  return JSON.stringify([lib.phones, lib.images.map((i) => i.key), lib.options]);
}

export function createAppStore(core: Core, deps: Deps): AppStore {
  let noticeId = 0;
  /** Until when a notice is the answer to one of the [`ANSWERED`] commands (0: no command waits for one). */
  let answerUntil = 0;
  let sessions = 0;
  /** A Power on waits for the live camera and microphone: a second click meanwhile is not another. */
  let powering = false;
  /** Counts the Power ons: one given up (`cancelPowerOn`) is known by its number when its wait ends. */
  let powerTurn = 0;
  /** What the launcher says once a closed phone's files are written. */
  let closedWords: Message | null = null;
  /** The list's last settled listing (`listingMark`), and whether a read for an outside change is on its way: its
   *  listing is no change of this tab's to tell the other tabs (`Deps.library`). */
  let listedMark: string | null = null;
  let readForOutside = false;
  /** Closes this page asked of the core whose `closed` has not come back yet: one that comes unasked is another
   *  tab's doing (it took the phone over). */
  let closesAsked = 0;
  /** The page's context the core plays the phone's sound to, once a phone was given it where the page plays the
   *  sound (`page_audio`); `soundHeld` follows it, and a context that replaces it is given to the core in turn. */
  let heard: AudioContext | null = null;
  /** What the page last said of its sound (`Deps.onAudio`). */
  let told: { context: AudioContext; held: boolean } | null = null;
  /** The sound kept whole playing (`playSound`), and the plays asked for: an older one's answer is let go. */
  let heardTake: PlayingSound | null = null;
  let playTurn = 0;
  /** The phone's output the core's sound goes through on `context` (lowered while a sound kept whole plays), where
   *  the page plays the sound. */
  const outputOf = (s: AppState, context: AudioContext): AudioNode | undefined =>
    hostCan(s, "page_audio") ? deps.audioOutput?.(context) : undefined;
  /** The core's sound given `context` to play on, and its sink to the haptics. */
  const soundTo = (s: AppState, context: AudioContext) => {
    attachAt(core, s.audioQueue, context, outputOf(s, context))
      .then((sink) => deps.haptics?.sink(sink))
      .catch((e: unknown) => {
        console.warn("ngfxe: no sound:", e);
      });
  };
  const store = createStore<AppState>()((set, get) => {
    /** The running phone's model, its type designator (`RH-37`): its row's in the library, a phone's or an image's. */
    const productNow = (): string | null => {
      const p = get().phone;
      const lib = get().library;
      if (p === null) return null;
      const product =
        lib?.phones.find((x) => x.key === p.key)?.product ?? lib?.images.find((x) => x.key === p.key)?.product;
      return product === undefined || product === "" ? null : product;
    };

    /** The running theme's stage rule (`Deps.stageRule`; the release's where the page gives none). */
    const stageRule = (): ThemeStage => deps.stageRule?.() ?? RELEASE_STAGE;

    /** The stage the running phone shows ([`stageFor`]): by its model, its face's lights and the theme's rule. */
    const stageNow = (): Stage => {
      const p = get().phone;
      return stageFor((k) => deps.prefs.get(k), productNow(), p !== null && signals(p.face.lights), stageRule());
    };

    /** The person has opened a phone, or closed one: until each has happened once the lid has its name beside it. */
    const noteMoved = (to: { id: string }) => {
      get().noteUsed(to.id === OPEN ? "opened" : "closed");
    };
    /** Changes the running phone, if there is one, and at once what stands `beside` it. A patch that changes nothing
     *  leaves the phone the object it is, so nothing is drawn again for it. */
    const patchPhone = (patch: Partial<PhoneSession>, beside: Partial<AppState> = {}) => {
      const p = get().phone;
      if (!p) return;
      const changes = (Object.keys(patch) as (keyof PhoneSession)[]).some((k) => !Object.is(p[k], patch[k]));
      set(changes ? { ...beside, phone: { ...p, ...patch } } : beside);
      // a face known: the stage its phone shows (its lights, its model's choice)
      if (patch.face !== undefined) set({ stage: stageNow() });
    };

    /** A running phone's options changed by the view (its look, its views): kept by the core in the phone's folder
     *  and in the page's copy of them (the library's row, which the next Power on reads, since the core lists the
     *  library again only when it changes; and the launcher's draft where the phone is the one chosen). */
    const remembered = (key: string, options: PhoneOptions, patch: Partial<PhoneOptions>) => {
      core.remember(key, options);
      const lib = get().library;
      if (lib) {
        set({
          library: {
            ...lib,
            options: [...lib.options.filter(([k]) => k !== key), [key, { ...options }] as [string, PhoneOptions]],
          },
        });
      }
      if (get().selected === key) set({ draft: { ...get().draft, ...patch } });
    };

    // The session's log as the core sends it, taken in once a frame: at full speed the machine sends many `log` events
    // a frame, and under a burst a page that took each by itself fell behind until React gave up (#185). The lines wait
    // here, bounded as the log is, and go into the store in one change at the next frame (`Deps.frame`); a change of the
    // phone's state takes them first (a failure's view shows the lines before it), and a new session forgets the last
    // one's.
    let logWaiting: string[] = [];
    let linksWaiting: string[] = [];
    let logQueued = false;
    const takeLog = () => {
      logQueued = false;
      // the Logs section's book took each line as it came: its view is told now, once
      get().logBook.flush();
      if (logWaiting.length === 0) return;
      const lines = logWaiting.length > LOG_TAIL ? logWaiting.slice(-LOG_TAIL) : logWaiting;
      const links = linksWaiting;
      logWaiting = [];
      linksWaiting = [];
      const { phone, phoneLog, phoneLinks } = get();
      if (!phone) return;
      set({
        phoneLog: tailOf(phoneLog, lines, LOG_TAIL),
        ...(links.length > 0 ? { phoneLinks: tailOf(phoneLinks, links, LINK_TAIL) } : {}),
      });
    };
    /** The images the library listed when an import of images began, each with its medium (null: none under way). */
    let importBase: ImagesBefore | null = null;
    /** The files of an import of images under way, on a page that offers families apart: taken in again by the module of
     *  the family the core names for one it left out (null: none, or taken in again already). */
    let importing: ImportFile[] | null = null;
    const forgetLog = () => {
      logWaiting = [];
      linksWaiting = [];
      get().logBook.clear();
    };

    /** An export asked of the core: its refusal said once (words the core said of it already, in its notice, are not said
     *  again). */
    const saidOnce = async (ask: () => Promise<void>) => {
      const said = new Set<string>();
      const off = core.on("notice", (n) => {
        if (n.error) said.add(n.text);
      });
      try {
        await ask();
      } catch (e) {
        const text = errorText(e);
        if (said.has(text)) return;
        if (get().phone) get().showNotice({ text, error: true });
        else get().say(text, true);
      } finally {
        off();
      }
    };

    const subscribe = () => {
      // the page's theme changed: the stage by its rule again (a choice of the person's still wins: `stageFor`)
      deps.onTheme?.(() => {
        set({ stage: stageNow() });
      });
      // the list kept current with no Refresh (`Deps.library`): read again where it may have changed outside this tab
      // (never under a running phone), and a change of this tab's own told to the origin's other tabs
      deps.library?.onOutside(() => {
        const s = get();
        if (s.phase !== "ready" || s.phone !== null) return;
        readForOutside = true;
        s.refresh();
      });
      core.on("library", (listing) => {
        // a settled listing that changed the list, which this tab did not read for an outside change: this tab's own
        // import, delete, rename or save, which the other tabs read in turn
        if (!listing.busy) {
          const mark = listingMark(listing);
          if (readForOutside) readForOutside = false;
          else if (listedMark !== null && mark !== listedMark) deps.library?.changed();
          listedMark = mark;
        }
        // a Save the core has not listed yet shown over its listing, until one carries it (`../model/options/saved.ts`)
        const saves = listed(get().savesWaiting, listing);
        const lib = saves.lib;
        for (const [key, how] of saves.ended) diag.saves.push({ at: diagNow(), key, how });
        const selected = reconcile(lib, get().selected);
        // the options a row chosen anew brings, unless a person is editing the draft (a phone's Configure sheet, a new
        // phone's dialog): a library that lands then (a scan done, a row's key changed) never takes back their choices
        const row = selected !== get().selected && !editingDraft(get()) ? selected : null;
        // the running phone's row, where this listing has it no more (its browser deleted its files): it runs on, with
        // its name and its memory card
        const run = get().phone;
        const card = run && cardOf({ library: lib }, run.key) === undefined ? cardOf(get(), run.key) : undefined;
        // one change: a slice watching the store sees a row chosen with its options (a link's go over them)
        set({
          library: lib,
          ...(run && card && card !== run.card ? { phone: { ...run, card } } : {}),
          savesWaiting: saves.of,
          scanning: lib.busy,
          selected,
          ...(row !== null ? { draft: optionsFor(lib, row) } : {}),
        });
        notePhones(lib);
        // the library after a close: the phone's files are written
        if (get().closing) set({ closing: false, message: closedWords });
        noteFamily(lib);
      });
      core.on("report", (report) => {
        // an image only another family's module takes in: that module is loaded, and the import begins again
        const files = importing;
        importing = null;
        const theirs = (l: LeftOut) =>
          l.family !== undefined && l.family !== get().family && core.families?.().includes(l.family) === true;
        const family = files === null ? undefined : report.left_out.find(theirs)?.family;
        if (files !== null && family !== undefined) {
          void importBy(family, files);
          return;
        }
        // the images an import of images brought or changed: those the library lists now that it did not before, and
        // those that took a medium beside them (the library comes before the report)
        const base = importBase;
        importBase = null;
        const lastImport =
          base === null ? get().lastImport : { added: changedBy(base, get().library?.images ?? []), report };
        set({ report, scanning: false, lastImport });
      });
      core.on("opened", ({ face, folder }) => {
        get().lights.open(face.lights);
        get().wave.open(drawnAsLights(face.drawn_lights ?? []));
        patchPhone({ face, folder });
        // its headset is near it again: a phone just opened has none
        if (face.bluetooth === true && get().phone?.options.bluetooth_headset === true) {
          core.headset?.({ op: "near", on: true });
        }
      });
      // the phone's lights: told to the hub's listeners, never a render (`../model/lights/lights.ts`)
      core.on("lights", (r) => {
        get().lights.publish(r);
      });
      core.on("status", (told) => {
        const status = statusSeen(told);
        const { phone: p, pulse: before } = get();
        // what moves with every report apart from the phone, whose view is drawn from the rest
        const [pulse, steady] = pulseApart(status, before);
        const ask =
          p?.startAsk === undefined
            ? undefined
            : askAfter(p.face, { ...p.status, guest_ms: before.guest_ms }, status, p.startAsk);
        // the position the machine is in: its lid moved, or a snapshot brought its own
        const pose = p && status.pose !== undefined && status.pose !== shownPose(p) ? status.pose : undefined;
        patchPhone(
          {
            status: settled(p?.status, steady),
            // its clock went back: it is in a snapshot's past
            ...(p && pulse.guest_ms < before.guest_ms ? { restores: p.restores + 1 } : {}),
            ...(ask === undefined ? {} : { startAsk: ask }),
            ...(pose === undefined ? {} : { pose }),
          },
          { pulse },
        );
        const to = pose === undefined ? undefined : p?.face.poses[pose];
        // read out as it moves, and seen; where the phone starts in it, its picture says it, and where it is moved for
        // its power key (nothing is told of the telephone then), the words of that stand
        const forKey = p?.telephoneTo?.on === true && status.telephone === undefined;
        if (to !== undefined && p?.status.pose !== undefined && !forKey)
          get().showNotice({ text: poseWords(to), error: false, quiet: true });
        if (status.powered && p?.wasOn !== true) patchPhone({ wasOn: true });
        // *Switch on or off*'s switching off: said until the phone is off, or until it had its time to be
        const since = p?.poweringOff;
        if (since != null && (!status.powered || status.guest_ms - since > SWITCH_OFF_MS)) {
          patchPhone({ poweringOff: null });
        }
        const turning = p?.telephoneTo;
        if (turning != null) {
          // switched on, the core tells nothing of the telephone until it is done with it
          const told = p?.status.telephone === undefined && status.telephone !== undefined;
          const over = status.guest_ms - turning.since > (turning.on ? TELEPHONE_ON_MS : SWITCH_OFF_MS);
          if (told || over || status.telephone === turning.on) patchPhone({ telephoneTo: null });
        }
        // the Pop-Port's next one, put in once the phone has seen the port free
        const next = p?.popPortNext;
        if (p && next != null) {
          const waits = popPortWaits(p.face, status, next);
          if (waits !== next) patchPhone({ popPortNext: waits });
          if (waits === null) get().choosePopPort(next.accessory);
        }
        // a link that asked for a free port has one: the phone keeps it
        const ports = p ? portsFound(p.options, status.links) : null;
        if (p && ports !== null) {
          const options = { ...p.options, ...ports };
          patchPhone({ options });
          remembered(p.key, options, ports);
        }
        // the phone's use of its camera and microphone: asked for, or let go a while after (`./live.ts`)
        get().usesSaid({ camera: status.camera_in_use, mic: status.mic_in_use });
        // the plugs the phone is left with, kept as they change, so its next start from its memory puts them back
        // (`../model/options/plugs.ts`)
        const kept = p ? keptAfter(p.face, p.status, status, p.options) : null;
        if (p && kept !== null) {
          const options = { ...p.options, ...ports, ...kept };
          patchPhone({ options });
          remembered(p.key, options, kept);
        }
      });
      core.on("state", (state) => {
        takeLog();
        // closed by the core unasked — another tab took the phone over (its notice says so): Home again, nothing of
        // it left here
        // a phone running again: every close asked before has come back
        if (state === "running") closesAsked = 0;
        if (state === "closed" && closesAsked > 0) {
          closesAsked--;
        } else if (state === "closed" && get().phone) {
          core.focusLost();
          // a Save of the phone waiting for its listing ends here: the other tab starts the phone with its own options
          // and writes them, so the next listing stands, whatever it carries
          const gone = get().phone?.key ?? "";
          const taken = takenOver(get().savesWaiting, gone, get().library);
          if (taken.ended) diag.saves.push({ at: diagNow(), key: gone, how: "elsewhere" });
          set({
            phone: null,
            ...NOTHING_SAID,
            dialog: null,
            route: "home",
            stage: stageFor((k) => deps.prefs.get(k), null, false, stageRule()),
            pending: { options: {}, dsp: null },
            savesWaiting: taken.of,
            library: taken.lib,
          });
          get().detachLive();
          get().forgetContent();
          get().forgetMms();
          get().forgetMail();
          get().forgetSync();
          get().forgetFiles();
          get().forgetPersonal();
          return;
        }
        const waits = get().phone?.poseWaits ?? null;
        patchPhone({ state, ...(waits === null || state === "opening" ? {} : { poseWaits: null }) });
        if (waits !== null && state === "running") get().setPose(waits);
        // the firmware reset the phone by itself, as a real one does at a request it cannot take: started again from its
        // memory, with what waited for a restart
        if (typeof state === "object" && "reset" in state && get().phone) {
          const words = state.reset.tool ? RESET_BY_TOOL : RESET_ALONE;
          void get()
            .restartNow(true)
            .then(() => {
              get().showNotice({ text: words, error: false });
            });
        }
      });
      core.on("notice", (n) => {
        get().showNotice(n);
        // the core could not keep a phone's options (its notice names the phone): that phone's waiting Save ends, said,
        // and the library shows what the core last listed for it; an error of anything else ends no Save
        const key = n.options_not_kept;
        if (n.error && key != null) {
          const f = failedSaves(get().savesWaiting, key, get().library);
          if (f.ended) {
            diag.saves.push({ at: diagNow(), key, how: "failed" });
            set({ savesWaiting: f.of, library: f.lib });
            const name = get().library?.phones.find((p) => p.key === key)?.name ?? key;
            get().say(`Options not kept for ${name}: ${n.text}`, true);
          }
        }
      });
      // the way to the site's gateway: a changed access code, or a page older than the gateway, raise the banner too
      core.on("gateway", (g) => {
        set({ gateway: g });
        const banner = relayBanner(g.health);
        if (banner !== null) get().setBanner(banner);
      });
      core.on("log", (lines) => {
        if (!get().phone) return;
        // every line into the Logs section's book (a count each; its view told at the next frame), the page's own
        // tail bounded below
        const book = get().logBook;
        const now = deps.now();
        for (const l of lines) {
          book.add(l, now);
          logWaiting.push(l);
          if (isLinkLine(l)) linksWaiting.push(l);
        }
        // bounded while it waits (a page with no frames — hidden — keeps the log's tail, not every line)
        if (logWaiting.length > 2 * LOG_TAIL) logWaiting = logWaiting.slice(-LOG_TAIL);
        if (linksWaiting.length > 2 * LINK_TAIL) linksWaiting = linksWaiting.slice(-LINK_TAIL);
        if (!logQueued) {
          logQueued = true;
          deps.frame(takeLog);
        }
      });
      core.on("rewind", (r) => {
        takeLog();
        // the page's notice says it in plain words (`../app/Toasts.tsx`): the steps and the file for a report
        if (get().phone) {
          const text = `The phone failed (${r.what}) at step ${r.failed}: the capture from step ${r.step} is ${r.path}`;
          diag.notices.push({ at: diagNow(), text, error: true });
        }
        patchPhone({ rewind: r });
      });
      core.on("download", (d) => {
        // a sound kept whole (LLE mode) is offered, not saved at once: one comes with every tune
        if (isTake(d.name)) {
          const count = soundsKeptOf(get().phone);
          // none kept (*Keep captured sounds* off): one closed as it was turned off is not offered
          if (count === 0) return;
          const seconds = Math.max(0, d.blob.size - 44) / 2 / 16_000;
          const at = takeAt(d.name) ?? deps.now();
          const k = keptSounds([...get().sounds, { name: d.name, blob: d.blob, seconds, saved: false, at }], count);
          set({ sounds: k.sounds, soundsLetGo: get().soundsLetGo + k.letGo });
          // the row of the one playing gone (the oldest let go): it stops
          const on = get().playing;
          if (on && !get().sounds.some((x) => x.name === on.name)) get().stopSound();
          return;
        }
        deps.save(d);
        set({ downloads: [...get().downloads, { name: d.name, size: d.blob.size }].slice(-DOWNLOADS_KEPT) });
      });
      core.on("imported", ({ purpose, path }) => {
        const patch: Partial<PhoneOptions> | null =
          purpose === "camera" ? { camera: "file", camera_file: path } : purpose === "mic" ? { mic_file: path } : null;
        if (patch === null) return;
        // the running phone's configuration (On restart: the restart bar), else the options being edited
        if (get().phone) get().changeRunning(patch);
        else get().setDraft(patch);
      });
      core.on("keymap", (info) => {
        set({ keymap: info, shortcuts: core.shortcuts() });
      });
      // what the camera sees, small, while previews are wanted (`wantPreview`)
      core.on("cameraPreview", (preview) => {
        if (get().phone) set({ preview });
      });
      core.on("liveRight", ({ device, right }) => {
        get().rightSaid(device, right);
      });
      let startedAgain = false;
      core.on("dead", (why) => {
        const { closing, phone: p, storageSilent } = get();
        if (closing) set({ closing: false });
        // what the core waited for ended with it
        set({ storageSilent: false });
        if (!p || failed(p.state)) return;
        patchPhone({ state: { panicked: why } });
        // its second worker is gone and nothing else is wrong: the phone is started again from its memory, in a core that
        // has none. Once, and not one that is being stopped or still starts, or whose memory is not kept: that is said
        const kept = p.options.keep_state && unsavedOf(p.status, storageSilent) === null;
        if (startedAgain || closing || p.state !== "running" || !kept || !why.includes(SECOND_GONE)) return;
        startedAgain = true;
        void get()
          .restart("kept", {})
          .then(() => {
            const now = get().phone;
            if (now?.key === p.key && !failed(now.state)) get().showNotice({ text: CAME_BACK_SHORT, error: false });
          });
      });
    };

    /** The phones the page has seen: those its library listed once its first scan had ended, then each made or brought
     *  in since. */
    const seenPhones = new Set<string>();
    let phonesSettled = false;
    let storageAsked = false;
    /** Asks the browser to keep the page's storage, once a visit, at the first phone made or brought in (never on
     *  load), where it has not promised already (`persisted`; a refusal given before is answered at once, unasked).
     *  Its answer, whenever it comes (Firefox asks the person; nothing waits for it), is `info.persisted`. */
    const askStorage = () => {
      if (storageAsked || !core.askStorage || get().info?.persisted !== false) return;
      storageAsked = true;
      void core.askStorage().then((persisted) => {
        const now = get().info;
        if (now && persisted !== null) set({ info: { ...now, persisted } });
      });
    };
    /** The listed phones noted, so that Home can name those whose files the browser deleted (`./gonePhones.ts`). */
    const goneNotes = phoneNotes(
      deps.prefs,
      (keys) => deps.foldersGone?.(keys) ?? Promise.resolve(false),
      (gone) => {
        if (gone.join("\n") !== get().gonePhones.join("\n")) set({ gonePhones: gone });
      },
    );
    /** Whether the phones are in this browser's files, which `foldersGone` can look at (not in IndexedDB, nor on the
     *  desktop app's disk). */
    const inFolders = () => deps.foldersGone !== undefined && get().info?.storage.startsWith("OPFS") === true;

    /** A library listed: a phone in it the page had not seen is one made or brought in. */
    const notePhones = (lib: Library) => {
      if (inFolders()) void goneNotes.listed(lib);
      const keys = lib.phones.map((p) => p.key);
      const fresh = phonesSettled && keys.some((k) => !seenPhones.has(k));
      for (const k of keys) seenPhones.add(k);
      if (!lib.busy) phonesSettled = true;
      if (fresh) askStorage();
    };

    /** The family module kept for the next load as the library holds the family's phones and images: while the core
     *  runs a family's module, kept where the library holds one of its items or the page is its model's, else
     *  forgotten (the next load starts today's modules); while it runs today's, an image the family's factory made
     *  (known by its build, its model unknown to today's core) starts the family's module. */
    const noteFamily = (lib: Library) => {
      if (lib.busy) return;
      const s = get();
      const offered = core.families?.() ?? [];
      if (s.family !== null) {
        const onPage = s.route === "model" && familyOfferedFor(s.flow.product, offered) === s.family;
        deps.prefs.set(FAMILY_KEY, familyHeld(lib, s.family) || onPage ? s.family : "");
        return;
      }
      const held = offered.find((f) => familyHeld(lib, f));
      if (held !== undefined && !s.phone && !s.dspBusy) void get().setFamily(held);
    };

    /** Once no start is under way: the core may be replaced by another module's meanwhile, and what the one before was
     *  given would be lost. */
    const startOver = async () => {
      while (get().starting !== null) await new Promise((ok) => setTimeout(ok, 50));
    };

    /** An import of images on a page that offers families apart, wherever it was picked or dropped: a family's image is
     *  taken in by its own module alone, so where one of `files` is one by the marks at its head (`familyOfFiles`), that
     *  module is loaded first, as its model's page loads it, and the import follows. One without such marks is told by
     *  the core, which leaves it out and names its family (`LeftOut.family`); then the import begins again there. */
    const importApart = async (files: ImportFile[]) => {
      const family = await familyOfFiles(files.map((f) => f.file));
      await startOver();
      if (family !== null && (core.families?.() ?? []).includes(family) && family !== get().family) {
        await importBy(family, files);
        return;
      }
      importing = files;
      core.importFiles(files, "images");
    };

    /** `files` taken in by `family`'s module, loaded first. While a phone runs the module cannot change: nothing is taken
     *  in, and the person is told why. */
    const importBy = async (family: string, files: ImportFile[]) => {
      const model = familyModel(get().support, family);
      const stop = (text: string | null) => {
        importBase = null;
        set({ scanning: false });
        if (text === null) return;
        // said where the person looks: the phone's hint line while one shows (over a drop's "… added"), else Home's
        if (get().phone) get().showNotice({ text, error: true });
        else get().say(text, true);
      };
      if (get().phone) {
        stop(`Stop the phone first to add the ${model}'s flash image`);
        return;
      }
      // a module being loaded (the DSP's or a family's) first
      const until = Date.now() + FAMILY_WAIT_MS;
      while (get().dspBusy && Date.now() < until) await new Promise((ok) => setTimeout(ok, 50));
      await startOver();
      const said = get().message;
      await get().setFamily(family);
      if (get().family !== family) {
        // its own words say why (a phone started meanwhile, a download running, the module not loaded)
        stop(get().message !== said ? null : `The ${model} did not load: try again`);
        return;
      }
      core.importFiles(files, "images");
    };

    /** Opens the phone the store just set up; a refusal becomes the failure view's. */
    const openIt = async (key: string, options: PhoneOptions, from?: RestartFrom, left?: PhoneLeft) => {
      try {
        const face = await core.open(key, options, from, get().fastStart ?? undefined, left);
        patchPhone({ face });
        set({ message: null });
      } catch (e) {
        const p = get().phone;
        if (p?.key === key && !failed(p.state)) patchPhone({ state: { refused: [errorText(e)] } });
        // stopped while it was opening: the core had no phone to close, so no library follows
        if (p === null && get().closing) set({ closing: false, message: closedWords });
      }
    };

    /** Goes on with the phone the program was ended in, from the moment it was left in, once the library lists it (the
     *  first listing may come before every phone is read). The core starts it from power-on where that moment is no
     *  good, and says so. */
    const goOn = (key: string) => {
      const over = () => {
        set({ goesOn: false });
      };
      setTimeout(over, GOES_ON_MS);
      const settled = () => {
        if (cardOf(get(), key) !== undefined) {
          void get().startPhone(key, "resume").finally(over);
          return true;
        }
        if (get().scanning) return false;
        over();
        return true;
      };
      if (settled()) return;
      const stop = core.on("library", () => {
        // the store takes the library first (its own listener came before this one)
        queueMicrotask(() => {
          if (settled()) stop();
        });
      });
    };

    const kept = readAppearance(
      (key) => deps.prefs.get(key),
      (key, value) => {
        deps.prefs.set(key, value);
      },
    );
    const stage = deps.prefs.get(STAGE_KEY);
    return {
      ...premadeSlice(core, set, get),
      ...phonesSlice(core, set, get),
      ...contentSlice(core, set, get),
      ...mmsSlice(core, set, get, (d) => {
        deps.save(d);
      }),
      ...mailSlice(core, set, get, (d) => {
        deps.save(d);
      }),
      ...syncSlice(core, set, get, (d) => {
        deps.save(d);
      }),
      ...filesSlice(core, set, get),
      ...personalSlice(core, set, get),
      ...tryItSlice(core, set, get, deps.prefs),
      ...privacySlice(deps.prefs),
      ...voteCardSlice(set, deps.prefs),
      ...earlyCardSlice(set, deps.prefs),
      ...closedPageSlice(set),
      gonePhones: [],
      closeGone() {
        goneNotes.closed();
      },
      forgetPhones() {
        goneNotes.deleted();
      },
      ...logSlice(set, get, deps),
      ...uiSlice(set, get, core, deps.prefs),
      ...skinsSlice(core, set, get),
      phase: "starting",
      goesOn: false,
      startError: null,
      info: null,
      gateway: null,
      storageSilent: false,
      library: null,
      scanning: true,
      selected: null,
      draft: defaultOptions(),
      message: null,
      errorSaid: false,
      report: null,
      lastImport: null,
      phone: null,
      ...NOTHING_SAID,
      closing: false,
      notice: null,
      oldSnapshot: null,
      earlierRun: null,
      keymap: null,
      shortcuts: [],
      monitorDpi: null,
      // dark-first: a new visitor gets the dark mode; light and the system's are offered
      mode: kept.mode,
      counts: deps.prefs.get(COUNTS_KEY) === "on",
      hue: kept.hue,
      stage: stageOf(stage, stageRule()),
      lights: new LightsHub(),
      wave: new LightsHub(),
      vibra: new VibraMotor(),
      audioQueue: audioQueueOf(deps.prefs.get(AUDIO_QUEUE_KEY), PAGE_DEFAULT),
      soundHeld: false,
      keyLog: [],
      downloads: [],
      dsp: core.dsp(),
      dspBusy: false,
      families: core.families?.() ?? [],
      family: core.family?.() ?? null,
      sounds: [],
      soundsLetGo: 0,
      playing: null,
      keptAsk: null,
      heldAsk: null,
      waiting: null,

      async start() {
        // heard before the core is ready: its start waits for the browser's database too
        core.on("storageSilent", (silent) => {
          set({ storageSilent: silent });
        });
        try {
          const info = await core.ready();
          subscribe();
          const lib = await core.library();
          // the list as the tab first sees it: the ground its own changes are told against
          if (!lib.busy) listedMark = listingMark(lib);
          const selected = reconcile(lib, null);
          set({
            info,
            library: lib,
            scanning: lib.busy,
            selected,
            draft: selected === null ? { ...lib.defaults } : optionsFor(lib, selected),
            shortcuts: core.shortcuts(),
            phase: "ready",
            goesOn: info.left !== null || get().goesOn,
            // a host that installs nothing (its `ready` says so) offers no install
            content: { ...get().content, available: get().content.available && info.capabilities.includes("content") },
            // the DSP as the core runs it now (a host that keeps the choice, `host_dsp`: its own)
            dsp: core.dsp(),
            // the sound's queue: a host that keeps its own says it (the desktop's, off unless chosen)
            ...(info.audioQueue === null ? {} : { audioQueue: audioQueueOf(info.audioQueue, 0) }),
          });
          notePhones(lib);
          set({ keymap: await core.keymap() });
          // the host's own cameras and microphones, listed for the choices (`host_capture`: no prompt to ask)
          if (hostCan(get(), "host_capture")) {
            void get().listLive("camera");
            void get().listLive("mic");
          }
          if (info.left !== null) goOn(info.left);
        } catch (e) {
          set({ phase: "failed", startError: errorText(e), scanning: false });
        }
      },

      refresh() {
        set({ scanning: true, message: null });
        core.refresh();
        // the host's cameras and microphones listed again (one plugged in since)
        if (hostCan(get(), "host_capture")) {
          void get().listLive("camera");
          void get().listLive("mic");
        }
      },

      select(key) {
        if (key === get().selected) return;
        set({ selected: key, draft: optionsFor(get().library, key), dialog: null });
      },

      setDraft(patch) {
        set({ draft: { ...get().draft, ...patch } });
      },

      pick(what) {
        // files for the memory card, and content for a phone that takes it there alone (no card in said first)
        if (what === "card" || (what === "content" && installsByCard(get()))) {
          if (hostCan(get(), "host_dialogs") || !cardIn(get(), "")) void get().addToCard("", null);
          else deps.pick("card");
          return;
        }
        // the host's own dialog where it has them: what is picked is imported by its path (the images it brings noted
        // as an import's are)
        if (hostCan(get(), "host_dialogs") && core.pick) {
          if (what === "images" || what === "folder" || what === "instance") {
            importBase = imagesBefore(get().library?.images ?? []);
          }
          if (what === "snapshot" && !get().phone) {
            get().say("Start a phone first to load a snapshot", true);
            return;
          }
          core.pick(PICK_FOR[what]);
          return;
        }
        deps.pick(what);
      },

      openFolder(key) {
        core.openFolder?.(key);
      },

      importFiles(given, purpose) {
        let files = given;
        // while a phone starts they wait for it, which is said
        const starts = get().starting;
        if (starts !== null && files.length > 0 && (purpose === "images" || purpose === "skins")) {
          get().say(`The import begins once ${cardOf(get(), starts.key)?.name ?? "the phone"} has started`);
          void startOver().then(() => {
            get().importFiles(given, purpose);
          });
          return;
        }
        // a skin goes to the skins' own import whatever picker chose it, as a drop's does (`dropRoute.ts`); the import
        // of images would leave it out
        if (purpose === "images") {
          const skins = files.filter((f) => isSkinFile(f.path));
          if (skins.length > 0) {
            get().importFiles(skins, "skins");
            files = files.filter((f) => !skins.includes(f));
          }
        }
        if (files.length === 0) return;
        if (purpose === "images") {
          importBase = imagesBefore(get().library?.images ?? []);
          set({ scanning: true, message: null, lastImport: null });
          // a family's image is read by its own module alone (a Nokia 6230 die picked on Home)
          if ((core.families?.() ?? []).length > 0) {
            void importApart(files);
            return;
          }
        }
        if (purpose === "snapshot" && !get().phone) {
          get().say("Start a phone first to load a snapshot", true);
          return;
        }
        core.importFiles(files, purpose);
      },

      remove(key) {
        set({ scanning: true, selected: get().selected === key ? null : get().selected });
        if (inFolders()) goneNotes.deleted(key);
        core.remove(key);
      },

      async reset(key) {
        const name = cardOf(get(), key)?.name ?? "The phone";
        // the core may be replaced by another module's meanwhile: the wish would go to the one before
        const starts = get().starting;
        if (starts !== null) {
          set({ dialog: null });
          get().say(`${name} was not reset: ${cardOf(get(), starts.key)?.name ?? "a phone"} is starting`, true);
          return false;
        }
        set({ dialog: null, scanning: true });
        const why = await new Promise<string | null>((done) => {
          let refused: string | null = null;
          const offNotice = core.on("notice", (n) => {
            if (n.not_deleted?.what === "kept") refused = n.not_deleted.why;
          });
          // the list read again ends it: the kept state gone, or refused in words
          const offLibrary = core.on("library", (lib) => {
            const panel = lib.panels.find(([k]) => k === key)?.[1];
            if (refused === null && panel?.kept === true) return;
            offNotice();
            offLibrary();
            done(refused);
          });
          core.reset(key);
        });
        if (why === null) get().say("The phone will start afresh from its flash image.");
        else get().say(`${name} was not reset: ${why}`, true);
        return why === null;
      },

      async exportPhone(key, options) {
        // the zip arrives as the core's `download`
        await saidOnce(() => core.exportPhone(key, options));
      },

      async exportImage(key) {
        const image = get().library?.images.find((i) => i.key === key);
        const firmware = image ? firmwareOf(get().support, image.build, image.firmware) : "";
        await saidOnce(() => core.exportImage(key, imageFileName(image, key, firmware)));
      },

      async exportSnapshotImage(key, s) {
        const name = snapshotImageName(cardOf(get(), key)?.name ?? "", snapshotName(s));
        await saidOnce(() => core.exportImage(key, name, s.file));
      },

      async powerOn(key, keep = false, from, owned = false) {
        const k = key ?? get().selected;
        if (k === null || get().phone) return;
        // a Power on waiting for the browser's prompt says so again, never nothing
        if (powering) {
          const w = get().waiting;
          if (w !== null) get().say(w);
          return;
        }
        if (get().dspBusy) {
          get().say("Wait: the DSP is switching");
          return;
        }
        // a browser that cannot show a running phone (its screen is handed to the core's worker): said, with which
        // feature and from which versions, and nothing started
        const lacks = core.phoneLacks?.() ?? null;
        if (lacks !== null) {
          get().say(lacks, true);
          return;
        }
        if (k !== get().selected) get().select(k);
        const s = get();
        const panel = panelOf(s.library, k);
        if (k.startsWith("phone:") && cardOf(s, k) === undefined) {
          s.say("This phone is gone: its files were deleted", true);
          return;
        }
        if (!panel?.face || panel.why !== null) {
          s.say(
            panel?.why != null ? `This flash image cannot run: ${panel.why}.` : "That flash image cannot run",
            true,
          );
          return;
        }
        const wrong = checkOptions(s.draft);
        if (wrong !== null) {
          s.say(wrong, true);
          return;
        }
        // never the stand-in for a program it has not admitted: the image's build's default first
        const allowed = dspAllowed(s, k, s.dsp);
        if (allowed !== s.dsp && core.setDsp) {
          await s.setDsp(allowed);
          if (get().dsp !== allowed) return;
        }
        // kept under another machine behaviour: asked first — keep it as it is, or start it afresh. Not where it starts
        // from a snapshot: its kept memory is not what runs
        const other = s.library?.kept_behaviours.find(([kk]) => kk === k);
        if (!keep && typeof from !== "object" && other !== undefined && panel.kept) {
          set({
            keptAsk: { key: k, behaviour: other[1], ours: s.library?.machine_behaviour ?? 0 },
            dialog: "kept",
          });
          return;
        }
        // another tab of this browser runs it: asked first (taken over here, or not); started unasked if that tab lets
        // it go within the wait (a tab that ended)
        const lock = owned ? null : lockOfKey(k);
        if (lock !== null && (await heldElsewhere(lock))) {
          set({ heldAsk: { key: k, lock, keep, from }, dialog: "held" });
          void freeWithin(lock, HELD_WAIT_MS, () => get().heldAsk?.key !== k).then((free) => {
            if (free && get().heldAsk?.key === k) {
              set({ heldAsk: null, dialog: null });
              void get().powerOn(k, keep, from, true);
            }
          });
          return;
        }
        const options = { ...s.draft };
        const context = deps.audio();
        if (context) {
          soundTo(s, context);
          // the page's sound held back or let through, as the page says (`deps.onAudio`, below)
          if (hostCan(s, "page_audio")) {
            heard = context;
            set({
              soundHeld:
                told?.context === context ? told.held : context.state !== "running" && context.state !== "closed",
            });
          }
        }
        // the host's own camera and microphone (`host_capture`): named to the core before the phone opens, no prompt
        const hostLive = hostCan(s, "host_capture") && (options.camera === "live" || options.mic_file === "live");
        if (hostLive) {
          const liveWrong = await s.attachLive();
          if (liveWrong !== null) {
            s.say(liveWrong, true);
            return;
          }
        }
        // this device's camera and microphone, live: given to the core before the phone opens; the browser may ask the
        // person first, so the wait is said and can be given up (never a Power on that does nothing)
        if (!hostLive && (options.camera === "live" || options.mic_file === "live")) {
          powering = true;
          const turn = ++powerTurn;
          const which =
            options.camera === "live" && options.mic_file === "live"
              ? "camera and microphone"
              : options.camera === "live"
                ? "camera"
                : "microphone";
          const waiting = `Allow your ${which} in the browser's prompt to start`;
          set({ waiting, message: { text: waiting, error: false } });
          const liveWrong = await s.attachLive().finally(() => {
            if (turn === powerTurn) {
              powering = false;
              set({ waiting: null });
            }
          });
          if (turn !== powerTurn) {
            // given up meanwhile: what the browser gave at last is let go
            get().detachLive();
            return;
          }
          if (liveWrong !== null) {
            s.say(liveWrong, true);
            return;
          }
        }
        const name = nameOf(s.library, k, s.support);
        s.forgetContent();
        s.forgetMms();
        s.forgetMail();
        s.forgetSync();
        s.forgetFiles();
        s.forgetPersonal();
        forgetLog();
        set({
          message: { text: `Starting ${name}…`, error: false },
          notice: null,
          oldSnapshot: null,
          earlierRun: null,
          dialog: null,
          // the menu at Actions, whichever section the last phone was left at, and its sheet not over the phone
          menu: {
            ...get().menu,
            sheetOpen: false,
            toPhone: false,
            section: "actions",
            group: null,
          },
          phone: {
            key: k,
            options,
            started: { camera: options.camera, mic_file: options.mic_file },
            face: panel.face,
            folder: "",
            status: pulseApart(emptyStatus())[1],
            restores: 0,
            state: "opening",
            rewind: null,
            // the options' size until the view has measured the stage (its first frame is laid out at the size's)
            scale: options.scale === 0 ? 1 : clampScale(options.scale),
            size: options.scale === 0 ? "fit" : { n: clampScale(options.scale), above: false },
            measure: null,
            photo: photoShown(panel.face, options.look, options.skin),
            session: ++sessions,
            startAsk: startAsked(from),
          },
          ...NOTHING_SAID,
          starting: null,
        });
        await openIt(k, options, from);
      },

      async restart(from, change) {
        const p = get().phone;
        if (!p) return;
        closesAsked++;
        core.closePhone();
        get().forgetContent();
        // the operator's Sync service starts with the phone; one a snapshot brings tells what it keeps
        get().forgetSync();
        // the core was gone: the one in its place has no sound yet, and none of this device's camera and microphone
        if (typeof p.state === "object" && "panicked" in p.state) {
          if (heard !== null) soundTo(get(), heard);
          get().detachLive();
          if (p.options.camera === "live" || p.options.mic_file === "live") {
            const wrong = await get().attachLive();
            if (wrong !== null) get().showNotice({ text: wrong, error: true });
          }
        }
        // another DSP: the core's other module, between the close and the open (*Restart now*); never the stand-in for a
        // program it has not admitted (the phone's image's offer, as at power-on)
        const asked =
          change?.dsp === undefined ? undefined : dspAllowed(get(), cardOf(get(), p.key)?.image ?? p.key, change.dsp);
        if (asked !== undefined && asked !== get().dsp && core.setDsp) {
          set({ phone: { ...p, state: "opening" }, dspBusy: true });
          try {
            await core.setDsp(asked);
            deps.prefs.set(DSP_KEY, asked);
            set({ dsp: asked, dspBusy: false, info: await core.ready(), gateway: null });
          } catch (e) {
            set({ dsp: core.dsp(), dspBusy: false });
            get().showNotice({ text: `The DSP was not switched: ${errorText(e)}`, error: true });
          }
        }
        if (change?.off !== undefined) {
          set({ phone: { ...p, state: "opening", off: true } });
          await change.off();
        }
        const options = change?.options ?? p.options;
        // nobody moved the phone's lid or switched its telephone off: it goes on as it was; a start a person asks for
        // is one from switched off
        const { pose, telephone } = p.status;
        const left =
          change === undefined
            ? undefined
            : { ...(pose === undefined ? {} : { pose }), ...(telephone === undefined ? {} : { telephone }) };
        forgetLog();
        set({
          dialog: null,
          notice: null,
          oldSnapshot: null,
          earlierRun: null,
          phone: {
            ...p,
            started: { camera: options.camera, mic_file: options.mic_file },
            status: pulseApart(emptyStatus())[1],
            restores: 0,
            state: "opening",
            rewind: null,
            popPortNext: null,
            session: ++sessions,
            startAsk: startAsked(from),
            options,
            photo: photoShown(p.face, options.look, options.skin),
          },
          ...NOTHING_SAID,
        });
        await openIt(p.key, options, from, left);
      },

      async answerHeld(take) {
        const ask = get().heldAsk;
        set({ heldAsk: null, dialog: null });
        if (!take || ask === null) return;
        await takeOver(ask.lock);
        await get().powerOn(ask.key, ask.keep, ask.from, true);
      },

      async answerKept(keep) {
        const ask = get().keptAsk;
        set({ keptAsk: null, dialog: null });
        if (!ask) return;
        if (keep) {
          await get().powerOn(ask.key, true);
          return;
        }
        // reset: the kept state goes, then the phone starts afresh; one that is not reset is not started
        if (await get().reset(ask.key)) await get().powerOn(ask.key, true);
      },

      cancelPowerOn() {
        if (!powering) return;
        powerTurn++;
        powering = false;
        set({ waiting: null, starting: null });
        get().detachLive();
        get().say("Not started");
      },

      async setDsp(dsp) {
        const s = get();
        if (dsp === s.dsp && !s.dspBusy) {
          deps.prefs.set(DSP_KEY, dsp);
          return;
        }
        if (s.phone) {
          s.say("Stop the phone first", true);
          return;
        }
        // the core's worker is started again: a pre-built image coming down would be cut (it resumes, but say so first)
        if (Object.values(s.images.transfers).some((t) => t.kind === "running")) {
          s.say("Wait for the download to finish", true);
          return;
        }
        if (s.dspBusy || !core.setDsp) {
          if (!core.setDsp) s.say("This emulator runs one DSP only", true);
          return;
        }
        // a host that keeps the choice runs either DSP itself (`host_dsp`): nothing to download
        const kept = hostCan(s, "host_dsp");
        set({
          dspBusy: true,
          message: {
            text: kept
              ? `Switching to ${dsp === "lle" ? "LLE" : "HLE"}…`
              : dsp === "lle"
                ? "Loading LLE (about 1.8 MB the first time)…"
                : "Loading HLE…",
            error: false,
          },
        });
        try {
          await core.setDsp(dsp);
          deps.prefs.set(DSP_KEY, dsp);
          // kept where the host keeps it (the desktop's dsp.toml)
          if (kept) core.keepDsp?.(dsp);
          const info = await core.ready();
          set({
            dsp,
            dspBusy: false,
            info,
            message: { text: dsp === "lle" ? "DSP: LLE" : "DSP: HLE", error: false },
          });
          set({ keymap: await core.keymap() });
          // the new core has its own registry's listing to make
          if (get().images.shown) void get().listImages();
        } catch (e) {
          set({
            dsp: core.dsp(),
            dspBusy: false,
            message: { text: `The DSP was not switched: ${errorText(e)}`, error: true },
          });
        }
      },

      async setFamily(family) {
        const s = get();
        if (!core.setFamily || family === s.family) return;
        if (family !== null && !(core.families?.() ?? []).includes(family)) return;
        if (s.phone) {
          s.say("Stop the phone first", true);
          return;
        }
        // the core's worker is started again: a pre-built image coming down would be cut (it resumes, but say so first)
        if (Object.values(s.images.transfers).some((t) => t.kind === "running")) {
          s.say("Wait for the download to finish", true);
          return;
        }
        if (s.dspBusy) return;
        const onPage = s.route === "model" ? s.flow.product : null;
        const model = familyModel(s.support, family ?? s.family, onPage);
        set({ dspBusy: true, message: { text: `Loading the ${model}…`, error: false } });
        try {
          await core.setFamily(family);
          deps.prefs.set(FAMILY_KEY, family ?? "");
          const info = await core.ready();
          const lib = get().library;
          set({
            family,
            dspBusy: false,
            info,
            message: { text: `Ready for the ${model}`, error: false },
            library: lib && unjudged(lib, family),
          });
          set({ keymap: await core.keymap() });
          // the new core lists the library itself, and has its own registry's listing to make
          get().refresh();
          if (get().images.shown) void get().listImages();
        } catch (e) {
          set({
            family: core.family?.() ?? null,
            dspBusy: false,
            message: { text: `The ${model} did not load: ${errorText(e)}`, error: true },
          });
        }
      },

      saveSound(name) {
        const t = get().sounds.find((x) => x.name === name);
        if (!t) return;
        const mark = (savedTo?: string) => {
          set({
            sounds: get().sounds.map((x) =>
              x.name === name ? { ...x, saved: true, ...(savedTo ? { savedTo } : {}) } : x,
            ),
          });
        };
        // a host with its own dialogs: a copy where its save dialog says (a cancel leaves the line as it was); a
        // browser: its download
        if (hostCan(get(), "host_dialogs") && core.saveSound) {
          // its failure said once: the core's words already come as an error notice
          void saidOnce(async () => {
            const path = await core.saveSound?.(name);
            if (path) mark(path);
          });
          return;
        }
        deps.save({ name: t.name, blob: t.blob });
        mark();
      },

      playSound(name) {
        const t = get().sounds.find((x) => x.name === name);
        if (!t || !deps.playSound) return;
        get().stopSound();
        const turn = ++playTurn;
        // said at once (the sound is read first): its row shows Stop
        set({ playing: { name, seconds: t.seconds, started: deps.now() } });
        deps.playSound(t.blob).then(
          (h) => {
            if (turn !== playTurn) {
              h.stop();
              return;
            }
            heardTake = h;
            set({ playing: { name, seconds: h.seconds, started: deps.now() } });
            void h.ended.then(() => {
              if (turn !== playTurn) return;
              heardTake = null;
              set({ playing: null });
            });
          },
          (e: unknown) => {
            if (turn !== playTurn) return;
            set({ playing: null });
            get().say(`${name} did not play: ${errorText(e)}`, true);
          },
        );
      },

      stopSound() {
        ++playTurn;
        const h = heardTake;
        heardTake = null;
        h?.stop();
        if (get().playing !== null) set({ playing: null });
      },

      stop(force = false, note, deleting = false) {
        const p = get().phone;
        if (!p) return;
        // asked first: what stopping does said, a snapshot and the firmware's own switching off offered; a phone
        // stopped by a failure goes at once
        if (!force && !failed(p.state)) {
          set({ ask: { kind: "stop", key: p.key }, stopProblem: null });
          return;
        }
        set({ ask: null, stopProblem: null });
        if (!deleting) get().keepMoved();
        // what waited for a restart is kept with the phone: its next start has it
        const { options: waits, dsp } = get().pending;
        const options = { ...p.options, ...waits };
        if (!deleting && Object.keys(waits).length > 0 && checkOptions(options) === null)
          remembered(p.key, options, waits);
        if (!deleting && dsp !== null) core.editPhone(p.key, { dsp });
        get().closePhone(note, deleting);
        // Home, whichever page it was started from: its *Saved* lists the phone, with the stopped line; a model's page
        // keeps what it showed, a click away
        set({ route: "home", pending: { options: {}, dsp: null } });
      },

      closePhone(note, deleting = false) {
        const p = get().phone;
        if (!p) return;
        // a phone the core refused to start is not running there: nothing to close, and no library to wait for
        const refused = notStarted(p.state);
        core.focusLost();
        // the phone stops at once; its files are written after (a snapshot or a screenshot just taken among them), and
        // the core lists the library again when they are: said until then (a page reloaded meanwhile loses them)
        const name = cardOf(get(), p.key)?.name ?? null;
        const unsaved = unsavedOf(p.status, get().storageSilent);
        closedWords = {
          text: deleting
            ? `Stopped: deleting ${name ?? "the phone instance"}…`
            : `Stopped: ${name ?? "the phone"} ${
                !p.options.keep_state
                  ? "keeps no memory"
                  : unsaved === null
                    ? "is saved"
                    : unsaved.gone
                      ? "is gone, its files deleted"
                      : "wasn't being saved"
              }`,
          error: false,
        };
        if (note !== undefined) closedWords = { text: `${closedWords.text}. ${note}`, error: true };
        set({
          phone: null,
          ...NOTHING_SAID,
          dialog: null,
          notice: null,
          oldSnapshot: null,
          earlierRun: null,
          closing: !refused,
          // a Save of the phone waiting for its listing ends at the close's (`../model/options/saved.ts`)
          savesWaiting: startedOrStopped(get().savesWaiting, p.key),
          // no phone: the whole app's stage
          stage: stageFor((k) => deps.prefs.get(k), null, false, stageRule()),
          message: refused ? null : { text: deleting ? "Deleting…" : `Closing ${name ?? "the phone"}…`, error: false },
        });
        if (!refused) {
          closesAsked++;
          core.closePhone();
        }
        get().detachLive();
        get().forgetContent();
        get().forgetMms();
        get().forgetMail();
        get().forgetSync();
        get().forgetFiles();
        get().forgetPersonal();
      },

      phoneCommand(c) {
        const p = get().phone;
        if (!p || failed(p.state)) return;
        // what the menus show at once, before the machine's report comes back, and what a toggle is decided from
        // (`runCommand`): no status sent before the core took the command takes it back (the core's client holds the
        // pace asked for until its reports catch up: `@ngfxe/core`'s `pace.ts`)
        if (c.cmd === "pause" || c.cmd === "resume") patchPhone({ status: { ...p.status, paused: c.cmd === "pause" } });
        if (c.cmd === "full_speed") patchPhone({ status: { ...p.status, fast: c.on } });
        if (ANSWERED.has(c.cmd)) answerUntil = deps.now() + ANSWER_MS;
        core.command(c);
        const { dialog } = get();
        if (c.cmd === "settings" || BRINGS.has(dialog)) get().showPhone();
      },

      choosePopPort(want) {
        const p = get().phone;
        const port = p?.face.connectors.find((c) => c.kind === "pop-port");
        if (!p || port === undefined) return;
        // the one before is on its way out: only what goes in is chosen anew
        if (p.popPortNext != null) {
          patchPhone({ popPortNext: want === "" ? null : { ...p.popPortNext, accessory: want } });
          return;
        }
        const plug = (accessory: string) => {
          get().phoneCommand({ cmd: "plug", connector: port.id, accessory });
        };
        const { out, into } = popPortSteps(p.face, p.status, want);
        if (into !== null && out.length > 0) patchPhone({ popPortNext: { accessory: into, since: null } });
        out.forEach(plug);
        if (into !== null && out.length === 0) plug(into);
      },

      runCommand(c) {
        runWindowCommand(get(), c);
      },

      setScale(scale, options = false) {
        const p = get().phone;
        if (!p) return;
        if (get().cameBack !== null) set({ cameBack: null });
        // before the stage is measured: the scale shown stands for the fit
        const m = p.measure ?? { fit: p.scale, real: null };
        const size: Size =
          scale === "fit" || scale === "real" ? scale : options ? optionsSize(scale, m) : chosen(scale, m.fit);
        if (options) get().forgetSizes(p.key);
        else {
          const at = sizeKey(p.key, p.measure?.tall ?? true);
          deps.prefs.set(at, keptText(deps.prefs.get(at), size, p.measure?.pose));
        }
        patchPhone({ size, scale: shownScale(size, m) });
      },

      placeScale(m, grow) {
        const p = get().phone;
        if (!p) return;
        // first laid out, or turned, or a communicator opened or closed: the size kept for this, else the options'; Fit
        // for a phone that the page itself started again
        const turned = !sameKept(p.measure, m);
        const size = !turned
          ? p.size
          : get().cameBack?.key === p.key
            ? "fit"
            : (keptSize(deps.prefs.get(sizeKey(p.key, m.tall)), m.pose) ?? optionsSize(p.options.scale, m));
        const scale = nextScale(p.scale, shownScale(size, m), grow || turned);
        if (p.measure !== null && sameMeasure(p.measure, m) && sameSize(size, p.size) && scale === p.scale) return;
        patchPhone({ measure: m, size, scale });
      },

      forgetSizes(key) {
        for (const tall of [true, false])
          if (deps.prefs.get(sizeKey(key, tall))) deps.prefs.set(sizeKey(key, tall), "");
      },

      setMonitorDpi(dpi) {
        if (get().monitorDpi !== dpi) set({ monitorDpi: dpi });
      },

      setLook(look, skin) {
        const p = get().phone;
        if (!p) return;
        const options = { ...p.options, look, skin };
        patchPhone({ options, photo: photoShown(p.face, look, skin) });
        // kept in the phone's options (the next Power on shows it so), and in the options the launcher shows
        remembered(p.key, options, { look, skin });
      },

      setViews(views, said) {
        const p = get().phone;
        if (!p) return;
        const options = { ...p.options, views: [...views] };
        patchPhone({ options });
        remembered(p.key, options, { views: [...views] });
        if (said !== undefined) get().showNotice({ text: said, error: false });
      },

      setPose(pose) {
        const p = get().phone;
        const to = p?.face.poses[pose];
        if (!p || to === undefined || shownPose(p) === pose) return;
        // a position the phone's software is told of: the machine's lid moves, and the page follows its status
        if (to.sensed) {
          // it starts: taken as it runs, and by a second press before that taken back
          if (p.state === "opening") patchPhone({ poseWaits: p.poseWaits === pose ? null : pose });
          else if (p.status.paused) get().showNotice({ text: "Resume the phone first", error: false });
          else {
            noteMoved(to);
            core.command({ cmd: "pose", pose });
          }
          return;
        }
        noteMoved(to);
        patchPhone({ pose });
        get().showNotice({ text: poseWords(to), error: false, quiet: true });
      },

      photoFailed() {
        patchPhone({ photo: false });
      },

      viewFailed(view, title) {
        const p = get().phone;
        if (!p || p.lostViews?.includes(view) === true) return;
        patchPhone({ lostViews: [...(p.lostViews ?? []), view] });
        get().showNotice({
          text: `${title} not loaded`,
          error: true,
        });
      },

      setMode(m) {
        deps.prefs.set(MODE_KEY, m);
        set({ mode: m });
      },
      setCounts(on) {
        deps.prefs.set(COUNTS_KEY, on ? "on" : "off");
        set({ counts: on });
      },

      setHue(a) {
        deps.prefs.set(HUE_KEY, a);
        set({ hue: a });
      },

      setStage(s) {
        // kept for the running phone's model, else for the whole app
        const product = productNow();
        deps.prefs.set(product === null ? STAGE_KEY : stageKey(product), s);
        set({ stage: stageNow() });
      },

      setAudioQueue(q) {
        if (q === get().audioQueue) return;
        // the browser keeps its own; a host that keeps one (the desktop's `audio.toml`) keeps it from the command
        if (get().info?.audioQueue == null) deps.prefs.set(AUDIO_QUEUE_KEY, String(q));
        set({ audioQueue: q });
        if (q === "adaptive") core.setAudioQueue(queueMsOf(q), undefined, true);
        else core.setAudioQueue(q);
      },

      say(text, error = false) {
        set({ message: { text, error }, ...(error ? { errorSaid: true } : {}) });
      },

      copyText(text, what) {
        const clipboard = typeof navigator === "undefined" ? undefined : navigator.clipboard;
        if (clipboard === undefined) {
          get().showNotice({ text: "Not copied: this browser has no clipboard access here", error: true });
          return;
        }
        void clipboard.writeText(text).then(
          () => {
            get().showNotice({ text: `${what} copied`, error: false });
          },
          (e: unknown) => {
            get().showNotice({ text: `Not copied: ${errorText(e)}`, error: true });
          },
        );
      },
      showNotice(n) {
        diag.notices.push({ at: diagNow(), text: n.text, error: n.error });
        if (n.error) set({ errorSaid: true });
        // Stop's snapshot failing: its dialog says so, once. One the downloads have all the same stops the phone: this
        // is said then
        if (n.error && get().stopSaving && noticeSubject(n.text) !== "snapshot") return;
        // a phone or an image not deleted, or a phone not reset: what waits for the core says why, once, in its name
        if (n.not_deleted) return;
        // another version's snapshot not loaded: its dialog says so, with what can be made of it
        if (n.old_snapshot && get().phone) {
          answerUntil = 0;
          set({ oldSnapshot: n.old_snapshot });
          return;
        }
        // its own from an earlier run: whether the phone is to go on from there is asked
        if (n.earlier_run && get().phone) {
          answerUntil = 0;
          set({ earlierRun: n.earlier_run });
          return;
        }
        if (!get().phone) {
          // a snapshot not loaded into a phone that has stopped since: of no matter now
          if (noticeSubject(n.text) !== "load") get().say(n.text, n.error);
          return;
        }
        noticeId++;
        // the phone's own answer to an earlier command is one too, and takes no other command's place
        const answers = n.late === true || deps.now() <= answerUntil;
        if (n.late !== true) answerUntil = 0;
        set({ notice: { ...n, id: noticeId, until: deps.now() + noticeMs(n.text, answers), answers } });
      },

      clearNotice(id) {
        if (get().notice?.id === id) set({ notice: null });
      },

      closeOldSnapshot() {
        set({ oldSnapshot: null });
      },

      closeEarlierRun() {
        set({ earlierRun: null });
      },

      reloadKeymap() {
        core.reloadKeymap();
      },

      async saveKeymap(text) {
        const info = await core.saveKeymap(text);
        set({ keymap: info, shortcuts: core.shortcuts() });
        return info;
      },

      noteKey(line) {
        set({ keyLog: [...get().keyLog, line].slice(-KEY_LOG) });
      },

      ...liveSlice(set, get, core, deps),
      ...feelSlice(set, get, deps),
    };
  });
  // the page's sound as it changes: held back or let through; a new context (the page replaced one that could not play
  // again, as on iOS back from the background) given to the core, its sound's worklet made on it with the queue as
  // chosen, and to the live microphone, which shares it
  deps.onAudio?.((context, held) => {
    told = { context, held };
    if (heard === null) return;
    const s = store.getState();
    if (context !== heard) {
      heard = context;
      soundTo(s, context);
      s.moveLiveSound(context);
    }
    store.setState({ soundHeld: held });
  });
  // a model's page left (Home, the skins): the files given for its builds are let go, so its cards go with them, and a
  // build again starts from its installer given again
  store.subscribe((s, before) => {
    if (before.route === "model" && s.route !== "model") s.letGoFiles();
  });
  // what the phone's own list says of a program the queue sent
  watchListed(core, store, (item, there) => core.queue?.({ op: "listed", item, there }));
  // the vibra motor as the page shows it, from the status's report
  followMotor(store);
  // the device's vibration and the buzz with the phone's vibra, as its sound is heard where the page plays it (the
  // buzz kept ready while an on is on the sound's way)
  if (deps.haptics)
    followVibra(
      store,
      deps.haptics,
      (f) => core.onVibraHeard(f),
      (f) => core.onVibraAhead(f),
    );
  return store;
}

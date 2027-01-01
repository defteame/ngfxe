// SPDX-License-Identifier: MPL-2.0
// The phones, their firmware images, snapshots and configuration: the store's own slice, spread into `store.ts`. It
// holds where the app is (Home, a model's page, a new phone's dialog over it), the firmware this ngfxe runs and builds
// (the core's table), each phone's snapshots, the sheets and questions Home and a model's page open, the running
// phone's configuration by its three kinds (Live: applied and kept at once; On restart: held in the restart bar until
// *Restart now*; Fixed), the files offered for a build and each build's progress. Everything the person makes stays in
// the core's storage: the slice asks, the core keeps.

import { CONFIG_ITEMS } from "@ngfxe/core";
import type { StoreApi } from "zustand/vanilla";

import type {
  ConfigItem,
  Core,
  Face,
  FirmwareFile,
  ImageCard,
  ImportFile,
  OldSnapshot,
  PhoneCard,
  PhoneOptions,
  RestartFrom,
  RevisionSupport,
  SnapshotInfo,
  DspMode,
} from "../core/types";
import { ALL_PHONES } from "../model/home/words";
import { allowedBy, dspAllowed, firmwareOf, notOffered, unbroken } from "../model/library/models";
import { offeredFor } from "../model/library/packageFiles";
import { formOfBytes, formsOf, MAGIC_BYTES } from "../model/library/packageForms";
import { chosenEntry, referenceOf, variantName } from "../model/library/variants";
import { DEFAULT_DSP } from "../model/options/dsp";
import { NEW_CARD_DEFAULT, newCardOf } from "../model/files/memoryCard";
import { unitsKept } from "../model/files/words";
import { inDesktop } from "../core/env";
import { internetViaServer } from "../core/flags";
import { readListen, samePort, writeListen } from "../model/options/links";
import { checkOptions, defaultOptions, defaultsFor } from "../model/options/options";
import { overSaved, save, startedOrStopped } from "../model/options/saved";
import { isMediaField, mediaSplit } from "../model/options/mediaLive";
import { keptSounds, soundsKeptOf } from "../model/options/soundsKept";
import { within } from "../shared/lib/deadline";
import { afterColon, errorText } from "../shared/lib/text";
import { hostCan } from "./can";
import type { AppState, Flow, PhoneSession, PhonesSlice } from "./state";
import { refusalWords, where } from "../model/library/words";
import { hasPowerKey, powerKeyOf } from "../model/skin/keys";
import { powerWaits } from "../model/skin/power";
import type { SummaryHost } from "../model/options/summary";
import { oldSnapshot } from "../model/status/status";
import { unsavedOf } from "../model/status/storageWords";
import { elsewhere, familyOfPhone, familyOfferedFor, readBy, whyNot } from "../model/library/families";

/** How long *Switch off and stop* waits for the phone to switch itself off, in the machine's time (the power key held
 *  1.5 s, then the firmware's own shutdown). */
export const SWITCH_OFF_MS = 20_000;
/** How long the phone's state says that its telephone is being switched on, in the machine's time: longer than the core
 *  tries, which says itself that it gave up. */
export const TELEPHONE_ON_MS = 65_000;
/** …given up sooner when the machine's time has not moved for this long of the page's (a stalled machine). A machine
 *  far slower than real time is waited for: on a loaded host a shutdown of a few seconds of machine time took over a
 *  minute of page time. */
export const SWITCH_OFF_STALL_MS = 20_000;
/** …and at most this long of the page's time (a hang guard). */
export const SWITCH_OFF_WALL_MS = 600_000;

/** Whether *Switch off and stop* waits on: the machine ran `ran` ms since the power key, its time has stood still for
 *  `still` ms of the page's, and the wait has lasted `waited` ms. */
export function switchOffWaits(ran: number, still: number, waited: number): boolean {
  return ran < SWITCH_OFF_MS && still < SWITCH_OFF_STALL_MS && waited < SWITCH_OFF_WALL_MS;
}
/** How long *Stop and delete this phone instance* waits for the stopped phone's files to be written before asking for
 *  the deletion anyway, and how long for the deletion's answer, milliseconds. */
const DELETE_CLOSE_MS = 60_000;
/** How long a phone's start waits for a phone stopped just before it to close (its files written, the library listed
 *  again) before it starts anyway, milliseconds. */
const START_CLOSE_MS = 60_000;
const DELETE_ANSWER_MS = 30_000;

/** How long what needs a family's module (an import of its image, *Try it*, its phone's Start) waits for a module being
 *  loaded before it loads the family's, ms. */
export const FAMILY_WAIT_MS = 60_000;

/** How long the library of a module just loaded is waited for before it is said not to have come, ms. */
export const LISTING_WAIT_MS = 60_000;

/** Why no phone is made of a flash image nobody has read yet. */
const NOT_READ = "This flash image is not read yet. Wait a moment, then press Start again.";

/** A moment for a snapshot's name: `2026-10-01 14:13` (UTC, as snapshot names are stamped). */
function momentNow(): string {
  return new Date().toISOString().slice(0, 16).replace("T", " ");
}

/** The configuration's rows (the core's table). */
const ITEMS: readonly ConfigItem[] = CONFIG_ITEMS;

/** An option's row by its id, with this device's camera and microphone in the host's words (the core's table has the
 *  desktop's *Use this computer's camera*; a browser's page says *Use this device's camera*). */
export function itemOf(id: string): ConfigItem | undefined {
  const item = ITEMS.find((i) => i.id === id);
  if ((item?.id === "live_camera" || item?.id === "live_mic") && !inDesktop())
    return { ...item, label: item.label.replace("this computer's", "this device's") };
  return item;
}

/** A phone's card by its key; the running one's as last listed where its files were deleted under it. */
export function cardOf(
  s: Pick<AppState, "library"> & { phone?: Pick<PhoneSession, "key" | "card"> | null },
  key: string | null,
): PhoneCard | undefined {
  if (key === null) return undefined;
  return s.library?.phones.find((p) => p.key === key) ?? (key === s.phone?.key ? s.phone.card : undefined);
}

/** Whether the phone of snapshot `old` can be set to the DSP it was made with (its image offers it). */
export function dspBack(s: Pick<AppState, "library" | "support">, old: OldSnapshot | null | undefined): boolean {
  if (old?.lle == null) return false;
  const its: DspMode = old.lle ? "lle" : "hle";
  return dspAllowed(s, cardOf(s, old.key)?.image, its) === its;
}

/** A phone's firmware as its image's list names it (`firmwareOf`), whether or not the image is still here, its version
 *  kept whole on its line (`unbroken`). */
export function phoneFirmware(s: Pick<AppState, "library" | "support">, p: PhoneCard): string {
  return unbroken(firmwareOf(s.support, imageOf(s, p.image ?? null)?.build, p.firmware));
}

/** An image's card by its key. */
export function imageOf(s: Pick<AppState, "library">, key: string | null): ImageCard | undefined {
  if (key === null) return undefined;
  return s.library?.images.find((i) => i.key === key);
}

/** What the library has of a flash image once the module that runs it has read it. */
interface ImageFacts {
  card: ImageCard;
  /** Its phone as the core describes it: what a new phone starts with goes by it (a slot for a memory card, whether its
   *  browser reads the web's pages as they come). */
  face: Face;
}

/** The facts of the flash image `image` a new phone is made by; null until the library has them, which says nothing of
 *  the phone: never taken for one without what its face tells. */
export function imageFacts(
  s: Pick<AppState, "library" | "families" | "family">,
  image: string | null,
): ImageFacts | null {
  const card = imageOf(s, image);
  const face = s.library?.panels.find(([k]) => k === image)?.[1].face ?? null;
  return card === undefined || face === null || elsewhere(card, s) ? null : { card, face };
}

/** The options a phone runs with: a Save's that the core has not listed yet (`savesWaiting`), else its own as the
 *  library lists them, else the library's defaults. */
function phoneOptions(s: Pick<AppState, "library" | "savesWaiting">, key: string): PhoneOptions {
  const own = s.savesWaiting[key]?.options ?? s.library?.options.find(([k]) => k === key)?.[1];
  return { ...(own ?? s.library?.defaults ?? defaultOptions()) };
}

/** Whether the phone `key` starts from Home with a memory it kept: it has one, its options keep it (else it starts from
 *  its flash image, whatever its folder holds), and nothing stands in the way of a start. */
export function startsAsSaved(s: Pick<AppState, "library" | "savesWaiting">, key: string | undefined): boolean {
  const card = s.library?.phones.find((p) => p.key === key);
  return card !== undefined && card.memory && card.why == null && phoneOptions(s, card.key).keep_state;
}

/** The flow's first empty answers. */
function flow0(): Flow {
  return {
    product: null,
    board: null,
    image: null,
    name: "",
    options: defaultOptions(),
    // a new phone's: LLE, the phone's own DSP code; a flow holds it to its image's build's offer when it starts
    dsp: DEFAULT_DSP,
    busy: false,
    error: null,
    configuring: false,
    card: NEW_CARD_DEFAULT,
    cardFiles: [],
  };
}

/** The options a new phone of the board `board` starts with, from `base` (a new phone's defaults, `DEFAULT_OPTIONS`,
 *  never the options a phone last used): its product's default skin and view, the network's default codec, and the
 *  internet beyond the operator and the direct connections only where the host has them (a page whose environment names
 *  no relay has neither). */
export function forNewPhone(
  s: Pick<AppState, "info" | "gateway">,
  base: PhoneOptions,
  board: string | null,
): PhoneOptions {
  const net = hostCan(s, "internet") && s.gateway?.internetOff == null;
  const own = net && hostCan(s, "relay") && s.gateway?.relayOff == null;
  return {
    ...base,
    internet_host: base.internet_host && net,
    relay: base.relay && own,
    board: board ?? "",
    codec: "",
    skin: "",
    views: [],
  };
}

/** The name given to a new phone of the firmware image `image`: its model and firmware as the factory's table spells
 *  them (the core makes it unique). */
export function newPhoneName(s: Pick<AppState, "library" | "support">, image: string): string {
  const img = imageOf(s, image);
  return img
    ? `${img.model.replace(` (${img.product})`, "")} ${firmwareOf(s.support, img.build, img.firmware)}`
    : "My phone";
}

/** The look a phone instance last chose (`package/look`; "" for its product's default): the skin its options keep,
 *  which it starts with, so its card on Home shows it as it runs. */
export function phoneSkin(s: Pick<AppState, "library" | "savesWaiting">, key: string): string {
  return phoneOptions(s, key).skin;
}

/** The running phone's name: its card's, else (a phone started straight from its flash image, which has no card) the
 *  name a new phone of that image would get; null for neither. */
export function phoneName(
  s: Pick<AppState, "library" | "support"> & Partial<Pick<AppState, "phone">>,
  key: string,
): string | null {
  return cardOf(s, key)?.name ?? (imageOf(s, key) ? newPhoneName(s, key) : null);
}

/** What the host gives a new phone's options, in the summaries' terms: the internet beyond the operator (through
 *  ngfxe's gateway in a browser whose page names its relay, else through this computer) and the relay (the direct
 *  connections), where the host has them (`forNewPhone`). */
export function summaryHost(s: Pick<AppState, "info" | "gateway">): Pick<SummaryHost, "internet" | "relay"> {
  const net = hostCan(s, "internet") && s.gateway?.internetOff == null;
  return {
    internet: net ? (internetViaServer() ? "server" : "computer") : null,
    relay: net && hostCan(s, "relay") && s.gateway?.relayOff == null,
  };
}

/** The keys of the options whose kind is `kind` (the table's fields). */
function fieldsOf(kind: ConfigItem["kind"]): Set<string> {
  return new Set(ITEMS.filter((i) => i.field && i.kind === kind).map((i) => i.id));
}

/** The changed fields of `patch` against `now`. */
function changed(now: PhoneOptions, patch: Partial<PhoneOptions>): (keyof PhoneOptions)[] {
  return (Object.keys(patch) as (keyof PhoneOptions)[]).filter((k) => patch[k] !== now[k]);
}

/** A model's hardware revisions (the core's table). */
const NO_REVISIONS: readonly RevisionSupport[] = [];

export function revisionsOf(s: Pick<AppState, "support">, product: string | null): readonly RevisionSupport[] {
  return s.support?.models.find((m) => m.product === product)?.revisions ?? NO_REVISIONS;
}

/** Nothing the person opened over the page: no question, no window, no palette. */
const NOTHING_OVER = {
  ask: null,
  sheet: null,
  dialog: null,
  palette: false,
  filesOpen: null,
  exportOpen: null,
  instanceOpen: null,
  cardOpen: null,
  cardAsk: null,
  cardMissing: null,
} as const satisfies Partial<AppState>;

/** Whether something the person opened stands over the page. */
const somethingOver = (s: AppState): boolean =>
  (Object.keys(NOTHING_OVER) as (keyof typeof NOTHING_OVER)[]).some((k) => s[k] !== NOTHING_OVER[k]);

/** How long what a slider moves on the running phone settles before it is kept with the phone, milliseconds. */
export const SETTLED_MS = 500;

export function phonesSlice(core: Core, set: StoreApi<AppState>["setState"], get: () => AppState): PhonesSlice {
  const patchFlow = (p: Partial<Flow>) => {
    set({ flow: { ...get().flow, ...p } });
  };
  /** The revision a model's build is for, at first: its first that runs (none known yet: null). */
  const firstRuns = (product: string): string | null => revisionsOf(get(), product).find((r) => r.runs)?.board ?? null;
  /** What a slider moves on the running phone, the settings of its world and its LCD's strength, kept with it once they
   *  stop moving (a slider sends each step; the phone's record is written once, `SETTLED_MS` after the last), or as
   *  the phone stops (`keepMoved`). */
  let settledTimer: ReturnType<typeof setTimeout> | undefined;
  let moved: string | null = null;
  const keepSettled = (key: string) => {
    clearTimeout(settledTimer);
    moved = key;
    settledTimer = setTimeout(() => {
      get().keepMoved();
    }, SETTLED_MS);
  };
  /** A phone's telephone is being switched, said until it is (`PhoneSession.telephoneTo`). */
  const turnTelephone = (on: boolean) => {
    set(({ phone, pulse }) =>
      phone === null ? {} : { phone: { ...phone, telephoneTo: { on, since: pulse.guest_ms } } },
    );
  };
  const keepSnapshots = (key: string, list: SnapshotInfo[]) => {
    set({ snapshotsOf: { ...get().snapshotsOf, [key]: list } });
  };
  core.on("snapshots", ({ key, list }) => {
    keepSnapshots(key, list);
  });
  core.on("build", ({ build, progress }) => {
    set({ builds: { ...get().builds, [build]: progress } });
  });
  /** Files the page shows no more: the core's copies of them go. */
  const letGo = (files: readonly FirmwareFile[]) => {
    if (files.length > 0) core.letGoFirmware?.(files.map((f) => f.path));
  };
  const offer = (found: FirmwareFile[]) => {
    // the model the files build (the core's table), where they belong to one; the one whose page shows, where they
    // build it among others (a folder with several phones' installers)
    const builds = found.flatMap((f) => f.builds);
    const { route, flow, phone } = get();
    const owners = (get().support?.models ?? []).filter((m) => m.builds.some((b) => builds.includes(b.build)));
    const here = route === "model" ? owners.find((m) => m.product === flow.product) : undefined;
    const owner = (here ?? owners[0])?.product ?? null;
    // a drop goes by what it holds (firmware files dropped on Home, on another model's page, or on the desktop's
    // window): to its model's page, where the build shows them, unless a phone runs
    const elsewhere = route !== "model" || (owner !== null && owner !== flow.product);
    if (owner !== null && elsewhere && !phone) get().openModel(owner);
    // a file offered again replaces the earlier one of its name
    const kept = get().offered.filter((o) => !found.some((f) => f.name === o.name));
    letGo(get().offered.filter((o) => !kept.includes(o) && !found.some((f) => f.path === o.path)));
    // the files changed: the variants they offer are asked again
    set({ offered: [...kept, ...found], variants: {}, chosenVariant: {} });
    const shown = get().route === "model" ? get().flow.product : null;
    // on a model's page the build shows them: *New from firmware files* chosen
    if (shown !== null && found.length > 0) get().chooseView(shown, "package");
    else if (found.length > 0) {
      const names = found.map((f) => f.name).join(", ");
      const model = get().support?.models.find((m) => m.product === owner)?.model;
      get().say(
        owner !== null && model !== undefined
          ? `${names}: build ${found.length === 1 ? "it" : "them"} on the ${model}'s page`
          : `${names}: not buildable firmware`,
        owner === null,
      );
    }
  };
  core.on("offered", offer);
  /** Whether a press waits for its family's module and that module's library, and whether what it asked for is still
   *  wanted (an image's Start is not once its page is left). */
  let familyAsked = false;
  let stillWanted: () => boolean = () => true;
  /** The module of `family`, which the page offers apart, loaded for what needs it, and the library as it lists it:
   *  whether the core runs it now, with no phone on it yet. One being loaded is waited for first; why it did not load is
   *  `setFamily`'s to say. One press at a time: Start pressed again meanwhile, or another phone's Start or Configure…,
   *  does nothing; after one no longer `wanted` the next is served. */
  const familyFirst = async (family: string, wanted: () => boolean = () => true): Promise<boolean> => {
    while (familyAsked && !stillWanted() && wanted()) await new Promise((ok) => setTimeout(ok, 25));
    if (familyAsked || !wanted()) return false;
    familyAsked = true;
    stillWanted = wanted;
    try {
      const until = Date.now() + FAMILY_WAIT_MS;
      while (get().dspBusy && Date.now() < until) await new Promise((ok) => setTimeout(ok, 25));
      await get().setFamily(family);
      if (get().family !== family) return false;
      const library = await within(core.library(), LISTING_WAIT_MS, null);
      if (library === null) {
        get().say("The phones and flash images here could not be listed. Try again.", true);
        return false;
      }
      set({ library });
      return get().family === family && !get().phone;
    } finally {
      familyAsked = false;
    }
  };

  /** The facts of the flash image `image` (`imageFacts`), waited for where the library does not have them: its family's
   *  module first, then that module's own listing. Null once they are there, else why they did not come. `wanted`:
   *  whether what they are for still is. */
  const factsFirst = async (image: string, wanted?: () => boolean): Promise<string | null> => {
    const s = get();
    const family = familyOfferedFor(imageOf(s, image)?.product, s.families);
    if (family !== null && !readBy(s.library, image, family, s.family) && !(await familyFirst(family, wanted))) {
      // said already, by what did not go on
      const said = get().message;
      return said !== s.message && said?.error === true ? said.text : NOT_READ;
    }
    if (imageFacts(get(), image) !== null) return null;
    const card = imageOf(get(), image);
    if (card === undefined) return "This flash image is no longer here";
    const why = whyNot(card, get());
    return why === null ? NOT_READ : refusalWords(why, card.refusal);
  };

  /** `imageFacts` of the flow's flash image `image`, waited for where they are not there yet, the flow busy meanwhile.
   *  Null where they did not come: the flow says why. */
  const flowFacts = async (image: string): Promise<ImageFacts | null> => {
    const known = imageFacts(get(), image);
    if (known !== null) return known;
    patchFlow({ image, busy: true, error: null });
    const why = await factsFirst(image);
    const facts = imageFacts(get(), image);
    patchFlow({ busy: false, error: facts === null ? (why ?? NOT_READ) : null });
    return facts;
  };

  /** Whether a phone's start is under way: it is said, so that nothing asked for is lost without a word. */
  const phoneStarts = (): boolean => {
    const starts = get().starting;
    if (starts !== null) get().say(`${cardOf(get(), starts.key)?.name ?? "A phone"} is starting. Wait a moment.`);
    return starts !== null;
  };

  /** Whether a start under way, or a press waiting for its module, comes before what is asked for now. */
  const startsFirst = (): boolean => phoneStarts() || (familyAsked && stillWanted());

  /** A phone's Start, `startPhone`'s one at a time. */
  const start = async (key: string, from?: RestartFrom): Promise<void> => {
    // a phone stopped just before is closed first (its files written, the library listed again), so a phone starts
    // with what it was left with (a plug it kept while it ran: the car kit on its Pop-Port), never with a listing
    // made before the core kept it
    const until = Date.now() + START_CLOSE_MS;
    while (get().closing && Date.now() < until) await new Promise((ok) => setTimeout(ok, 25));
    let s = get();
    if (s.phone) return;
    // a phone of a family the page offers apart runs on its family's module: that module first (its card read again
    // from the library it lists), and its first listing where it has just been loaded for a phone brought in
    const family = s.library ? familyOfPhone(s.library, key, core.families?.() ?? []) : null;
    if (family !== null && !readBy(s.library, key, family, s.family)) {
      if (!(await familyFirst(family))) return;
      s = get();
    }
    const card = cardOf(s, key);
    if (card?.why != null) {
      s.say(notOffered(s.support, card.product) ? card.why : `${card.name} cannot start: ${card.why}`, true);
      return;
    }
    // a phone's DSP is its own (On restart): the core's other module first where it differs, never HLE for a program
    // it does not admit (the build's offer, its default)
    const asked: DspMode = card?.lle === true ? "lle" : "hle";
    const want: DspMode = card?.dsp != null ? allowedBy(card.dsp, asked) : dspAllowed(s, card?.image, asked);
    if (card && want !== s.dsp && core.setDsp) {
      await s.setDsp(want);
      if (get().dsp !== want) return;
    }
    get().select(key);
    // the phone starts with its configuration as kept, including a Save the core has not listed yet (never a
    // Configure sheet's unsaved edits), and a new phone's dialog is given up; a Save waiting ends at the next listing
    set({
      pending: { options: {}, dsp: null },
      draft: phoneOptions(get(), key),
      flow: { ...get().flow, configuring: false },
      savesWaiting: startedOrStopped(get().savesWaiting, key),
    });
    await get().powerOn(key, false, from);
  };

  /** A new phone's flow from the flash image `image`, by its `facts`: its model and revision, its name (the model and
   *  the firmware), the options a new phone of its face takes (`defaultsFor`, `forNewPhone`) and the DSP a new phone
   *  takes, LLE (the phone's own DSP code) where the image's build offers it, else the offer's first: never the page's
   *  running module, nor the last phone's. */
  const newFlow = (image: string, { card, face }: ImageFacts): Flow => {
    const product = card.product;
    const board = card.board !== "" ? card.board : get().flow.board;
    // a new phone's defaults, never the options a phone last used: a person's own choices stay on their phone
    const options = forNewPhone(get(), defaultsFor(face), board);
    return {
      ...flow0(),
      product,
      board,
      image,
      name: newPhoneName(get(), image),
      options,
      dsp: dspAllowed(get(), image, DEFAULT_DSP),
    };
  };
  /** How often *Save snapshot and stop* failed for the running phone (its session). */
  let snapshotFails = { session: -1, n: 0 };
  /** The listed phone `key` (`name`) deleted, waited for: null once a library no longer lists it, else why not (the
   *  core's words, or no answer in time). */
  const deleted = (key: string, name: string) =>
    new Promise<string | null>((done) => {
      let said: string | null = null;
      const finish = (w: string | null) => {
        clearTimeout(t);
        offNotice();
        offLibrary();
        done(w);
      };
      const t = setTimeout(() => {
        finish(
          cardOf(get(), key) ? (said ?? `${name} was not deleted: the emulator did not answer. Try again.`) : null,
        );
      }, DELETE_ANSWER_MS);
      const offNotice = core.on("notice", (n) => {
        if (n.not_deleted?.what === "phone") said = `${name} was not deleted: ${n.not_deleted.why}`;
        else if (n.error) said = `${name} was not deleted. ${n.text}`;
      });
      const offLibrary = core.on("library", (lib) => {
        if (!lib.phones.some((x) => x.key === key)) finish(null);
        else if (said !== null) finish(said);
      });
      get().remove(key);
    });

  return {
    route: "home",
    support: null,
    flow: flow0(),
    snapshotsOf: {},
    sheet: null,
    ask: null,
    pending: { options: {}, dsp: null },
    savesWaiting: {},
    offered: [],
    offeredForms: {},
    builds: {},
    buildsSince: {},
    builtFrom: {},
    variants: {},
    chosenVariant: {},
    builtVariant: {},
    banner: null,
    modelView: {},
    switchingOff: false,
    removing: null,
    starting: null,
    opening: null,
    removingImage: null,
    removedImage: null,
    stopProblem: null,
    stopSaving: false,
    closeAsked: false,

    askClose() {
      set({ closeAsked: true });
      get().stop();
    },

    closeWindow() {
      set({ closeAsked: false });
      core.closeWindow?.();
    },

    async stopAndDelete() {
      const p = get().phone;
      if (!p) return;
      const key = p.key;
      const card = cardOf(get(), key);
      // a firmware image run as it is has no instance to delete
      if (!card) {
        get().stop(true);
        return;
      }
      const name = card.name;
      set({ removing: key, stopProblem: null });
      get().stop(true, undefined, true);
      // the core deletes no running phone: asked once the stopped phone's files are written (the library listed again
      // after the close)
      const until = Date.now() + DELETE_CLOSE_MS;
      while (get().closing && Date.now() < until) await new Promise((ok) => setTimeout(ok, 25));
      // gone when a library no longer lists it; not deleted when the core says so, or no answer comes
      const why = await deleted(key, name);
      set({ removing: null });
      if (why !== null) {
        get().say(why, true);
        return;
      }
      get().say(`${name} is deleted. Its flash image stays.`);
    },

    async removeImage(key) {
      if (get().removingImage !== null) return;
      const img = imageOf(get(), key);
      const named = img ? `${img.model} ${firmwareOf(get().support, img.build, img.firmware)}` : "The flash image";
      const w = where(hostCan(get(), "host_files"));
      // its Start still waiting for what it is waits no more
      set({ removingImage: key, ...(get().opening?.image === key ? { opening: null } : {}) });
      // gone when a library no longer lists it; not removed when the core says so, or no answer comes
      const why = await new Promise<string | null>((done) => {
        let said: string | null = null;
        const finish = (x: string | null) => {
          clearTimeout(t);
          offNotice();
          offLibrary();
          done(x);
        };
        const t = setTimeout(() => {
          finish(imageOf(get(), key) ? (said ?? "Not removed. The emulator did not answer. Try again.") : null);
        }, DELETE_ANSWER_MS);
        const offNotice = core.on("notice", (n) => {
          if (n.not_deleted?.what === "image") said = n.text;
          else if (n.error) said = `Not removed. ${n.text}`;
        });
        const offLibrary = core.on("library", (lib) => {
          if (!lib.images.some((i) => i.key === key)) finish(null);
          else if (said !== null) finish(said);
        });
        get().remove(key);
      });
      // the registry's rows as offered now: a downloaded row can be downloaded again
      if (why === null) await get().listImages();
      set({ removingImage: null, ask: null });
      if (why !== null) {
        get().say(why, true);
        return;
      }
      set({
        message: null,
        removedImage: {
          text:
            img?.source === "ready_made"
              ? `${named} removed from ${w.here}`
              : img?.source === "built"
                ? `${named} removed from ${w.here}`
                : `${named} is deleted from ${w.here}`,
        },
      });
    },

    async switchOffAndStop() {
      const p = get().phone;
      if (!p) return;
      // off already, or only charging: its power key would switch it on
      if (!p.status.powered || p.startAsk?.charges === true || !hasPowerKey(p.face)) {
        get().stop(true);
        return;
      }
      set({ switchingOff: true, stopProblem: null });
      if (p.status.paused) get().phoneCommand({ cmd: "resume" });
      get().pressPower();
      const t0 = Date.now();
      const g0 = get().pulse.guest_ms;
      // the machine's time as last seen, and when it last moved
      let g = g0;
      let movedAt = t0;
      for (;;) {
        const now = get().phone;
        if (now?.session !== p.session || !now.status.powered) break;
        const t = Date.now();
        const { guest_ms } = get().pulse;
        if (guest_ms !== g) {
          g = guest_ms;
          movedAt = t;
        }
        if (!switchOffWaits(g - g0, t - movedAt, t - t0)) break;
        await new Promise((ok) => setTimeout(ok, 100));
      }
      const off = get().phone?.status.powered === false;
      set({ switchingOff: false });
      if (get().phone?.session !== p.session) return;
      get().stop(true, off ? undefined : "It was stopped before it switched off");
    },

    pressPower() {
      const p = get().phone;
      if (!p) return;
      const wait = powerWaits(p);
      if (wait !== null) {
        get().showNotice({ text: wait, error: false });
        return;
      }
      const apart = powerKeyOf(p.face) === "telephone";
      if (apart && p.status.telephone === false) {
        get().switchTelephoneOn();
        return;
      }
      // the start holds the key itself: a second press would take it out of its hands
      if (apart && p.status.telephone === undefined && p.status.starting != null) {
        get().showNotice({ text: "The phone is starting", error: false });
        return;
      }
      // on its way off: a second press would be one too many, on a phone that shows a list first for another row of it
      if (p.poweringOff != null) return;
      get().phoneCommand({ cmd: "power" });
      if (apart) {
        // not told yet whether it is on (the phone starts still): which way the key switches it isn't known
        if (p.status.telephone === undefined) get().showNotice({ text: "Power key held", error: false });
        else turnTelephone(false);
        return;
      }
      // with its charger in, a phone that is off has power too: whether it is on, and takes the key yet, its status
      // doesn't say
      if (p.status.powered && !p.status.charger) set({ phone: { ...p, poweringOff: get().pulse.guest_ms } });
      else get().showNotice({ text: "Power key held", error: false });
    },

    switchTelephoneOn() {
      const p = get().phone;
      if (!p) return;
      if (powerKeyOf(p.face) !== "telephone") {
        get().pressPower();
        return;
      }
      // on, not told yet (the phone starts still), or on its way
      if (p.status.telephone !== false || p.telephoneTo != null) return;
      turnTelephone(true);
      get().phoneCommand({ cmd: "telephone_on" });
    },

    chooseView(product, view) {
      if (get().modelView[product] === view) return;
      set({ modelView: { ...get().modelView, [product]: view } });
    },

    setBanner(text) {
      set({ banner: text });
    },

    goHome() {
      set({
        route: "home",
        sheet: null,
        ask: null,
        flow: { ...get().flow, configuring: false },
        opening: null,
        lastImport: null,
      });
    },

    startOver() {
      set(NOTHING_OVER);
      get().goHome();
    },

    openModel(product) {
      const f = get().flow;
      // the same model's page again keeps its answers (the revision; the files offered for a build go as the page is
      // left, `letGoFiles`)
      if (f.product !== product) {
        get().letGoFiles();
        set({ flow: { ...flow0(), product, board: firstRuns(product) } });
      }
      // Home's last import goes on to the page of a model it brought or changed, its rows marked there as an import on
      // the page marks them
      const last = get().lastImport;
      const images = get().library?.images ?? [];
      const brought =
        get().route === "home" &&
        last?.added.some((k) => images.find((i) => i.key === k)?.product === product) === true;
      set({
        route: "model",
        sheet: null,
        ask: null,
        ...(f.product !== product || get().route !== "model" ? { opening: null } : {}),
        ...(f.product !== product && !brought ? { lastImport: null } : {}),
      });
      // a model of a family the page offers apart: its family's module, so its images and its files are known
      const family = familyOfferedFor(product, core.families?.() ?? []);
      if (family !== null && family !== get().family) void get().setFamily(family);
      void get()
        .loadSupport()
        .then(() => {
          if (get().flow.product === product && get().flow.board === null) patchFlow({ board: firstRuns(product) });
        });
      void get().listImages();
    },

    configureNew(image) {
      if (startsFirst()) return;
      const configure = (facts: ImageFacts) => {
        const f = newFlow(image, facts);
        // the options being edited are the store's draft (a picture or a WAV picked lands there)
        set({ flow: { ...f, configuring: true }, draft: { ...f.options }, sheet: null, ask: null, opening: null });
      };
      const known = imageFacts(get(), image);
      if (known !== null) {
        configure(known);
        return;
      }
      // the dialog tells of the phone (its card's slot, its pages), so it opens once that is known, on the page it was
      // asked from
      const mine = { image };
      const { route } = get();
      const wanted = () => get().opening === mine && get().route === route && !get().phone;
      set({ opening: mine });
      void factsFirst(image, wanted).then((why) => {
        // what the person opened over the page meanwhile stays (a question about this image, say): no dialog in its place
        const open = wanted() && !somethingOver(get());
        if (get().opening === mine) set({ opening: null });
        if (!open) return;
        const facts = imageFacts(get(), image);
        if (facts !== null) configure(facts);
        else if (why !== null && get().message?.text !== why) get().say(why, true);
      });
    },

    closeNew() {
      if (get().flow.busy) return;
      // its answers stay until the next one opens (`newFlow` sets each anew): the dialog still shows them as it fades
      patchFlow({ configuring: false });
    },

    async makeNew(image, start, name, dsp) {
      const facts = await flowFacts(image);
      if (facts === null) return null;
      const f = {
        ...newFlow(image, facts),
        ...(name !== undefined && name.trim() !== "" ? { name } : {}),
        ...(dsp !== undefined ? { dsp: dspAllowed(get(), image, dsp) } : {}),
      };
      set({ flow: f, draft: { ...f.options } });
      return get().createPhone(start);
    },

    async startNewFrom(image) {
      if (get().flow.busy) return;
      const key = await get().makeNew(image, true);
      if (key === null) {
        const why = get().flow.error;
        patchFlow({ image: null, error: null });
        get().say(
          why !== null ? `The new phone instance was not made: ${why}` : "The new phone instance was not made",
          true,
        );
      }
    },

    setFlow(p) {
      patchFlow({ ...p, error: null });
    },

    async createPhone(start) {
      const { flow: f, draft, route } = get();
      if (f.image === null || f.busy) return null;
      const options = { ...draft, board: f.board ?? "" };
      const wrong = checkOptions(options);
      if (wrong !== null) {
        patchFlow({ error: wrong });
        return null;
      }
      // known as the dialog opened; asked again, since another family's module may have been loaded since (an import)
      const facts = await flowFacts(f.image);
      if (facts === null) return null;
      // the memory card it starts with, where its face has a slot: as the dialog showed it, before the library is
      // listed again
      const card = facts.face.card_slot === true ? newCardOf(f.card, f.cardFiles) : null;
      // its dialog closes at the press, not once the phone is made: the image's Start says that it is being made
      patchFlow({ busy: true, error: null, configuring: false });
      try {
        const key = await core.makePhone(f.image, f.name, options, f.dsp);
        // made and put into its slot before it first starts; what went wrong is said, and the phone is made all the same
        if (card !== null && core.makeCard && core.insertCard) {
          try {
            const made = await core.makeCard(card);
            if (made !== null) await core.insertCard(key, made, false);
          } catch (err) {
            // "put in" kept on one line, as each number with its unit
            get().say(unitsKept(`The memory card was not put\u00a0in: ${afterColon(errorText(err))}`), true);
          }
        }
        // back on its model's page as it was (the phone among Home's saved ones); its answers stay until the next one
        // opens, as with `closeNew`
        set({ route: "model", flow: { ...get().flow, busy: false, configuring: false } });
        get().say(`Created ${cardOf(get(), key)?.name ?? "the phone instance"}`);
        if (start) await get().startPhone(key);
        return key;
      } catch (e) {
        const error = errorText(e);
        const s = get();
        // the dialog again, as it was, with the reason; said on the page where the person has gone on meanwhile
        const back = s.route === route && s.flow.product === f.product && s.phone === null && !somethingOver(s);
        if (f.configuring && back) set({ flow: { ...f, error }, draft });
        else {
          patchFlow({ busy: false, error });
          if (f.configuring) s.say(error, true);
        }
        return null;
      }
    },

    async loadSupport() {
      if (get().support !== null) return;
      try {
        const support = await core.firmware().catch((e: unknown) => {
          // the core was changed for its other module meanwhile: that one is asked
          if (!get().dspBusy) throw e;
          return core.firmware();
        });
        set({ support });
      } catch (e) {
        get().say(`Firmware list not loaded: ${errorText(e)}`, true);
      }
    },

    async startPhone(key, from) {
      // the same phone's Start pressed again changes nothing
      if (get().phone || get().starting?.key === key || startsFirst()) return;
      const mine = { key };
      set({ starting: mine });
      try {
        await start(key, from);
      } finally {
        if (get().starting === mine) set({ starting: null });
      }
    },

    async listSnapshots(key) {
      try {
        const e = await core.snapshots(key);
        keepSnapshots(e.key, e.list);
      } catch (e) {
        get().say(errorText(e), true);
      }
    },

    saveSnapshot(name) {
      get().phoneCommand({ cmd: "save_snapshot", name: name.trim() === "" ? null : name.trim() });
    },

    async snapshotAndStop() {
      const p = get().phone;
      if (!p) return;
      set({ ask: null, stopProblem: null, stopSaving: true });
      // the phone stops once the core lists the snapshot (its file written), five seconds at most, and not at all where
      // the core says the snapshot could not be saved: the moment asked to be kept is not thrown away. A browser
      // downloads it first: refused by the storage it is kept all the same, and of a phone that isn't being saved the
      // download is what is waited for (with none it doesn't stop, since nothing else of it is kept)
      const unsaved = p.options.keep_state && unsavedOf(p.status, get().storageSilent) !== null;
      let file = false;
      const failed = await new Promise<string | null>((done) => {
        const finish = (why: string | null) => {
          clearTimeout(t);
          off();
          offNotice();
          offFile();
          set({ stopSaving: false });
          done(why);
        };
        const t = setTimeout(
          () => {
            finish(unsaved ? "The phone took too long" : null);
          },
          unsaved ? 15_000 : 5000,
        );
        const off = core.on("snapshots", () => {
          finish(null);
        });
        const offNotice = core.on("notice", (n) => {
          if (n.error) finish(file ? null : n.text);
        });
        const offFile = core.on("download", (d) => {
          if (!d.name.endsWith(".snap")) return;
          file = true;
          if (unsaved) finish(null);
        });
        get().saveSnapshot(`Before it stopped (${momentNow()})`);
      });
      if (get().phone?.session !== p.session) return;
      if (failed !== null) {
        // asked again with the other choices as they were; a failure that repeats says so, so the dialog never comes
        // back looking the same
        snapshotFails =
          snapshotFails.session === p.session
            ? { ...snapshotFails, n: snapshotFails.n + 1 }
            : { session: p.session, n: 1 };
        const again = snapshotFails.n > 1 ? ` again (${snapshotFails.n} tries)` : "";
        set({
          ask: { kind: "stop", key: p.key },
          stopProblem:
            `Snapshot not saved${again}. ${failed}` +
            (snapshotFails.n > 1 && !unsaved
              ? `. Stop now${hasPowerKey(p.face) ? " or Switch off and stop" : ""} still keeps what the phone saved itself.`
              : ""),
        });
        return;
      }
      get().stop(true);
    },

    restoreSnapshot(file) {
      // the phone started again from the snapshot, on the die its session started from (the core finds it, so a
      // snapshot from an earlier session restores too)
      void get().restart({ snapshot: file });
    },

    renameSnapshot(key, file, name) {
      core.nameSnapshot(key, file, name);
    },

    deleteSnapshot(key, file) {
      core.removeSnapshot(key, file);
    },

    openSheet(sheet) {
      if (sheet?.kind === "configure") {
        if (startsFirst()) return;
        const configure = () => {
          // a phone's Configure edits its configuration as kept, afresh each time
          set({ sheet, draft: phoneOptions(get(), sheet.key) });
        };
        // what a phone of a family the page offers apart can be set to is known to its family's module: that one first
        const lib = get().library;
        const family = lib ? familyOfPhone(lib, sheet.key, get().families) : null;
        if (family === null || readBy(lib, sheet.key, family, get().family)) configure();
        else
          void familyFirst(family).then((ok) => {
            if (ok) configure();
          });
        return;
      }
      set({ sheet });
      if (sheet?.kind === "snapshots") void get().listSnapshots(sheet.key);
    },

    openAsk(ask) {
      // Stop's question given up (Cancel, Escape; a stop's own answers clear it first) keeps the window a close asked
      // about
      set(ask === null && get().ask?.kind === "stop" ? { ask, closeAsked: false, stopProblem: null } : { ask });
    },

    renamePhone(key, name) {
      if (name.trim() === "") return;
      core.editPhone(key, { name: name.trim() });
      set({ ask: null });
    },

    async duplicatePhone(key, name) {
      set({ ask: null });
      try {
        const copy = await core.copyPhone(key, name);
        get().say(`Created ${cardOf(get(), copy)?.name ?? "the copy"}`);
      } catch (e) {
        get().say(errorText(e), true);
      }
    },

    async phoneFromSnapshot() {
      const beside = get().oldSnapshot;
      if (beside !== null) {
        try {
          const made = await core.copyPhone(beside.key, "", beside.file);
          if (cardOf(get(), made) === undefined) set({ library: await core.library() });
          // given up meanwhile (Cancel): made all the same, and said
          if (get().oldSnapshot === beside) set({ oldSnapshot: null });
          get().showNotice({
            text: `Created ${cardOf(get(), made)?.name ?? "the phone"}: it's in ${ALL_PHONES}`,
            error: false,
          });
        } catch (e) {
          get().showNotice({ text: errorText(e), error: true });
        }
        return;
      }
      const at = get().phone;
      const old = at === null ? undefined : oldSnapshot(at.state);
      if (old === undefined) return;
      try {
        const made = await core.copyPhone(old.key, "", old.file);
        // answered before the library is listed again: it starts by its card
        if (cardOf(get(), made) === undefined) set({ library: await core.library() });
        const name = cardOf(get(), made)?.name ?? "the phone";
        // left while it was made (Back to all phones): it is in the library, and nothing starts by itself
        if (get().phone?.session === at?.session) {
          get().stop(true);
          await get().startPhone(made);
        }
        get().say(`Created ${name}`);
      } catch (e) {
        get().say(errorText(e), true);
      }
    },

    async startWithTestCard() {
      const p = get().phone;
      const card = cardOf(get(), p?.key ?? null);
      if (p === null || card === undefined || typeof p.state !== "object" || !("camera_refused" in p.state)) return;
      get().stop(true);
      get().saveConfig(p.key, { ...phoneOptions(get(), p.key), camera: "pattern" }, card.lle ? "lle" : "hle");
      await get().startPhone(p.key);
    },

    async deletePhone(key) {
      set({ ask: null, sheet: null });
      const name = cardOf(get(), key)?.name ?? key;
      // said once the core answers: deleted, or why not in the instance's name
      const why = await deleted(key, name);
      get().say(why ?? `${name} is deleted`, why !== null);
    },

    saveConfig(key, options, dsp) {
      const card = cardOf(get(), key);
      // what the page shows of the phone, and what the core last listed: until a listing carries the saved options, an
      // earlier listing takes nothing back (`../model/options/saved.ts`)
      const shown = phoneOptions(get(), key);
      const lib = get().library;
      const listedOwn = lib?.options.find(([k]) => k === key)?.[1] ?? null;
      const waiting = save(get().savesWaiting, key, options, shown, listedOwn);
      core.remember(key, options);
      if (card && (dsp === "lle") !== card.lle) core.editPhone(key, { dsp });
      // kept here at once too (the core's library follows), so a Start straight after runs with it
      set({ sheet: null, savesWaiting: waiting, ...(lib ? { library: overSaved(lib, waiting) } : {}) });
      get().refresh();
      get().say("Saved");
    },

    changeRunning(patch, dsp) {
      const was = get().phone;
      if (!was) return;
      // the camera and the microphone: what the running phone takes at once (kept with it, given to the core), and what
      // waits for a restart (`../model/options/mediaLive.ts`)
      const media = mediaSplit(was.started, was.options, patch);
      const mediaNow = Object.fromEntries(
        Object.entries(media.now).filter(([k, v]) => v !== was.options[k as keyof PhoneOptions]),
      ) as Partial<PhoneOptions>;
      if (Object.keys(mediaNow).length > 0) {
        const options = { ...was.options, ...mediaNow };
        core.remember(was.key, options);
        set({ phone: { ...was, options } });
        get().mediaChanged(was.options, options);
      }
      const p = get().phone ?? was;
      const live = fieldsOf("live");
      const fixed = fieldsOf("fixed");
      const nowPatch: Partial<PhoneOptions> = {};
      const waits: Partial<PhoneOptions> = { ...get().pending.options };
      // a media change taken at once is no longer waiting; one that waits joins the others
      for (const k of Object.keys(media.now)) Reflect.deleteProperty(waits, k);
      Object.assign(waits, media.later);
      for (const k of Object.keys(patch) as (keyof PhoneOptions)[]) {
        if (fixed.has(k) || isMediaField(k)) continue;
        if (!live.has(k)) Object.assign(waits, { [k]: patch[k] });
        else if (changed(p.options, { [k]: patch[k] }).length > 0) Object.assign(nowPatch, { [k]: patch[k] });
      }
      // a change back to what the phone runs with is no change
      const later = Object.fromEntries(
        Object.entries(waits).filter(([k, v]) => v !== p.options[k as keyof PhoneOptions]),
      ) as Partial<PhoneOptions>;
      if (nowPatch.look !== undefined || nowPatch.skin !== undefined) {
        get().setLook(nowPatch.look ?? p.options.look, nowPatch.skin ?? p.options.skin);
      }
      // the views of the skin shown: shown at once, kept with the phone
      if (nowPatch.views !== undefined) get().setViews(nowPatch.views);
      // the settings of its world: each change the machine's at once, kept with the phone once they settle
      if (nowPatch.sensors !== undefined) {
        const before = p.options.sensors;
        for (const [name, value] of Object.entries(nowPatch.sensors)) {
          if (before[name] !== value) get().phoneCommand({ cmd: "sensor", name, value });
        }
        const phone = get().phone;
        if (phone) {
          set({ phone: { ...phone, options: { ...phone.options, sensors: nowPatch.sensors } } });
          keepSettled(phone.key);
        }
      }
      // whether and how many sounds kept whole it keeps: the page's list and its folder's at once (the oldest let go,
      // or every one where it keeps none: the form asked first), kept with it
      if (nowPatch.sounds_kept !== undefined || nowPatch.keep_sounds !== undefined) {
        const phone = get().phone;
        if (phone) {
          const options = {
            ...phone.options,
            ...(nowPatch.sounds_kept === undefined ? {} : { sounds_kept: nowPatch.sounds_kept }),
            ...(nowPatch.keep_sounds === undefined ? {} : { keep_sounds: nowPatch.keep_sounds }),
          };
          const count = soundsKeptOf({ options });
          const kept = keptSounds(get().sounds, count);
          get().phoneCommand({ cmd: "keep_sounds", count });
          core.remember(phone.key, options);
          // none kept: no older ones let go to keep a count
          const letGo = count === 0 ? 0 : get().soundsLetGo + kept.letGo;
          set({ phone: { ...phone, options }, sounds: kept.sounds, soundsLetGo: letGo });
          const on = get().playing;
          if (on && !kept.sounds.some((x) => x.name === on.name)) get().stopSound();
        }
      }
      // the PC tools' links: opened, moved or closed at once, kept with the phone
      if (nowPatch.fbus_tcp !== undefined || nowPatch.ir_tcp !== undefined || nowPatch.link_log !== undefined) {
        const phone = get().phone;
        if (phone) {
          const options = {
            ...phone.options,
            fbus_tcp: nowPatch.fbus_tcp ?? phone.options.fbus_tcp,
            ir_tcp: nowPatch.ir_tcp ?? phone.options.ir_tcp,
            link_log: nowPatch.link_log ?? phone.options.link_log,
          };
          core.remember(phone.key, options);
          set({ phone: { ...phone, options } });
          get().retryLinks();
        }
      }
      if (nowPatch.scale !== undefined) {
        // the phone's own size from now on: no size kept in this browser overrides it
        get().setScale(nowPatch.scale === 0 ? "fit" : nowPatch.scale, true);
        const phone = get().phone;
        if (phone) {
          const options = { ...phone.options, scale: nowPatch.scale };
          core.remember(phone.key, options);
          set({ phone: { ...phone, options } });
        }
      }
      // how a monochrome display's glass is drawn: at once (the page asks the core for it), kept with the phone
      if (nowPatch.realistic_lcd !== undefined) {
        const phone = get().phone;
        if (phone) {
          const options = { ...phone.options, realistic_lcd: nowPatch.realistic_lcd };
          core.remember(phone.key, options);
          set({ phone: { ...phone, options } });
        }
      }
      // how strongly that shows: each step of its slider at once, kept with the phone once it settles
      if (nowPatch.lcd_strength !== undefined) {
        const phone = get().phone;
        if (phone) {
          set({ phone: { ...phone, options: { ...phone.options, lcd_strength: nowPatch.lcd_strength } } });
          keepSettled(phone.key);
        }
      }
      // how its buzzer sounds: the machine's at once, kept with the phone
      if (nowPatch.buzzer !== undefined) {
        const phone = get().phone;
        if (phone) {
          const options = { ...phone.options, buzzer: nowPatch.buzzer };
          get().phoneCommand({ cmd: "buzzer", tone: nowPatch.buzzer });
          core.remember(phone.key, options);
          set({ phone: { ...phone, options } });
        }
      }
      // the wireless headset near it: on its air at once, kept with the phone
      if (nowPatch.bluetooth_headset !== undefined) {
        const phone = get().phone;
        if (phone) {
          const options = { ...phone.options, bluetooth_headset: nowPatch.bluetooth_headset };
          core.headset?.({ op: "near", on: nowPatch.bluetooth_headset });
          core.remember(phone.key, options);
          set({ phone: { ...phone, options } });
        }
      }
      const running: DspMode = get().dsp;
      const d = dsp === undefined ? get().pending.dsp : dsp === running ? null : dsp;
      set({ pending: { options: later, dsp: d } });
    },

    keepMoved() {
      clearTimeout(settledTimer);
      const p = get().phone;
      if (p?.key === moved) core.remember(p.key, p.options);
      moved = null;
    },

    retryLinks() {
      const p = get().phone;
      if (!p) return;
      const { fbus_tcp: fbus, ir_tcp: ir, link_log: log } = p.options;
      // a link and its twin on one port: the form says so, and neither moves until it is put right
      if (samePort(fbus, ir)) return;
      get().phoneCommand({ cmd: "links", fbus, ir, log });
    },

    freeLinkPort(link) {
      const p = get().phone;
      if (!p) return;
      const field = link === "fbus" ? "fbus_tcp" : "ir_tcp";
      const addr = readListen(p.options[field])?.addr ?? null;
      set({ phone: { ...p, options: { ...p.options, [field]: writeListen({ port: 0, addr }) } } });
      get().retryLinks();
    },

    async restartNow(force = false) {
      const p = get().phone;
      if (!p) return;
      if (!force) {
        set({ ask: { kind: "restart", key: p.key } });
        return;
      }
      set({ ask: null });
      const { options: patch, dsp } = get().pending;
      const options = { ...p.options, ...patch };
      const wrong = checkOptions(options);
      if (wrong !== null) {
        get().showNotice({ text: wrong, error: true });
        return;
      }
      core.remember(p.key, options);
      if (dsp !== null) core.editPhone(p.key, { dsp });
      set({ pending: { options: {}, dsp: null } });
      await get().restart("kept", { options, ...(dsp !== null ? { dsp } : {}) });
    },

    discardPending() {
      set({ pending: { options: {}, dsp: null } });
    },

    pickFirmware() {
      if (hostCan(get(), "host_dialogs") && core.pick) core.pick("firmware");
    },

    pickFirmwareFolder() {
      if (hostCan(get(), "host_dialogs") && core.pick) core.pick("firmware_folder");
    },

    unofferFile(name) {
      letGo(get().offered.filter((f) => f.name === name));
      // the files changed: the variants they offer are asked again
      set({
        offered: get().offered.filter((f) => f.name !== name),
        offeredForms: Object.fromEntries(Object.entries(get().offeredForms).filter(([k]) => k !== name)),
        variants: {},
        chosenVariant: {},
      });
    },

    letGoFiles() {
      letGo(get().offered);
      // the files gone: the variants they offered too, to be asked again; a running build keeps its progress
      const running = Object.entries(get().builds).filter(([, p]) => p.kind === "running");
      set({ offered: [], offeredForms: {}, variants: {}, chosenVariant: {}, builds: Object.fromEntries(running) });
    },

    async loadVariants(build) {
      if (!core.firmwareVariants) return;
      const paths = get()
        .offered.filter((f) => f.builds.includes(build))
        .map((f) => f.path);
      if (paths.length === 0) return;
      const asked = { loading: true } as const;
      set({ variants: { ...get().variants, [build]: asked } });
      try {
        const v = await core.firmwareVariants(build, paths);
        // the files changed meanwhile: ask again
        if (get().variants[build] !== asked) return;
        set({
          variants: {
            ...get().variants,
            [build]: { loading: false, entries: v.entries, ...(v.why !== undefined ? { why: v.why } : {}) },
          },
        });
      } catch (e) {
        if (get().variants[build] !== asked) return;
        set({ variants: { ...get().variants, [build]: { loading: false, entries: [], why: errorText(e) } } });
      }
    },

    chooseVariant(build, slug) {
      const others = Object.entries(get().chosenVariant).filter(([k]) => k !== build);
      set({ chosenVariant: Object.fromEntries(slug === null ? others : [...others, [build, slug]]) });
    },

    async offerFiles(files) {
      if (files.length === 0) return;
      if (!core.firmwareFiles) {
        get().say("Building isn't available here", true);
        return;
      }
      try {
        // the model whose page offers them: a family's model's files go to its own factory
        const found = await core.firmwareFiles(files, get().flow.product ?? undefined);
        // what no build takes, told by its first bytes where they say what it is (an archive's signature)
        const again = new Set(found.map((f) => f.name));
        const forms = Object.fromEntries(Object.entries(get().offeredForms).filter(([k]) => !again.has(k)));
        const fileOf = (x: File | ImportFile): File => (x instanceof Blob ? x : x.file);
        for (const f of found) {
          const given = f.role == null ? files.find((x) => fileOf(x).name === f.name) : undefined;
          const file = given ? fileOf(given) : undefined;
          if (!file) continue;
          const head = new Uint8Array(
            await file
              .slice(0, MAGIC_BYTES)
              .arrayBuffer()
              .catch(() => new ArrayBuffer(0)),
          );
          const form = formOfBytes(head, formsOf(get().support?.forms));
          if (form && !form.taken) forms[f.name] = form.id;
        }
        set({ offeredForms: forms });
        offer(found);
      } catch (e) {
        get().say(errorText(e), true);
      }
    },

    async buildImage(build) {
      if (!core.buildImage) return;
      // a version no build registers: its row from the file that names it, with its model's product file
      const model = get()
        .offered.flatMap((f) => f.unlisted ?? [])
        .find((m) => m.builds.some((b) => b.build === build));
      const row = model?.builds.find((b) => b.build === build);
      const related =
        get()
          .support?.models.find((m) => m.product === model?.product)
          ?.builds.map((b) => b.build) ?? [];
      const offered = row ? offeredFor(row, get().offered, related) : get().offered;
      const given = offered.filter((f) => f.builds.includes(build));
      const paths = given.map((f) => f.path);
      // its chosen variant: by its slug, the reference variant left unnamed
      const listed = get().variants[build];
      const entries = listed && !listed.loading ? listed.entries : [];
      const slug = get().chosenVariant[build];
      // the variant the card names (the chosen, else the reference, else the files' one variant: another variant's
      // packs given loose alone), its slug sent unless it is the reference
      const current = chosenEntry(entries, slug);
      const entry = current && !current.reference ? current : undefined;
      // the build's end names the variant built when it is not the reference, and always for a version no build
      // registers (none of its variants is tested)
      const named = entry ?? (row ? referenceOf(entries) : undefined);
      const others = Object.entries(get().builtVariant).filter(([k]) => k !== build);
      const builtVariant = Object.fromEntries(named ? [...others, [build, variantName(named)]] : others);
      set({
        builtVariant,
        builds: { ...get().builds, [build]: { kind: "running", stage: "starting", done: 0, of: 1 } },
        buildsSince: { ...get().buildsSince, [build]: Date.now() },
        builtFrom: {
          ...get().builtFrom,
          [build]: given.some((f) => f.role === "product_file") ? "product_file" : "installer",
        },
      });
      try {
        await core.buildImage(build, paths, entry?.slug ?? undefined);
        // its result stays in sight (the build's card: Start), and the image among the model's
        get().refresh();
      } catch (e) {
        if (!(e instanceof Error && e.name === "AbortError")) {
          set({ builds: { ...get().builds, [build]: { kind: "failed", why: errorText(e) } } });
        }
      }
    },

    cancelBuild(build) {
      core.cancelBuild?.(build);
    },
  };
}

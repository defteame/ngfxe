// SPDX-License-Identifier: MPL-2.0
// Installing content (`docs/architecture/apps.md#content-install`): the store's own slice, spread into `store.ts`.
// Files dropped on the page (or picked with *Phone › Install content…*) go to the core, which installs them as a cable
// would: its worker's content layer loads the PC's own module the first time, and the browser's virtual PC sends each
// file over the phone's own link (the cable first, then infrared, as the build takes the kind) for the phone's firmware
// to check and file. The queue comes back as the core's `content` events: each item's route (the person may choose
// another where the build offers more than one) and where it stands (checked, waiting for the link with the person's
// step in words, sending n %, waiting for the phone, installed, or refused in words). The slice only asks and shows;
// the core checks every byte.
//
// A phone that accepts content gets every dropped file except skins; one whose links take none, with a slot for a memory
// card, gets them on its card (`./files.ts`'s `addToCard`). Otherwise the library still
// takes firmware and the page explains why content cannot be installed. See `dropWords` for the
// preview and `../model/input/dropRoute.ts` for the file classification.

import type { StoreApi } from "zustand/vanilla";

import { formatPercent, formatSize } from "@ngfxe/ui-kit/format";

import type { SendWay } from "@ngfxe/core";
import type { Core, ImportFile, ItemView, PhoneFolder, Via } from "../core/types";
import { NO_CARD_TITLE } from "../model/files/words";
import type { DragGuess } from "../model/input/dropRoute";
import { addsByCard, cardIn, runningEarly, runningInstalls } from "./can";
import { folderShown } from "./files";
import type { AppState, ContentSlice, ContentState } from "./state";

/** Whether an item ended (installed or refused). */
export function ended(i: ItemView): boolean {
  return i.stage.stage === "installed" || i.stage.stage === "refused" || i.stage.stage === "cancelled";
}

/** Whether a person may cancel the item: it waits its turn or is being sent, and no cancel is under way. */
export function cancellable(i: ItemView): boolean {
  return !ended(i) && i.stage.stage !== "cancelling";
}

/** An item's stage in a few words, for the panel and the test drivers (the Rust's `Stage::words`, in sentence case, the
 *  sizes in the kit's units). */
export function stageWords(i: ItemView): string {
  const s = i.stage;
  switch (s.stage) {
    case "checked":
      return "Waiting";
    case "waiting_link":
      return `Waiting: ${s.words}`;
    case "sending":
      return `Sending: ${formatPercent(percent(i) ?? 0)} (${formatSize(s.done)} of ${formatSize(s.total)})`;
    case "waiting_phone":
      return `Waiting for the phone: ${s.words}`;
    case "installed":
      return `Installed: ${s.words}`;
    case "refused":
      return `Refused: ${s.words}`;
    case "cancelling":
      return "Cancelling…";
    case "cancelled":
      return s.words === "" ? "Cancelled" : `Cancelled: ${s.words}`;
  }
}

/** The share sent, percent, while sending (100 once the phone has it all); null before. */
export function percent(i: ItemView): number | null {
  const s = i.stage;
  if (s.stage === "sending") return s.total > 0 ? Math.floor((Math.min(s.done, s.total) * 100) / s.total) : 0;
  if (s.stage === "waiting_phone" || s.stage === "installed") return 100;
  return null;
}

/** Where a drop's content can go now: the running phone, its memory card, a phone still starting, none, no install at all
 *  (the demo), or a phone that takes no content or has no way to receive it yet. */
type ContentTarget = "phone" | "card" | "starting" | "none" | "unavailable" | "early" | "never";

/** What says where content goes. */
type Where = Pick<AppState, "phone" | "content"> & Partial<Pick<AppState, "library" | "info">>;

/** Whether the running phone's files go on its memory card. */
const toCard = (s: Where) => addsByCard({ library: null, info: null, ...s });

/** Where content dropped now would go (`ContentTarget`). */
function contentTarget(s: Where): ContentTarget {
  if (toCard(s)) return s.phone?.state === "running" ? "card" : "starting";
  if (!s.content.available) return "unavailable";
  if (!s.phone || typeof s.phone.state === "object" || s.phone.state === "closed") return "none";
  if (!runningInstalls(s)) return runningEarly(s) === null ? "never" : "early";
  return s.phone.state === "running" ? "phone" : "starting";
}

/** Said of content on a phone that takes none. */
const NEVER = "nothing installs on this phone";

/** That the running phone takes no content yet. */
function noneYet(s: Where): string {
  const early = runningEarly(s);
  return early === null ? NEVER : `nothing can be installed on the ${early} yet`;
}

/** What the drop overlay says before the drop: its title and lines, and what it announces: `install` (all of it, to
 *  the phone), `library` (all to the list of phones), `power-on` (content, and no phone to install it on). */
export interface DropWords {
  kind: "install" | "library" | "power-on";
  title: string;
  lines: string[];
}

/** What a drop on a running phone takes, said once in the drop overlay: what the phones take
 *  (`ngfxe_desc::content::ContentKind`, every build's routes), and skins (imported). */
export const INSTALLABLE =
  "Java apps, music, video clips, ringtones, recordings, pictures, business cards, calendar entries and skins";
/** What installs on a phone as its content (the running phone's *Actions › Install*): the drop's words without the
 *  skins (a skin is imported on the Skins page, from the configuration's Look, or by dropping its file). */
export const CONTENT_INSTALLABLE =
  "Java apps, music, video clips, ringtones, recordings, pictures, business cards and calendar entries";
/** What a drop on a running phone's view does, said in the overlay. */
export const ON_THE_PHONE = "Each file goes where the phone keeps it; what it doesn't take is turned down, with why";
/** What a drop into a folder of Phone content does. */
export const INTO_THE_FOLDER = "Any file goes there; the phone decides what it opens";
/** What a drop on a phone whose files go on its memory card does. */
export const ONTO_THE_CARD = "The phone is switched off for it, and starts again";
/** Where the firmware of a drop goes, as the overlay says it. */
const FIRMWARE_ADDED = "Flash images and phone instances: added";

/** Where firmware files go: to a build here (the open model's page's, else their model's). Only files that
 *  go to a build wherever they are dropped: an archive a build takes (`../model/library/packageForms.ts`: the factory's
 *  table) goes by its route; on a model's page in the browser that is its build, but a `.zip` is also an exported
 *  instance, which the desktop's window takes as one. Null where nothing builds here (the host builds none, or a phone
 *  runs). */
function packageLine(s: Partial<Pick<AppState, "phone" | "info">>): string | null {
  if (s.phone || !(s.info?.capabilities.includes("build_images") ?? false)) return null;
  return "Firmware files (.exe, .pm): to the build";
}

/** The overlay's words for a drag the browser describes as `guess`, given the page's state; `folder`: the folder of the
 *  phone's that Phone content shows, which then takes it. */
export function dropWords(
  s: Where & Partial<Pick<AppState, "info">>,
  guess: DragGuess,
  folder: PhoneFolder | null = null,
): DropWords {
  const target = contentTarget(s);
  // A phone that accepts content takes the entire drop. Otherwise a mixed drop can still import firmware.
  if (target === "phone") {
    return folder !== null
      ? { kind: "install", title: `Drop to put into ${folder.held.words}`, lines: [INTO_THE_FOLDER] }
      : { kind: "install", title: "Drop to put on the phone", lines: [ON_THE_PHONE] };
  }
  if (target === "card") {
    if (folder?.held.card !== true && !cardIn({ library: null, ...s }, ""))
      return { kind: "power-on", title: "No memory card in the phone", lines: [NO_CARD_TITLE] };
    return folder?.held.card === true
      ? { kind: "install", title: `Drop to put into ${folder.held.words}`, lines: [ONTO_THE_CARD] }
      : { kind: "install", title: "Drop to put on the memory card", lines: [ONTO_THE_CARD] };
  }
  const takes = s.phone?.face.abilities.content === true || toCard(s);
  if (s.phone && takes && typeof s.phone.state !== "object" && s.phone.state !== "closed") {
    if (target === "unavailable") return { kind: "power-on", title: "The demo installs nothing", lines: [] };
    if (target === "early") {
      const why = noneYet(s);
      return { kind: "power-on", title: `${why.charAt(0).toUpperCase()}${why.slice(1)}`, lines: [] };
    }
    return { kind: "power-on", title: "The phone is still starting", lines: ["Drop again once it runs"] };
  }
  if (guess === "content") {
    if (target === "unavailable") return { kind: "power-on", title: "The demo installs nothing", lines: [] };
    if (target === "never") return { kind: "power-on", title: "Nothing installs on this phone", lines: [] };
    if (target === "early") {
      const why = noneYet(s);
      return { kind: "power-on", title: `${why.charAt(0).toUpperCase()}${why.slice(1)}`, lines: [] };
    }
    return target === "starting"
      ? { kind: "power-on", title: "The phone is still starting", lines: ["Drop again once it runs"] }
      : { kind: "power-on", title: "No running phone", lines: ["Start a phone first"] };
  }
  const pkg = packageLine(s);
  // the content beside the firmware, and why it does not install now
  const later =
    target === "unavailable"
      ? "the demo installs nothing"
      : target === "never"
        ? NEVER
        : target === "early"
          ? noneYet(s)
          : target === "starting"
            ? "drop again once the phone runs"
            : "start a phone first";
  return {
    kind: "library",
    title: "Drop to add them",
    lines: [...(pkg !== null ? [pkg] : []), FIRMWARE_ADDED, `Content: ${later}`],
  };
}

/** Names for a line: the first three, and how many more. */
function namesWords(names: string[]): string {
  const shown = names.slice(0, 3).join(", ");
  return names.length > 3 ? `${shown} and ${names.length - 3} more` : shown;
}

/** What a drop's firmware is called: each folder's name (its files' first part), each loose file's. */
function firmwareNames(files: ImportFile[]): string[] {
  const names: string[] = [];
  for (const f of files) {
    const [top = f.path, ...rest] = f.path.split("/");
    const name = rest.length > 0 ? `${top} (a folder)` : top;
    if (!names.includes(name)) names.push(name);
  }
  return names;
}

/** A way's word, as Send by offers it. */
export const VIA_WORDS: Record<Via, string> = { cable: "Cable", infrared: "Infrared" };

/** Send by's choice that keeps each kind's own first way (nothing kept). */
export const EACH_OWN = "Best for each file";

/** The way a phone's kept Send by names among the ways its face offers; null: none kept, each kind its own first. */
export function sendVia(sendBy: string, ways: readonly SendWay[]): Via | null {
  return ways.find((w) => w.via === sendBy)?.via ?? null;
}

/** Why an item goes another way than the one chosen: the chosen way does not take its kind (null where it does, or
 *  none is chosen). */
export function otherWayWords(i: ItemView, chosen: Via | null): string | null {
  if (chosen === null || i.routes.length === 0 || i.routes.some((r) => r.via === chosen)) return null;
  const way = i.routes[i.route ?? 0];
  return way ? `${VIA_WORDS[chosen]} doesn't take this kind: it goes by ${VIA_WORDS[way.via].toLowerCase()}.` : null;
}

export function contentSlice(core: Core, set: StoreApi<AppState>["setState"], get: () => AppState): ContentSlice {
  const patch = (p: Partial<ContentState>) => {
    set({ content: { ...get().content, ...p } });
  };
  /** The queue shown beside the phone: a menu that stands over the page goes, or it would cover it. */
  const show = () => {
    patch({ open: true });
    const { menu } = get();
    if (menu.at === "sheet" && menu.sheetOpen) get().setSheet(false);
  };
  /** That the running phone takes no content yet, where the person looks. */
  const sayNone = () => {
    get().showNotice({ text: `Not installed: ${noneYet(get())}`, error: true });
  };
  // the queue as it changes (the core sends it whole)
  core.on("content", (view) => {
    // a queue that grew opens the panel, for files the host took in itself (its dialog, a drop onto its window) as for
    // the page's own
    const grew = view.items.length > (get().content.view?.items.length ?? 0);
    if (grew && get().phone && !runningInstalls(get())) {
      // the host's own files, on a phone that takes none yet: the core refused each as of a kind the phone has not
      sayNone();
      core.queue?.({ op: "clear" });
      return;
    }
    patch({ view });
    if (grew) show();
  });
  return {
    content: { available: core.install !== undefined, view: null, open: false },

    installFiles(files, folder) {
      if (files.length === 0) return;
      const s = get();
      if (addsByCard(s)) {
        void s.addToCard("", folder?.held.card === true ? folder : null, files);
        return;
      }
      if (!core.install || !s.content.available) {
        s.say("The demo installs nothing: run the full emulator to install content", true);
        return;
      }
      if (!s.phone) {
        s.say("Start a phone first", true);
        return;
      }
      if (!runningInstalls(s)) {
        sayNone();
        return;
      }
      // by the phone's Send by, where their kind has it (the queue keeps it for the files to come)
      core.queue?.({ op: "prefer", via: sendVia(s.phone.options.send_by, s.phone.face.send_ways ?? []) });
      core.install(files, folder);
      show();
      const what = files.length === 1 ? (files[0]?.name ?? "1 file") : `${files.length} files`;
      s.showNotice({ text: `Installing ${what}…`, error: false });
    },

    dropFiles(plan) {
      const s = get();
      const { content, firmware, skins } = plan;
      // skins imported wherever they are dropped
      if (skins.length > 0) s.importFiles(skins, "skins");
      const target = contentTarget(s);
      const fw = namesWords(firmwareNames(firmware));
      const ct = namesWords(content.map((f) => f.name));
      if (firmware.length > 0) s.importFiles(firmware, "images");
      // said where the person looks: the phone's hint line while one shows, else the launcher's foot
      const tell = (text: string, error: boolean) => {
        if (get().phone) get().showNotice({ text, error });
        else get().say(text, error);
      };
      if (content.length === 0) {
        if (firmware.length > 0 && s.phone) tell(`${fw} added`, false);
        return;
      }
      const shown = folderShown(get());
      if (target === "card") {
        void get().addToCard("", shown?.held.card === true ? shown : null, content);
        return;
      }
      if (target !== "phone") {
        const why =
          target === "unavailable"
            ? "the demo installs nothing: run the full emulator to install content"
            : target === "never"
              ? NEVER
              : target === "early"
                ? noneYet(s)
                : target === "starting"
                  ? "drop again once the phone runs"
                  : "start a phone first";
        tell(`${ct} not installed: ${why}${firmware.length > 0 ? `; ${fw} added` : ""}`, true);
        return;
      }
      // into a folder of the memory card shown: onto the card, the phone switched off and on again for it
      if (shown?.held.card === true) void get().addToCard("", shown, content);
      else get().installFiles(content, shown ?? undefined);
      if (firmware.length > 0) tell(`Queued ${ct}; added ${fw}`, false);
    },

    contentCommand(cmd) {
      core.queue?.(cmd);
    },

    sendBy(via) {
      const p = get().phone;
      if (!p) return;
      // kept with the phone (its settings, so it goes with an export), and the queue's way for the files to come
      const options = { ...p.options, send_by: via ?? "" };
      core.remember(p.key, options);
      set({ phone: { ...p, options } });
      core.queue?.({ op: "prefer", via });
    },

    showContent(open) {
      if (open) show();
      else patch({ open });
    },

    forgetContent() {
      patch({ view: null, open: false });
    },
  };
}

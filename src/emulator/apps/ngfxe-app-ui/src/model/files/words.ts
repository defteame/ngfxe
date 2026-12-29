// SPDX-License-Identifier: MPL-2.0
// Phone content's words: where a listing came from and when, what an action is called on this host (a host with its own
// dialogs asks where first, so its words end in "…"), and how far a save has come.

import { count } from "@ngfxe/ui-kit/format";

import type {
  CalendarEvent,
  DriveName,
  FileFrom,
  FileGroup,
  FilesSaving,
  FilesView,
  NoSim,
  PersonalData,
  PersonalFound,
  PersonalList,
  PersonalRow,
  PhoneApp,
  PhoneFile,
  PhoneFolder,
} from "../../core/types";
import type { Listed } from "./apps";
import { appsAt, countIn, listName, LISTS, type GroupRow, type Place } from "./listing";
import { filesSize, onCard } from "./memoryCard";
import { heldOf } from "./personal";

export const FILES_TITLE = "Phone content";
/** Said there of a phone whose files can't be read. */
export const CONTENT_UNREAD = "ngfxe can't show this phone's content.";
/** The memory card's dialog and the menu items that open it. */
export const CARD_TITLE = "Memory card";
export const EXPORT_ALL = "Export all content…";
export const ADD_FILES = "Add files…";
/** Where a phone that does not run takes none. */
export const ADD_RUNNING = "Files can be added while the phone runs.";
/** The same of a phone with a memory card in: its card takes files now. */
export const ADD_CARD = "Files can be added to the phone's memory while it runs, and to its memory card now.";
/** The same of a phone whose files all go on its memory card. */
export const ADD_CARD_ALONE = "Files are added to the phone's memory card.";
/** Where a phone's memory card is: why the phone is switched off to change it. */
export const CARD_PLACE = "The memory card is under the phone's battery.";
/** The question before the running phone is switched off for files on its memory card. */
export const CARD_ADD_TITLE = "Switch the phone off to add to its card?";
export const CARD_ADD_WHY = `${CARD_PLACE} The phone is switched off, the files are put on the card, and the phone starts again.`;
export const CARD_ADD_GO = "Switch off and add";
/** The same where files are deleted from it: said in *Delete…*'s own question. */
export const CARD_DELETE_WHY = `${CARD_PLACE} The phone is switched off for it, and starts again.`;
export const CARD_DELETE_GO = "Switch off and delete";
/** A folder made on it. */
export const NEW_FOLDER = "New folder…";
export const CARD_FOLDER_WHY = `${CARD_PLACE} The phone is switched off, the folder is made, and the phone starts again.`;
export const CARD_FOLDER_GO = "Switch off and create";
/** Said where files go on a memory card and none is in. */
export const NO_CARD_TITLE = "Files go onto a memory card, and there is none in the phone";
export const NO_CARD_WHY = "Put a card in, then add the files again.";
/** While the running phone is not switched off for its card yet: it writes to its memory. */
export const CARD_WAITS = "Waiting for the phone to finish writing. Then it is switched off.";
/** It went on writing, and was left running: what the person can do. */
export const CARD_WRITES =
  "The phone is still writing to its memory, so it was left on and its card was not changed. End what it is doing, such as a recording, or switch it off with its power key. Then try again.";
/** It was stopped while that was waited for. */
export const CARD_STOPPED = "The phone was stopped, so its memory card was not changed.";
/** Why a file of a phone's memory has no *Delete…*, where its card's files have one. */
/** Under the top of a phone's ROM drive. */
export const BUILT_IN = "Built into the phone. Programs are saved as they are in its ROM.";
export const DELETED_ON_PHONE = "To delete files in the phone's memory, use the phone's own menus.";
/** The same of a phone that shows its drives over a link, while it does not run. */
export const DELETED_RUNNING = "Files in the phone's memory can be deleted while it runs.";
export const EXPORT_INSTANCE = "Export phone instance";
/** Under the lists of a phone without a file system: what else saves what is on it. */
export const NO_FILE_SYSTEM = `This phone has no file system, so there are no files to save. ${EXPORT_INSTANCE}… saves the whole phone, Screenshot saves its screen, and Captured sounds keeps what it plays.`;
/** The one tick of an exported instance: what the phone did, beside what it is. */
export const LEAVE_HISTORY =
  "Leave out snapshots, replays, screenshots, captured sounds, sent multimedia messages and e-mails";
/** Of a running phone whose files its browser deleted: what its export can't take along, and the memory card that was
 *  taken out, whose file went with them. */
export const NO_HISTORY =
  "Its snapshots, replays, screenshots, captured sounds, sent multimedia messages and e-mails are not in the file.";
export const NO_CARD_OUT = "The memory card you took out isn't in the file either: the browser deleted it.";
/** What an exported instance holds that its person may have deleted: with its history, and always. */
export const HOLDS_HISTORY = "Snapshots and replays keep files deleted since.";
export const RECOVERABLE = "Files deleted on the phone can still be recovered from its memory.";

/** Every number of `text` kept on one line with its unit (`40.0 MB`, never `40.0` at a line's end and `MB` on the next):
 *  a no-break space between them. */
export function unitsKept(text: string): string {
  return text.replace(/(\d)[ \u00a0](B|KB|MB|GB|TB)\b/g, "$1\u00a0$2");
}

/** What *Export phone instance…* says it takes, of a phone `name` with `cards` memory cards (the one in it, the one
 *  taken out): all of them go along. */
export function instanceHolds(name: string, cards: number): string {
  const what =
    cards === 0
      ? "its memory and its settings"
      : `its memory, its memory ${cards === 1 ? "card" : "cards"} and its settings`;
  return `${name} as one file, with ${what}. Import it to have the phone back.`;
}

/** Where files deleted on a phone with `cards` memory cards can still be recovered from: each is in the zip. */
export const recoverable = (cards: number): string =>
  cards === 0
    ? RECOVERABLE
    : `Files deleted on the phone can still be recovered from its memory and its memory ${cards === 1 ? "card" : "cards"}.`;
/** Of a phone whose own memory can't be read: what of its files an export still has. */
export function onlyThose({ drives = [] }: Pick<FilesView, "drives">): string {
  const on = (drive: DriveName) => drives.some((d) => d.drive === drive);
  const card = "those on its memory card";
  const which = !on("built_in") ? card : on("card") ? `the built-in ones and ${card}` : "the built-in ones";
  return `Of the phone's files, only ${which} can be exported.`;
}
/** What a search leaves empty. */
export const NOTHING_FOUND = "Nothing found.";
/** The filter of what is shown, and what a list says that it leaves empty. */
export const SHOW_PREBUILT = "Show pre-built content";
export const ONLY_PREBUILT = "Only pre-built content is here.";
/** What an export takes: no matter what is shown. */
export const PREBUILT_SWITCH = "Include pre-built content";
export const PREBUILT_UNKNOWN = "Pre-built files can't be told apart on this phone.";
/** What no export holds. */
export const NOT_INCLUDED =
  "Settings and profiles, voice tags, the wallet, bookmarks and composed tunes are not included.";
export const OTHERS = "This holds other people's names and numbers.";
/** The same with the phone's file system in it, and what that may hold beside. */
export const ONLY_IN_SYSTEM =
  "Settings and profiles, voice tags, the wallet, bookmarks and composed tunes are only in the file system, in the phone's own formats.";
export const SYSTEM_HOLDS = "System files may hold saved passwords.";
/** Where the browser has no room for an export's zip file, `system`: with the phone's file system in it. */
export const noRoomWords = (system: boolean): string =>
  `This browser can't make a zip file this large. ${system ? "Untick File system, or save single folders from All files." : "Untick some of it and try again."}`;
/** Where a phone that does not run has no way to its personal data. */
export const START_FOR_LISTS = "Start the phone to include contacts, text messages, calendar and calls.";
export const START_TO_INCLUDE = "Start the phone to include them.";
export const SLOWER = "The phone runs slower while it is read.";
export const PAUSED = "The phone is paused: it is read once it goes on.";

export const FROM_WORDS: Record<FileFrom, string> = { camera: "From the camera", received: "Received" };

const two = (n: number) => String(n).padStart(2, "0");
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"] as const;

/** A moment in this computer's time: `18:03` today, `7 Dec 18:03` on another day, `7 Dec 2025 18:03` in another year;
 *  to the second beside a running phone. */
export function momentWords(at: number, now: number, seconds: boolean): string {
  const [d, n] = [new Date(at), new Date(now)];
  const time = `${two(d.getHours())}:${two(d.getMinutes())}${seconds ? `:${two(d.getSeconds())}` : ""}`;
  const year = d.getFullYear() === n.getFullYear();
  if (year && d.getMonth() === n.getMonth() && d.getDate() === n.getDate()) return time;
  return `${d.getDate()} ${MONTHS[d.getMonth()] ?? ""} ${year ? "" : `${d.getFullYear()} `}${time}`;
}

/** Where a listing stands, where a person needs to know it; null where it is the phone's files as they are. */
export function listingWords(view: FilesView | null): string | null {
  if (view === null || view.state === "reading") return "Reading…";
  if (view.state === "after_snapshot") return "The phone went back to a snapshot. Reading again…";
  if (view.state === "after_restart") return "The phone restarted. Reading again…";
  if (view.state === "failed") return "The files could not be read.";
  if (view.source === "image") return "The phone has not run yet: these are its flash image's files.";
  return view.source === "other_tab" ? "It runs in another tab: these are its files as they were last kept." : null;
}

/** When a running phone's files or a list were last read, under *Refresh*. */
export const lastReadWords = (at: number, now: number, seconds: boolean): string =>
  `Last read ${momentWords(at, now, seconds)}`;

/** When a listing is from, under *Refresh*: read, or of a phone that does not run here, kept; null where nothing says. */
export function listedWords(view: FilesView | null, now: number, running: boolean): string | null {
  if (view?.state !== "ready" || view.at === undefined) return null;
  return running ? lastReadWords(view.at, now, true) : `Last kept ${momentWords(view.at, now, false)}`;
}

/** So many apps, and files beside them: `4 apps`, `1 app, 2 files`, `2 files`. */
export function appsWords(apps: number, files: number): string {
  const said = [...(files > 0 && apps === 0 ? [] : [count(apps, "app")]), ...(files > 0 ? [count(files, "file")] : [])];
  return said.join(", ");
}

/** What a kind holds, at the end of its row: `6 · 356 KB`, in words where some of the apps' are files. */
export function heldWords(t: Omit<GroupRow, "group">): string {
  if (t.files === 0) return "None";
  const { apps = t.files } = t;
  return `${apps === t.files ? String(t.files) : appsWords(apps, t.files - apps)} · ${filesSize(t.bytes)}`;
}

/** How many a place's `rows` are: `4 files`, in *Apps and games* `4 apps`, a file that is no app counted as one. */
export function countAt(place: Place, rows: readonly Pick<Listed, "app">[]): string {
  const apps = appsAt(place) ? rows.filter((x) => x.app !== undefined).length : 0;
  return appsAt(place) ? appsWords(apps, rows.length - apps) : count(rows.length, "file");
}

/** An action's name on this host: `asks` where a dialog of the host's follows. */
const action = (words: string, asks: boolean) => (asks ? `${words}…` : words);

export function saveWords(saved: boolean, asks: boolean): string {
  return action(saved ? "Save again" : "Save", asks);
}

export function saveSomeWords(place: Place, rows: readonly Pick<Listed, "app">[], asks: boolean): string {
  return action(`Save ${countAt(place, rows)}`, asks);
}

export function saveAllWords(asks: boolean): string {
  return action("Save all", asks);
}

/** Where a copy went that the host's save dialog placed, in plain words: `Saved to <folder> as <name>` (a folder at a
 *  drive's or the file system's root keeps its separator). */
export function savedToWords(path: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  if (cut < 0) return `Saved as ${path}`;
  const at = path.slice(0, cut);
  const folder = at === "" || at.endsWith(":") ? path.slice(0, cut + 1) : at;
  return `Saved to ${folder} as ${path.slice(cut + 1)}`;
}

/** How far a save, an export or a delete has come. */
export function savingWords(p: Pick<FilesSaving, "done" | "of">, doing = "Saving"): string {
  return p.of === 1 ? `${doing} 1 file` : `${doing} ${Math.min(p.done + 1, p.of)} of ${p.of} files`;
}

/** `a`, `a and b`, `a, b and c`. */
const andList = (all: readonly string[]): string =>
  all.length < 2 ? (all[0] ?? "") : `${all.slice(0, -1).join(", ")} and ${all.at(-1) ?? ""}`;

/** Under the lists of a phone that gives a computer only the lists `given`: which of them stay on it; null where none does. */
export function staysWords(given: readonly PersonalList[]): string | null {
  const names = LISTS.filter((l) => !given.includes(l)).map((l) => listName(l).toLowerCase());
  if (names.length === 0) return null;
  const one = names.length === 1 && names[0] === "calendar";
  return `Its ${andList(names)} ${one ? "stays" : "stay"} on the phone: it doesn't give ${one ? "it" : "them"} to a computer.`;
}

/** Whether an app is among what was put on a memory card, which is installed from there. */
const isApp = (path: string) => /\.(jar|sis)$/i.test(path);
export const putApps = (put: readonly string[]): boolean => put.some(isApp);

/** Under that, of a phone whose apps from the card can stand in its menu under a number (its face's
 *  `card_apps_numbered`): the way that gives them their names, and what puts a number right. */
export const APPS_BY_BLUETOOTH = "Installing over Bluetooth works better on this phone.";
export const APPS_NUMBERED = "If the menu shows a number instead of the app's name, restart the phone.";

/** What was put on a memory card (`put`: each file from the card's top) and where a person opens it on the phone (`menu`,
 *  the way through its menus): an app is installed there. By the files' names, as the phone's own list shows them, and the
 *  card's `folders` by the phone's names for them. */
export function putWords(
  put: readonly string[],
  menu: string,
  runs: boolean,
  folders: readonly PhoneFolder[] = [],
): string {
  const name = (path: string) => path.slice(path.lastIndexOf("/") + 1);
  const [first = ""] = put;
  const one = put.length === 1;
  const path = first.split("/").slice(0, -1);
  const shown = folders.find((f) => f.held.card === true && f.held.path.join("/") === path.join("/"))?.folder.slice(1);
  const there = one
    ? `${name(first)} is on the memory card${path.length === 0 ? "" : `, in ${(shown ?? path).join(" › ")}`}.`
    : `${put.length} files are on the memory card.`;
  // a JAD goes beside its JAR, which is what is opened
  const apps = put.filter(isApp).map(name);
  const it = (apps.length > 0 ? apps.length === 1 : one) ? "it" : "them";
  const all = apps.length === put.length;
  const which = all ? it : apps.length <= NAMED ? andList(apps) : "the apps";
  const how =
    apps.length > 0
      ? `To install ${which}, ${runs ? `open ${it} on the phone` : `start the phone and open ${it} there`}`
      : `To open ${it}${runs ? " on the phone" : ", start the phone"}`;
  return `${there} ${how}: ${menu}.`;
}

/** One and several files of a kind, in a sentence. */
const NOUNS: Record<FileGroup, readonly [one: string, many: string]> = {
  photos: ["photo", "photos"],
  pictures: ["picture", "pictures"],
  sounds: ["sound", "sounds"],
  music: ["music file", "music files"],
  apps: ["app or game", "apps and games"],
  themes: ["theme", "themes"],
  messages: ["multimedia message", "multimedia messages"],
  other: ["other file", "other files"],
};
const VIDEOS = ["video", "videos"] as const;

type Asked = Pick<PhoneFile, "name" | "kind" | "group"> & { folder?: PhoneFile["folder"] };

/** Where the files *Delete…* asks about lie: on the phone's memory, on its memory card, or on both. */
function deletedFrom(all: readonly Asked[]): "phone" | "card" | "both" {
  const card = all.filter((f) => f.folder !== undefined && onCard({ folder: f.folder })).length;
  return card === 0 ? "phone" : card === all.length ? "card" : "both";
}

/** What *Delete…* deletes them from, and where they can still be recovered from after, by where they lie. */
const FROM = { phone: "the phone", card: "the memory card", both: "the phone and its memory card" } as const;
const RECOVERED_FROM = {
  phone: "the phone's memory",
  card: "the memory card",
  both: "the phone's memory and its memory card",
} as const;

/** How many files there are of each kind: `3 photos`, `1 sound`. */
function ofEachKind(all: readonly Asked[]): string[] {
  const counts = new Map<readonly [string, string], number>();
  for (const f of all) {
    const noun = f.group === "photos" && (f.kind === "3gp" || f.kind === "mp4") ? VIDEOS : NOUNS[f.group];
    counts.set(noun, (counts.get(noun) ?? 0) + 1);
  }
  return [...counts].map(([[one, many], n]) => `${n} ${n === 1 ? one : many}`);
}

/** How many files *Delete…* names; of more it says how many there are. */
const NAMED = 3;

/** What *Delete…* asks: a few files by their names, more by how many they are, and what where they are of one kind. */
export function deleteWords(all: readonly Asked[]): string {
  const from = FROM[deletedFrom(all)];
  if (all.length <= NAMED) {
    const names = all.map((f) => f.name ?? "a file without a name");
    return `Delete ${andList(names)} from ${from}?`;
  }
  const kinds = ofEachKind(all);
  return `Delete ${kinds.length === 1 ? (kinds[0] ?? "") : `${all.length} files`} from ${from}?`;
}

/** What they are, where *Delete…* names none and they are of several kinds. */
export function deletedKinds(all: readonly Asked[]): string | null {
  const kinds = all.length <= NAMED ? [] : ofEachKind(all);
  return kinds.length < 2 ? null : `${andList(kinds)}.`;
}

/** What goes with a folder, and that it can still be recovered from where it was (`card`: the memory card). */
export const folderHolds = ({ files }: { files: number }, card = true): string =>
  files === 0
    ? "There are no files in it."
    : `${count(files, "file")} in it ${files === 1 ? "goes" : "go"} too. Snapshots taken before keep ${files === 1 ? "it, and it" : "them, and they"} can still be recovered from ${RECOVERED_FROM[card ? "card" : "phone"]}.`;

/** What a folder is deleted from. */
export const folderFrom = (card: boolean): string => FROM[card ? "card" : "phone"];

/** Where a folder is made. */
export const folderPlace = (card: boolean): string => (card ? "on the memory card" : "on the phone");

/** What keeps them after: the snapshots, and where they lie. */
export const deletedKept = (all: readonly Asked[]): string =>
  `Snapshots taken before keep ${all.length === 1 ? "it, and it" : "them, and they"} can still be recovered from ${RECOVERED_FROM[deletedFrom(all)]}.`;

/** That what the apps among them saved goes too; null without an app. */
export function savedGoes(all: readonly Listed[]): string | null {
  const apps = all.flatMap((x) => x.app ?? []);
  if (apps.length === 0) return null;
  const they = apps.length === 1 ? "it" : "they";
  return `What ${they} saved goes too${apps.some((a) => a.kind === "game") ? ", scores for example" : ""}.`;
}

/** What of a choice can't be deleted; null where all of it can. */
export function undeletable(left: readonly Listed[]): string | null {
  const n = left.length;
  if (n === 0) return null;
  if (left.every((x) => x.app !== undefined)) return `${n === 1 ? "One app" : `${n} apps`} can't be deleted here.`;
  return n === 1
    ? "One file can't be deleted: it is the phone's own, or still being written."
    : `${n} files can't be deleted: they are the phone's own, or still being written.`;
}

/** What a save waits for, where the phone is still writing. */
export function waitingWords(names: readonly string[]): string | null {
  const [first] = names;
  if (first === undefined) return null;
  return names.length === 1
    ? `${first} is being written. It is saved at the next keep.`
    : `${names.length} files are being written. They are saved at the next keep.`;
}

/** How long a read still takes by its pace: `about 3 min left`; null until there is one to go by. */
export function timeLeft(pace: readonly { at: number; done: number }[], total: number): string | null {
  const [first, last] = [pace[0], pace.at(-1)];
  if (first === undefined || last === undefined) return null;
  const [ms, read] = [last.at - first.at, last.done - first.done];
  if (ms < 3000 || read <= 0) return null;
  const left = ((total - last.done) * ms) / read;
  return left < 60_000 ? "under a minute left" : `about ${Math.round(left / 60_000)} min left`;
}

/** How far a list's read has come, or what it waits for. */
export function readingWords(row: PersonalRow, pace: readonly { at: number; done: number }[]): string {
  if (row.state === "waiting") return row.why ?? "Waiting…";
  if (row.total === 0) return `Reading ${listName(row.list).toLowerCase()}…`;
  const left = timeLeft(pace, row.total);
  // the templates are read with the messages, and are none
  const of = row.list === "messages" ? String(row.total) : countIn(row.list, row.total);
  return `${row.done} of ${of}${left === null ? "" : ` · ${left}`}`;
}

/** An app's line in its list: its maker, its version and its size. */
export const appFacts = ({ vendor, version, size }: PhoneApp, formatSize: (bytes: number) => string): string[] => [
  ...(vendor === undefined ? [] : [vendor]),
  ...(version === undefined ? [] : [version]),
  formatSize(size),
];
/** Of a phone that deletes its apps itself alone. */
export const IN_ITS_MENU = "Delete it in the phone's own menu.";

const NO_SIM: Record<NoSim, string> = {
  out: "There is no SIM card in the phone",
  pin: "The SIM card's PIN has not been given",
  "not-given": "This phone doesn't share the contacts on its SIM card with a computer",
  unread: "The SIM card could not be read",
};

const lostWords = (n: number) => `${n} ${n === 1 ? "entry" : "entries"} could not be read.`;

type Short = Pick<PersonalFound, "no_sim" | "lost">;

/** What is to be said beside a list that was read, where it is not all. */
export function shortOf({ no_sim: why, lost }: Short): string[] {
  return [
    ...(why === undefined ? [] : [`${NO_SIM[why]}. This is what the phone itself keeps.`]),
    ...(lost > 0 ? [lostWords(lost)] : []),
  ];
}

/** A list's name beside the kinds of files, which have the multimedia messages among them. */
export const listTitle = (list: PersonalList): string =>
  list === "messages" ? "Text messages" : list === "calendar" ? "Calendar, to-do list and notes" : listName(list);

/** The same of an export of such lists, at its end, and which of them could not be read. */
export function exportShort({ found, no_sim: why, lost, unread = [] }: PersonalData): string[] {
  return [
    ...unread.filter((l) => (heldOf(l, found) ?? 0) === 0).map((l) => `${listTitle(l)} could not be read.`),
    ...(why === undefined
      ? []
      : [`${NO_SIM[why]}, so ${why === "not-given" ? "they aren't" : "what the card keeps is not"} in the export.`]),
    ...(lost > 0 ? [lostWords(lost)] : []),
  ];
}

/** How many messages and templates there are: `3 messages · 20 templates`; null where there is neither. */
export function messagesWords(messages: number, templates: number): string | null {
  const said = [
    ...(messages === 0 ? [] : [countIn("messages", messages)]),
    ...(templates === 0 ? [] : [`${templates} ${templates === 1 ? "template" : "templates"}`]),
  ];
  return said.length === 0 ? null : said.join(" · ");
}

const DATE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/;

/** A time of the phone's own clock: `7 Dec 2026 18:03`, its day alone where the hours mean nothing. */
export function phoneDate(time: string | null, day = false): string {
  const m = DATE.exec(time ?? "");
  if (m === null) return "";
  const date = `${Number(m[3])} ${MONTHS[Number(m[2]) - 1] ?? ""} ${m[1] ?? ""}`;
  return day ? date : `${date} ${m[4] ?? ""}:${m[5] ?? ""}`;
}

/** Whether a calendar entry is a day of every year by what it is, which need not be said. */
const everyYear = (e: Pick<CalendarEvent, "kind">) => e.kind === "birthday" || e.kind === "anniversary";

/** When a calendar entry is: its beginning and its end, its day alone where it is for whole days. */
export function eventWhen(e: Pick<CalendarEvent, "kind" | "start" | "end">): string {
  const yearly = everyYear(e);
  const days = yearly || e.kind === "memo";
  const start = phoneDate(e.start, days);
  const end = phoneDate(e.end, days);
  if (end === "" || end === start || yearly) return start;
  // the same day is said once
  const same = e.start?.slice(0, 10) === e.end?.slice(0, 10);
  return `${start} – ${same && e.end !== null ? e.end.slice(11, 16) : end}`;
}

/** How often an entry comes again, until when and which days it leaves out; null for once. */
export function repeatWords(e: Pick<CalendarEvent, "kind" | "repeat" | "until" | "without">): string | null {
  const { repeat, until, without } = e;
  if (repeat === null || (everyYear(e) && until === null && without.length === 0)) return null;
  const last = until === null ? "" : ` until ${phoneDate(until, true)}`;
  const not = without.length === 0 ? "" : `, not on ${without.map((day) => phoneDate(day, true)).join(", ")}`;
  return `${oftenWords(repeat)}${last}${not}`;
}

function oftenWords(repeat: NonNullable<CalendarEvent["repeat"]>): string {
  if (repeat === "monthly") return "Every month";
  if (repeat === "yearly") return "Every year";
  const h = repeat.hours;
  if (h === 24) return "Every day";
  if (h === 168) return "Every week";
  if (h === 336) return "Every two weeks";
  return h % 24 === 0 ? `Every ${h / 24} days` : `Every ${h} hours`;
}

/** An alarm's words; null without one. `byDay`: it is said by the hour it is at, as one that comes after a whole day began
 *  has to be. */
export function alarmWords(minutes: number | null, byDay = false): string | null {
  if (minutes === null) return null;
  if (byDay || minutes < 0) {
    const days = Math.max(0, Math.ceil(minutes / 1440));
    const at = days * 1440 - minutes;
    const two = (n: number) => String(n).padStart(2, "0");
    const before = days === 0 ? "" : days === 1 ? " the day before" : `, ${days} days before`;
    return `Alarm at ${two(Math.floor(at / 60))}:${two(at % 60)}${before}`;
  }
  if (minutes === 0) return "Alarm";
  if (minutes % 1440 === 0) return `Alarm ${minutes / 1440} ${minutes === 1440 ? "day" : "days"} before`;
  return minutes % 60 === 0 ? `Alarm ${minutes / 60} h before` : `Alarm ${minutes} min before`;
}

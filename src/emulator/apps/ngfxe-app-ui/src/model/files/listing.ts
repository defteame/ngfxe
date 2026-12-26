// SPDX-License-Identifier: MPL-2.0
// A phone's files as the browser shows them: the kinds it opens on, what lies at a place (a kind, or a folder of *All
// files*), the two filters, and what *Save all* takes. The core has told each file's kind from its bytes and its origin
// from its folder; nothing here looks at a name. Contacts, messages, the calendar and calls are places of the browser too
// (`./personal.ts` has what they show).

import type { Face, FileFrom, FileGroup, PersonalList, PhoneApp, PhoneFile } from "../../core/types";
import { withApps, type Listed } from "./apps";
import type { FolderAt } from "./drives";
import { CARD_FOLDER, onCard } from "./memoryCard";

/** Where the browser stands: the kinds, the files of one, a folder of *All files* (its names from the top), a list of the
 *  phone's personal data, a conversation of its messages (`Talk.id`), or its templates. */
export type Place =
  | { at: "kinds" }
  | { at: "group"; group: FileGroup }
  | { at: "folder"; path: readonly string[] }
  | { at: "personal"; list: PersonalList }
  | { at: "talk"; id: string }
  | { at: "templates" };

export const KINDS: Place = { at: "kinds" };
export const ALL_FILES: Place = { at: "folder", path: [] };
const MESSAGES: Place = { at: "personal", list: "messages" };

/** A kind's name, and what stands where there is none of it. */
const GROUP_WORDS: Record<FileGroup, { name: string; none: string }> = {
  photos: { name: "Photos and videos", none: "No photos or videos yet." },
  pictures: { name: "Pictures", none: "No pictures yet." },
  sounds: { name: "Sounds", none: "No sounds yet." },
  music: { name: "Music", none: "No music yet." },
  apps: { name: "Apps and games", none: "No apps or games yet." },
  themes: { name: "Themes", none: "No themes yet." },
  messages: { name: "Multimedia messages", none: "No multimedia messages yet." },
  other: { name: "Other files", none: "No other files." },
};

export const ALL_FILES_WORDS = "All files";

/** A list of personal data: its name, what stands where it holds nothing, and one and several of its records. */
const LIST_WORDS: Record<PersonalList, { name: string; none: string; one: string; many: string }> = {
  contacts: { name: "Contacts", none: "No contacts yet.", one: "contact", many: "contacts" },
  messages: { name: "Messages", none: "No messages yet.", one: "message", many: "messages" },
  calendar: { name: "Calendar", none: "Nothing in the calendar yet.", one: "entry", many: "entries" },
  calls: { name: "Calls", none: "No calls yet.", one: "call", many: "calls" },
};

/** The lists of personal data, in order. */
export const LISTS: readonly PersonalList[] = ["contacts", "messages", "calendar", "calls"];

/** The lists the phone of this face gives a computer over its cable; of one not known, all. */
export const listsGiven = (face: Pick<Face, "abilities"> | null): readonly PersonalList[] =>
  face === null ? LISTS : LISTS.filter((l) => face.abilities.lists[l]);

export const listName = (list: PersonalList): string => LIST_WORDS[list].name;
export const noneIn = (list: PersonalList): string => LIST_WORDS[list].none;

/** `1 contact`, `12 contacts`. */
export function countIn(list: PersonalList, n: number): string {
  return `${n} ${n === 1 ? LIST_WORDS[list].one : LIST_WORDS[list].many}`;
}

/** The kinds the browser always lists, empty or not: a photo taken while it is open shows up in its own. */
const ALWAYS: readonly FileGroup[] = ["photos", "pictures", "sounds", "apps", "themes"];
/** Every kind with a row of its own, in order. */
const ROWS: readonly FileGroup[] = ["photos", "pictures", "sounds", "music", "apps", "themes"];
/** The kinds of files *Export all content…* lists, in order (its multimedia messages are counted apart). */
const EXPORTED: readonly FileGroup[] = [...ROWS, "other"];

export function groupName(group: FileGroup): string {
  return GROUP_WORDS[group].name;
}

/** A place's title. */
export function placeName(place: Place): string {
  if (place.at === "group") return groupName(place.group);
  // a folder on the memory card by its whole path, the card first: its files never pass for the phone memory's
  if (place.at === "folder") {
    return place.path.length > 1 && place.path[0] === CARD_FOLDER
      ? place.path.join(" › ")
      : (place.path.at(-1) ?? ALL_FILES_WORDS);
  }
  if (place.at === "personal") return listName(place.list);
  if (place.at === "talk") return listName("messages");
  if (place.at === "templates") return "Templates";
  return "Phone content";
}

/** Whether a place lists the Java apps, as apps. */
export const appsAt = (place: Place): boolean => place.at === "group" && place.group === "apps";

/** What an empty place says. */
export function noneAt(place: Place): string {
  return place.at === "group" ? GROUP_WORDS[place.group].none : "No files here.";
}

/** The list of personal data a place is in; null in the files. */
export function listOf(place: Place): PersonalList | null {
  if (place.at === "personal") return place.list;
  return place.at === "talk" || place.at === "templates" ? "messages" : null;
}

/** The place a step up; null at the kinds. */
export function up(place: Place): Place | null {
  if (place.at === "kinds") return null;
  if (place.at === "folder" && place.path.length > 0) return { at: "folder", path: place.path.slice(0, -1) };
  if (place.at === "talk" || place.at === "templates") return MESSAGES;
  return KINDS;
}

export interface Tally {
  files: number;
  bytes: number;
}

export function tally(files: readonly Pick<PhoneFile, "size">[]): Tally {
  return { files: files.length, bytes: files.reduce((n, f) => n + f.size, 0) };
}

export interface GroupRow extends Tally {
  group: FileGroup;
  /** Of *Apps and games*: how many of its rows are apps, not files beside them. */
  apps?: number;
}

/** A kind's row, `rows` a phone's with its apps as apps: how many there are, and how much. */
function rowOf(group: FileGroup, rows: readonly Listed[]): GroupRow {
  const own = rows.filter((f) => f.group === group);
  const apps = group === "apps" ? { apps: own.filter((f) => f.app !== undefined).length } : {};
  return { group, ...tally(own), ...apps };
}

/** The kinds' rows: those always listed, and the others where the phone holds any (`files`), each with what is `shown` of
 *  it. */
export function groupRows(files: readonly Listed[], shown: readonly Listed[] = files): GroupRow[] {
  return ROWS.filter((g) => ALWAYS.includes(g) || files.some((f) => f.group === g)).map((g) => rowOf(g, shown));
}

export const isPrebuilt = (f: Pick<PhoneFile, "marks">): boolean => f.marks.includes("prebuilt");

/** A phone's files and apps as its kinds list them; without `prebuilt`, what came with the phone is left out. What a person
 *  saved in an app that came with it is theirs, and stays there as files. */
export function rowsOf(files: readonly PhoneFile[], apps: readonly PhoneApp[], prebuilt: boolean): Listed[] {
  const shown = (x: Pick<PhoneFile, "marks">) => prebuilt || !isPrebuilt(x);
  return withApps(files.filter(shown), apps.filter(shown));
}

export interface ExportRow extends GroupRow {
  /** How many files it writes: an app has a few. */
  written: number;
}

/** The kinds *Export all content…* offers: those the phone holds, each counted as the list of kinds counts it, as the switch
 *  stands. */
export function exportRows(files: readonly PhoneFile[], apps: readonly PhoneApp[], prebuilt: boolean): ExportRow[] {
  const rows = rowsOf(files, apps, prebuilt);
  return EXPORTED.filter((g) => files.some((f) => f.group === g)).map((g) => ({
    ...rowOf(g, rows),
    written: files.filter((f) => f.group === g && (prebuilt || !isPrebuilt(f))).length,
  }));
}

/** The folder a file lies in, as a fact of its row in a kind; null where it says what the file's own name does. A file on
 *  the memory card says so first, whatever its folder. */
export function folderFact(f: Pick<PhoneFile, "folder" | "name">): string | null {
  const folder = f.folder.at(-1);
  if (folder === undefined) return null;
  if (onCard(f)) return f.folder.length === 1 ? CARD_FOLDER : `${CARD_FOLDER} › ${folder}`;
  return (f.name ?? "").toLowerCase().startsWith(folder.toLowerCase()) ? null : folder;
}

/** A folder in a list: its name, its place, and all it holds at any depth. */
export interface FolderRow extends Tally {
  name: string;
  path: readonly string[];
}

/** What a place shows. */
export interface Listing {
  folders: FolderRow[];
  /** The files shown, in order; the apps in their kind. */
  files: Listed[];
  /** Everything there at any depth: what *Save all* is asked of. */
  within: Listed[];
}

const under = (f: PhoneFile, path: readonly string[]): boolean =>
  f.folder.length >= path.length && path.every((name, i) => f.folder[i] === name);

/** A kind's order: what the person made or received first, the newest at the top, then what came with the phone in the
 *  phone's own order. */
function byOwn(files: readonly Listed[]): Listed[] {
  const own = files.filter((f) => !isPrebuilt(f));
  const dated = own.filter((f) => f.time !== undefined);
  dated.sort((a, b) => (a.time === b.time ? 0 : (a.time ?? "") < (b.time ?? "") ? 1 : -1));
  return [...dated, ...own.filter((f) => f.time === undefined), ...files.filter(isPrebuilt)];
}

/** The folder a place is, of those that files can be put into, or of a drive's (`./drives.ts`); null elsewhere. */
export function folderAt<F extends FolderAt>(folders: readonly F[], place: Place): F | null {
  if (place.at !== "folder") return null;
  const { path } = place;
  return folders.find((f) => f.folder.length === path.length && path.every((name, i) => f.folder[i] === name)) ?? null;
}

/** Whether *Add files…* stands at a place of a running phone: where all begins, at the kinds that are always listed, and in
 *  a folder files can be put into (`folder`). */
export function addsAt(place: Place, folder: FolderAt | null): boolean {
  return place.at === "kinds" || (place.at === "group" && ALWAYS.includes(place.group)) || folder !== null;
}

/** What lies at `place`, kept to `from` where a filter is on; `folders`: the Gallery's, the empty ones too, or (`every`) all
 *  there are, in the order they are shown. */
export function listAt(
  files: readonly Listed[],
  place: Place,
  from: FileFrom | null = null,
  folders: readonly FolderAt[] = [],
  every = false,
): Listing {
  if (place.at === "kinds") return { folders: [], files: [], within: [...files] };
  if (place.at === "group") {
    const shown = byOwn(files.filter((f) => f.group === place.group && (from === null || f.from === from)));
    return { folders: [], files: shown, within: shown };
  }
  if (place.at !== "folder") return { folders: [], files: [], within: [] };
  const { path } = place;
  const within = files.filter((f) => under(f, path));
  const empty = folders.filter((f) => path.every((name, i) => f.folder[i] === name));
  const inOrder = every ? [...empty, ...within] : [...within, ...empty];
  const names = [...new Set(inOrder.flatMap((f) => f.folder[path.length] ?? []))];
  return {
    folders: names.map((name) => {
      const at = [...path, name];
      return { name, path: at, ...tally(within.filter((f) => under(f, at))) };
    }),
    files: within.filter((f) => f.folder.length === path.length),
    within,
  };
}

/** The filters a kind offers: the origins some of its files have and others have not (one that hid nothing would be no
 *  filter). */
export function filtersAt(files: readonly PhoneFile[], place: Place): FileFrom[] {
  if (place.at !== "group") return [];
  const all = files.filter((f) => f.group === place.group);
  return (["camera", "received"] as const).filter((from) => {
    const n = all.filter((f) => f.from === from).length;
    return n > 0 && n < all.length;
  });
}

/** Where a place is still there: itself, or the nearest folder above it that is. */
export function placeLeft(files: readonly PhoneFile[], place: Place, folders: readonly FolderAt[] = []): Place {
  if (place.at !== "folder") return place;
  let { path } = place;
  while (path.length > 0 && !files.some((f) => under(f, path)) && folderAt(folders, { at: "folder", path }) === null)
    path = path.slice(0, -1);
  return path === place.path ? place : { at: "folder", path };
}

/** A file with its bytes' state: a tick, a choice or a thumbnail of one that changed since is another's. */
export function fileMark(f: Pick<PhoneFile, "id" | "crc">): string {
  return `${f.id} ${f.crc}`;
}

/** The file after `gone` (`fileMark`s) in a list, or before them where they end it; null where none is left. */
export function rowAfter(files: readonly PhoneFile[], gone: ReadonlySet<string>): string | null {
  const left = files.filter((f) => !gone.has(fileMark(f)));
  const last = files.findLastIndex((f) => gone.has(fileMark(f)));
  return (files.slice(last + 1).find((f) => left.includes(f)) ?? left.at(-1))?.id ?? null;
}

/** The choice (`fileMark`s) as it stands after a listing changed: a file no longer there is no longer chosen, nor is one
 *  that took its number and name. */
export function stillThere(chosen: ReadonlySet<string>, files: readonly PhoneFile[]): ReadonlySet<string> {
  const marks = new Set(files.map(fileMark));
  return [...chosen].every((m) => marks.has(m)) ? chosen : new Set([...chosen].filter((m) => marks.has(m)));
}

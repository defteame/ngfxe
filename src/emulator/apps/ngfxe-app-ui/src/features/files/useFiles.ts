// SPDX-License-Identifier: MPL-2.0
// What the browser's parts share: a phone's files as the core last read them, its messages and personal data, the place
// shown, its filters, its search and what is chosen there, and the thumbnails. The files are open while something uses
// this. The choice, the search and where a photo is from are the place's, and go as it is left; the order and whether what
// came with the phone is shown are the browser's, and go as it closes.

import { useEffect, useMemo, useState } from "react";

import { Thumbs } from "@ngfxe/preview";

import type {
  Call,
  Contact,
  Core,
  FileFrom,
  FilesView,
  MultimediaMessage,
  PersonalList,
  PhoneApp,
  PhoneFile,
  PhoneFolder,
} from "../../core/types";
import { filesOf, idsOf, type Listed } from "../../model/files/apps";
import {
  driveAt,
  driveRows,
  drivesRead,
  type FolderAt,
  filesOnDrives,
  foldersOnDrives,
  listedId,
  takesFiles,
  DRIVES,
} from "../../model/files/drives";
import {
  addsAt,
  fileMark,
  filtersAt,
  folderAt,
  groupRows,
  type FolderRow,
  type GroupRow,
  isPrebuilt,
  KINDS,
  LISTS,
  listAt,
  type Listing,
  listOf,
  listsGiven,
  type Place,
  placeLeft,
  rowsOf,
  stillThere,
  tally,
  type Tally,
} from "../../model/files/listing";
import { CARD_FOLDER } from "../../model/files/memoryCard";
import { DEFAULT_SORT, shownOf, sortedBy, type Sort, type SortBy } from "../../model/files/order";
import {
  callMatches,
  contactMatches,
  namesOf,
  takenOfList,
  takenOfMessages,
  talkAt,
  talkMatches,
  talksOf,
  templatesFound,
  templatesOf,
  type Taken,
  type Talk,
  type Text,
} from "../../model/files/personal";
import { staysWords } from "../../model/files/words";
import {
  addsByCard,
  drivesReached,
  faceOf,
  foldersOver,
  hostCan,
  isOver,
  keepsFiles,
  keepsInFiles,
  runningInstalls,
} from "../../store/can";
import { useApp, useAppStore, useCore } from "../../store/context";
import { keptLists } from "../../store/kept";
import type { FilesBusy, ListRead, PersonalSlice } from "../../store/state";
import { iconsOf, ROW_ICON } from "./icons";

const NO_FILES: readonly PhoneFile[] = [];
const NO_APPS: readonly PhoneApp[] = [];
const NO_MESSAGES: readonly MultimediaMessage[] = [];
const NO_FOLDERS: readonly FolderAt[] = [];
const NO_LISTS = {};
const NOTHING: ReadonlySet<string> = new Set();

/** What a person set at a place, until they leave it. */
interface Here {
  at: string;
  from: FileFrom | null;
  chosen: ReadonlySet<string>;
  words: string;
}
const NOWHERE = { from: null, chosen: NOTHING, words: "" } as const;

export interface Files {
  /** The phone's key, `""` the running phone's. */
  phone: string;
  running: boolean;
  /** It keeps files; one without a file system has its lists alone. */
  keeps: boolean;
  /** Files go on its memory card, wherever they are added, and only its card's files are deleted. */
  byCard: boolean;
  /** It runs, and its drives are reached over a link: files and folders of its memory and its card are changed with the phone
   *  on. `reachable`: they would be, once it runs. */
  reached: boolean;
  reachable: boolean;
  /** Whether the folder is made or deleted over a link, with the phone on. */
  over: (folder: PhoneFolder) => boolean;
  /** Its lists are those in its files, whether it runs or not. */
  inFiles: boolean;
  view: FilesView | null;
  /** The files shown: without what came with the phone where that is left out. */
  files: readonly PhoneFile[];
  /** The kinds with what is shown of each, its apps as apps. */
  groups: readonly GroupRow[];
  /** What *All files* opens on: of a phone with drives all that is on them. Null until that is known. */
  everything: Tally | null;
  /** Its files can be shown and saved now. */
  ready: boolean;
  /** The drives of a phone that has them, at the top of *All files* until their files can be shown (`ready`). */
  drives: readonly FolderRow[];
  /** Its own files are missing from the place shown, as its memory can't be read (why is the view's `error`): the listing is
   *  its memory card's alone, or a running phone's with its files as last read. Not in the card's own folders, which are
   *  whole. */
  unread: boolean;
  busy: FilesBusy | null;
  /** A phone's memory card is being changed (its phone off for it): nothing else is added or deleted meanwhile. */
  cardBusy: boolean;
  saved: ReadonlySet<string>;
  /** A dialog of the host's follows a save (its words end in "…"). */
  asks: boolean;
  place: Place;
  go: (to: Place) => void;
  filters: readonly FileFrom[];
  from: FileFrom | null;
  setFrom: (from: FileFrom | null) => void;
  /** What came with the phone is shown, in every list; `marked`: there is some of it here, so that it can be chosen. */
  prebuilt: boolean;
  marked: boolean;
  showPrebuilt: (on: boolean) => void;
  /** The order of every list of files. */
  sort: Sort;
  sortBy: (by: SortBy) => void;
  /** What the list shown is searched for; `tools`: it is a list of files with something in it to search and to sort. */
  words: string;
  find: (words: string) => void;
  tools: boolean;
  listing: Listing;
  chosen: ReadonlySet<string>;
  choose: (ids: ReadonlySet<string>) => void;
  thumbs: Thumbs;
  /** The apps' own icons. */
  icons: Thumbs;
  /** The host's picture decoder, where it has one. */
  pictures: Core["pictures"];
  /** The running phone's personal data as it was read, or what a phone keeps of it in its files; null of another that does not
   *  run here. */
  lists: PersonalSlice["personal"] | null;
  /** Its lists that are shown; of one whose lists are not there, its multimedia messages. */
  has: readonly PersonalList[];
  /** Which of its lists it never gives a computer, in words; null where it gives all, or none is read over its cable. */
  stays: string | null;
  /** Its conversations, the multimedia messages among them. */
  talks: readonly Talk[];
  /** What is shown of its folder of templates: a person's own, and what came with the phone. */
  templates: readonly Text[];
  /** The running phone deletes files of its Gallery and its apps on request (those with `held`); `asked`: those a person is asked about. */
  deletes: boolean;
  /** Whether a file can be deleted here: the running phone's that it deletes, or one on a stopped phone's memory card. */
  deletable: (file: Listed) => boolean;
  asked: readonly Listed[] | null;
  askDelete: (files: readonly Listed[] | null) => void;
  /** A folder shown as what a delete names it by, where it can be deleted: one of the memory card's that takes files (none of a
   *  phone's own system folders on it), or a person's own in the memory of a running phone whose folders are reached; null for
   *  any other. */
  folderHeld: (folder: FolderRow) => PhoneFolder | null;
  /** The folder shown, where a folder can be made in it: one of the memory card's, or one that takes files in the memory of a
   *  running phone whose folders are reached; null elsewhere. */
  makes: PhoneFolder | null;
  /** The names in the folder shown, whatever a search leaves of them. */
  taken: readonly string[];
  /** *Add files…* stands here: the phone runs, and takes files, or the folder shown is on its memory card, or every file
   *  goes there. */
  adds: boolean;
  /** The folder shown, where files can be put into it: the running phone's, or one on the memory card of any phone; null
   *  elsewhere. */
  into: PhoneFolder | null;
  /** A contact's name by a number; empty where none has it. */
  nameOf: (number: string) => string;
}

/** The lists a place reads as it opens: its own, and the contacts after the messages, for the names. */
export function readsFor(list: PersonalList, read: PersonalSlice["personal"]): PersonalList[] {
  return list === "messages" && read.contacts.found === null ? ["messages", "contacts"] : [list];
}

/** The read of personal data that stands at the place: its own list's, under way or ended without its list, then the names'
 *  beside the messages while they are read; null where there is none. */
export function readAt(f: Pick<Files, "place" | "lists">): ListRead | null {
  const list = listOf(f.place);
  if (list === null || f.lists === null) return null;
  const own = f.lists[list];
  if (own.row !== null && own.row.state !== "ready") return own;
  const names = f.lists.contacts;
  const going = names.row?.state === "waiting" || names.row?.state === "reading";
  return list === "messages" && going ? names : null;
}

/** Whether something of the list at the place is shown: its read then stands at the foot, where it moves nothing. */
export function holdsAt(f: Pick<Files, "place" | "lists" | "talks">): boolean {
  const list = listOf(f.place);
  return list !== null && ((list === "messages" && f.talks.length > 0) || (f.lists?.[list].found ?? null) !== null);
}

/** The running phone's contacts as they are searched for. */
export function contactsFound(f: Pick<Files, "lists" | "words">): readonly Contact[] {
  const all = f.lists?.contacts.found?.found.contacts ?? [];
  return f.words.trim() === "" ? all : all.filter((c) => contactMatches(c, f.words));
}

/** The calls as they are searched for. */
export function callsFound(f: Pick<Files, "lists" | "words" | "nameOf">): readonly Call[] {
  const all = f.lists?.calls.found?.found.calls ?? [];
  return all.filter((c) => callMatches(c, f.words, f.nameOf));
}

/** The conversations as they are searched for. */
export function talksFound(f: Pick<Files, "talks" | "words" | "nameOf">): readonly Talk[] {
  return f.talks.filter((t) => talkMatches(t, f.words, f.nameOf));
}

type Shown = Pick<Files, "place" | "lists" | "talks" | "templates" | "words" | "nameOf">;

/** What *Save* takes of the list, the conversation or the templates: what is shown; null where there is nothing. */
export function takenAt(f: Shown): Taken | null {
  const { place, lists, talks, templates } = f;
  // the texts are on their way: what is there is not all
  const texts = lists?.messages;
  const coming = texts?.found === null && ["waiting", "reading"].includes(texts.row?.state ?? "");
  if (coming && place.at === "personal" && place.list === "messages") return null;
  const contacts = lists?.contacts.found?.found.contacts ?? null;
  const talk = place.at === "talk" ? talkAt(talks, place.id) : null;
  if (talk !== null) return takenOfMessages(talk.said, [], contacts);
  if (place.at === "templates") return templates.length === 0 ? null : takenOfMessages([], templates, null);
  if (place.at !== "personal") return null;
  if (place.list === "messages") {
    const said = talksFound(f).flatMap((t) => t.said);
    const beside = templatesFound(templates, f.words);
    return said.length + beside.length === 0 ? null : takenOfMessages(said, beside, contacts);
  }
  const read = lists?.[place.list].found?.found;
  const found =
    read !== undefined && place.list === "contacts"
      ? { ...read, contacts: [...contactsFound(f)] }
      : read !== undefined && place.list === "calls"
        ? { ...read, calls: [...callsFound(f)] }
        : read;
  const taken = found === undefined ? null : takenOfList(place.list, found, contacts);
  return taken === null || taken.records === 0 ? null : taken;
}

/** Whether a save of `row` alone is under way. */
export function savesNow(f: Pick<Files, "busy">, row: Listed): boolean {
  const ids = idsOf([row]);
  const { busy } = f;
  return busy?.what === "save" && busy.ids.length === ids.length && busy.ids.every((id, i) => id === ids[i]);
}

/** Whether a save stands at the foot: one of several files, or one that waits for the phone (a quick one shows on its own
 *  button alone). */
export const savingAtFoot = (f: Pick<Files, "busy">): boolean =>
  f.busy?.what === "delete" ||
  (f.busy?.what === "save" && f.busy.personal !== true && (f.busy.ids.length > 1 || f.busy.waiting.length > 0));

/** Whether the browser has anything at its foot: a save or a read under way, or a place with something to save. */
export const hasFoot = (f: Files): boolean =>
  savingAtFoot(f) ||
  (holdsAt(f) && readAt(f) !== null) ||
  (f.ready && f.place.at !== "kinds" && (f.listing.within.length > 0 || takenAt(f) !== null));

/** A phone's files open, and where the browser stands in them. */
export function useFiles(phone: string): Files {
  const store = useAppStore();
  useEffect(() => store.getState().watchFiles(phone), [store, phone]);
  const state = useApp((s) => s.phoneFiles[phone]);
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const keeps = useApp((s) => phone !== "" || keepsFiles(s));
  const byCard = useApp((s) => addsByCard(s, phone));
  const face = useApp((s) => faceOf(s, phone));
  const given = useMemo(() => listsGiven(face), [face]);
  const reached = useApp((s) => drivesReached(s, phone));
  const overLink = useApp((s) => foldersOver(s, phone));
  const reachable = useApp((s) => faceOf(s, phone)?.abilities.drives === true);
  const inFiles = useApp((s) => keepsInFiles(s, phone));
  const cardBusy = useApp((s) => s.cardBusy);
  const view = state?.view ?? null;
  const listed = view?.files ?? NO_FILES;
  const gone = state?.gone ?? NOTHING;
  const all = useMemo(() => (gone.size === 0 ? listed : listed.filter((x) => !gone.has(fileMark(x)))), [listed, gone]);
  const prebuilt = state?.prebuilt ?? true;
  const files = useMemo(() => (prebuilt ? all : all.filter((x) => !isPrebuilt(x))), [all, prebuilt]);
  // in the kinds the apps are apps, and everywhere else their files
  const apps = view?.apps ?? NO_APPS;
  const rows = useMemo(() => rowsOf(all, apps, true), [all, apps]);
  const shownRows = useMemo(() => (prebuilt ? rows : rowsOf(all, apps, false)), [rows, all, apps, prebuilt]);
  const groups = useMemo(() => groupRows(rows, shownRows), [rows, shownRows]);
  const kept = state?.place ?? KINDS;
  // *All files* of a phone with drives begins with them; their lists are read as it is opened, and again as they change
  const onDrives = state?.drives ?? NO_LISTS;
  const byDrive = view?.drives !== undefined;
  const inFolders = kept.at === "folder";
  // what is left out of them is counted from their lists too
  const readsDrives = inFolders || !prebuilt;
  useEffect(() => {
    if (readsDrives && view?.drives !== undefined) void store.getState().readDrives(phone);
  }, [store, phone, readsDrives, view?.drives]);
  const everything = useMemo(() => {
    if (!view || !byDrive) return tally(files);
    if (!prebuilt)
      return drivesRead(view, onDrives) ? tally(filesOnDrives(view, onDrives).filter((x) => !isPrebuilt(x))) : null;
    return driveRows(view, true).reduce((n, d) => ({ files: n.files + d.files, bytes: n.bytes + d.bytes }), tally([]));
  }, [view, byDrive, onDrives, files, prebuilt]);
  const tree = useMemo(
    () =>
      inFolders && view && byDrive
        ? filesOnDrives(view, onDrives).filter(
            (x) => gone.size === 0 || !gone.has(fileMark({ ...x, id: listedId(x.id) })),
          )
        : all,
    [inFolders, view, byDrive, onDrives, all, gone],
  );
  const shownTree = useMemo(() => (prebuilt ? tree : tree.filter((x) => !isPrebuilt(x))), [tree, prebuilt]);
  const folders = useMemo(() => {
    if (!inFolders || !view || !byDrive) return view?.folders ?? NO_FOLDERS;
    const every = foldersOnDrives(view, onDrives);
    return prebuilt ? every : every.filter((f) => f.folder[0] !== DRIVES.built_in);
  }, [inFolders, view, byDrive, onDrives, prebuilt]);
  const read = view?.state === "ready" && (!inFolders || drivesRead(view, onDrives));
  // a folder emptied meanwhile: the nearest above it that is still there (once there is a listing to say so)
  const place = read ? placeLeft(tree, kept, folders) : kept;

  // the filter, the search and the choice, for the place they were made at
  const at = JSON.stringify(place);
  const [held, setHeld] = useState<Here>({ at, ...NOWHERE });
  const here = held.at === at ? held : { at, ...NOWHERE };
  const [everyHere, shownHere] = place.at === "group" ? [rows, shownRows] : [tree, shownTree];
  const filters = useMemo(() => filtersAt(rows, place), [rows, at]); // eslint-disable-line react-hooks/exhaustive-deps -- `at` is the place
  const from = here.from !== null && filters.includes(here.from) ? here.from : null;
  const sort = state?.sort ?? DEFAULT_SORT;
  const listing = useMemo(
    () => shownOf(listAt(shownHere, place, from, folders, byDrive), place, here.words, sort),
    [shownHere, folders, byDrive, at, from, here.words, sort], // eslint-disable-line react-hooks/exhaustive-deps -- `at` is the place
  );
  // everything there, whatever is left out of it
  const whole = useMemo(() => listAt(everyHere, place, null, folders).within, [everyHere, folders, at]); // eslint-disable-line react-hooks/exhaustive-deps -- `at` is the place
  const names = useMemo(() => {
    const at = listAt(tree, place, null, folders);
    return place.at === "folder" ? [...at.folders, ...at.files].map((x) => x.name ?? "") : [];
  }, [tree, folders, at]); // eslint-disable-line react-hooks/exhaustive-deps -- `at` is the place
  const ready = read;
  const chosen = useMemo(() => stillThere(here.chosen, listing.files), [here.chosen, listing]);

  const [asked, askDelete] = useState<readonly Listed[] | null>(null);
  const { pictures, readPersonal, deleteFiles, makeFolder, cardAdd, cardFolder, cardDelete } = useCore();
  const installs = useApp(runningInstalls);
  const thumbs = useMemo(
    () => new Thumbs({ bytes: (f) => store.getState().fileBytes(phone, f.id), decoder: pictures?.decode ?? null }),
    [store, phone, pictures],
  );
  const icons = useMemo(() => iconsOf((f) => store.getState().fileBytes(phone, f.id), ROW_ICON), [store, phone]);
  const personal = useApp((s) => s.personal);
  const ownLists = useMemo(() => (inFiles ? keptLists(view) : null), [inFiles, view]);
  const lists = ownLists ?? (phone === "" && readPersonal !== undefined ? personal : null);
  const texts = lists?.messages.found?.found.messages ?? null;
  const messages = view?.messages ?? NO_MESSAGES;
  const talks = useMemo(() => talksOf(texts ?? [], messages), [texts, messages]);
  const kinds = place.at === "kinds" || listOf(place) === "messages";
  const everyTemplate = useMemo(() => templatesOf(texts ?? []), [texts]);
  const templates = useMemo(
    () => (prebuilt ? everyTemplate : everyTemplate.filter((t) => !t.m.prebuilt)),
    [everyTemplate, prebuilt],
  );
  // the running phone's folders take files over a link that reaches them, the card's whether the phone runs or not
  const takes = phone === "" && installs && !byCard;
  const shown = read ? takesFiles(folderAt(folders, place)) : null;
  const into = shown?.held.card === true ? (cardAdd === undefined ? null : shown) : takes ? shown : null;
  // a file added goes onto the card: not offered where the phone's own memory and its ROM are shown
  const onOwnDrive = ["phone", "built_in"].includes(driveAt(place) ?? "");
  // whether a row's files are all on the card, where a card reader deletes them
  const onItsCard = (x: Listed) => {
    const own = filesOf(x, listed);
    return own.length > 0 && own.every((f) => f.held?.card === true);
  };
  const contacts = lists?.contacts.found?.found.contacts ?? null;
  const nameOf = useMemo(() => namesOf(contacts ?? []), [contacts]);
  return {
    phone,
    running: phone === "",
    keeps,
    byCard,
    reached,
    reachable,
    over: (folder) => isOver(overLink, folder),
    inFiles,
    view,
    files,
    groups,
    everything,
    ready,
    drives:
      !read && view?.state === "ready" && place.at === "folder" && place.path.length === 0
        ? driveRows(view, prebuilt)
        : [],
    unread:
      ready &&
      view.error !== undefined &&
      !(place.at === "folder" && place.path[0] === CARD_FOLDER) &&
      !["card", "built_in"].includes(driveAt(place) ?? ""),
    busy: state?.busy ?? null,
    cardBusy,
    saved: state?.saved ?? NOTHING,
    asks,
    place,
    go: (to) => {
      store.getState().goFiles(phone, to);
    },
    filters,
    from,
    setFrom: (f) => {
      setHeld({ ...here, from: f, chosen: NOTHING });
    },
    prebuilt,
    marked: whole.some(isPrebuilt) || (kinds && place.at !== "talk" && everyTemplate.some((t) => t.m.prebuilt)),
    showPrebuilt: (on) => {
      // a file that is out of sight is no longer chosen
      const left = listing.files.filter((x) => !isPrebuilt(x)).map(fileMark);
      if (!on) setHeld({ ...here, chosen: new Set(left.filter((m) => here.chosen.has(m))) });
      store.getState().showPrebuilt(phone, on);
    },
    sort,
    sortBy: (by) => {
      store.getState().sortFiles(phone, sortedBy(sort, by));
    },
    words: here.words,
    find: (words) => {
      // what is out of sight is no longer chosen, as with the filter
      const found = shownOf(listAt(shownHere, place, from, folders, byDrive), place, words, sort).files;
      setHeld({ ...here, words, chosen: stillThere(here.chosen, found) });
    },
    tools: (place.at === "group" || place.at === "folder") && (!ready || whole.length > 0),
    listing,
    chosen,
    choose: (ids) => {
      setHeld({ ...here, from, chosen: ids });
    },
    thumbs,
    icons,
    pictures,
    lists,
    has: inFiles ? LISTS : lists === null ? ["messages"] : given,
    stays: inFiles || lists === null ? null : staysWords(given),
    talks,
    templates,
    deletes: phone === "" && deleteFiles !== undefined && !inFiles,
    deletable: (x) =>
      phone === "" && !byCard
        ? x.held !== undefined && deleteFiles !== undefined
        : onItsCard(x) && cardDelete !== undefined,
    asked,
    askDelete,
    folderHeld: (folder) => {
      const held = read ? takesFiles(folderAt(folders, { at: "folder", path: folder.path })) : null;
      if (held === null || held.stays === true || held.held.path.length === 0) return null;
      const can = isOver(overLink, held)
        ? deleteFiles !== undefined
        : held.held.card === true && cardDelete !== undefined;
      return can ? held : null;
    },
    makes:
      shown !== null &&
      (isOver(overLink, shown) ? makeFolder !== undefined : shown.held.card === true && cardFolder !== undefined)
        ? shown
        : null,
    taken: names,
    adds:
      (takes && addsAt(place, into)) || into?.held.card === true || (byCard && cardAdd !== undefined && !onOwnDrive),
    into,
    nameOf,
  };
}

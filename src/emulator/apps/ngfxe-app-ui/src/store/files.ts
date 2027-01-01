// SPDX-License-Identifier: MPL-2.0
// A phone's own files (*Phone content*, *Export all content…*): the store's own slice, spread into `store.ts`. The core
// reads them from the phone's memory while something shows them (`watchFiles`), and sends them again whenever they
// change; it names, writes and packs what is saved. In a browser what is saved comes as a download, which says so
// itself; a host that wrote it where its dialog said leaves the saying to the page (`filesSaid`). The page keeps no
// record of what was saved: a tick lasts as long as the listing is shown.

import type { StoreApi } from "zustand/vanilla";

import type { Core, DriveList, FilesSaved, LeftOut, MadeCard, PhoneFolder } from "../core/types";
import { filesOf, idsOf } from "../model/files/apps";
import { allIn, filesOnDrives, foldersOnDrives, listedId, takesFiles } from "../model/files/drives";
import { fileMark, folderAt, KINDS } from "../model/files/listing";
import { DEFAULT_SORT } from "../model/files/order";
import { partsOf } from "../model/files/personal";
import {
  CARD_STOPPED,
  CARD_WAITS,
  CARD_WRITES,
  exportShort,
  folderPlace,
  noRoomWords,
  unitsKept,
} from "../model/files/words";
import { errorText } from "../shared/lib/text";
import { addsByCard, cardIn, faceOf, foldersOver, isOver, keepsInFiles } from "./can";
import { isShort, keptData } from "./kept";
import { cardOf } from "./phones";
import type { AppState, CardAsk, FilesBusy, FilesSlice, PhoneFilesState } from "./state";
import { menuShown } from "./ui";

const NONE: PhoneFilesState = {
  view: null,
  drives: {},
  busy: null,
  exported: null,
  noRoom: null,
  saved: new Set(),
  gone: new Set(),
  place: KINDS,
  prebuilt: true,
  sort: DEFAULT_SORT,
};

const NO_FILES = "This host does not read a phone's files.";
/** How long a running phone that is not to be switched off yet goes unsaid, ms: one that writes nothing answers at once. */
const WAIT_SAID_MS = 300;

/** Whether *Phone content* is in the running phone's menu now. */
const contentShown = (s: Pick<AppState, "menu">) => menuShown(s.menu) && s.menu.section === "files";

/** The folder of the running phone's Gallery that Phone content shows, where files can be put into it: what is dropped on the
 *  page then goes there. */
export function folderShown(s: Pick<AppState, "menu" | "phoneFiles">): PhoneFolder | null {
  const now = s.phoneFiles[""];
  const place = now?.place;
  if (!contentShown(s) || now?.view?.state !== "ready" || place?.at !== "folder") return null;
  const { view, drives } = now;
  return view.drives === undefined
    ? folderAt(view.folders ?? [], place)
    : takesFiles(folderAt(foldersOnDrives(view, drives), place));
}

export function filesSlice(core: Core, set: StoreApi<AppState>["setState"], get: () => AppState): FilesSlice {
  /** How many views show each phone's files. */
  const watching = new Map<string, number>();
  /** The notices of files left out so far, for their ids. */
  let notices = 0;
  /** The drives' lists on their way, by the phone and the list. */
  const reading = new Set<string>();
  const patch = (key: string, p: Partial<PhoneFilesState>) => {
    const all = get().phoneFiles;
    set({ phoneFiles: { ...all, [key]: { ...(all[key] ?? NONE), ...p } } });
  };
  const drop = (key: string) => {
    set({ phoneFiles: Object.fromEntries(Object.entries(get().phoneFiles).filter(([k]) => k !== key)) });
  };
  core.on("files", (view) => {
    if (!watching.has(view.key)) return;
    // a file once no longer listed is gone; one that comes again with the same bytes is there again
    const { gone, drives } = get().phoneFiles[view.key] ?? NONE;
    const marks = new Set(view.files.map(fileMark));
    // the list of a drive that is no longer there goes; one that changed stands until the next is read
    const there = (view.drives ?? []).map((d) => d.drive as string);
    const left = Object.entries(drives).filter(([d]) => there.includes(d));
    patch(view.key, {
      view,
      drives: Object.fromEntries(left),
      gone: gone.size === 0 ? gone : new Set([...gone].filter((m) => marks.has(m))),
    });
  });
  core.on("filesDeleting", ({ done, of, why }) => {
    const busy = get().phoneFiles[""]?.busy;
    if (busy?.what !== "delete") return;
    const { why: _, ...rest } = busy;
    patch("", { busy: { ...rest, done, of, ...(why === undefined ? {} : { why }) } });
  });
  core.on("filesSaving", ({ key, done, of, waiting }) => {
    const busy = get().phoneFiles[key]?.busy;
    if (busy) patch(key, { busy: { ...busy, done, of, waiting: waiting ?? [] } });
  });

  /** A save or an export run to its end: how it stands meanwhile, then its answer, or null where it failed (said). */
  const run = async <T>(key: string, busy: FilesBusy, work: () => Promise<T>): Promise<T | null> => {
    if (get().phoneFiles[key]?.busy) return null;
    patch(key, { busy });
    try {
      return await work();
    } catch (e) {
      get().say(errorText(e), true);
      return null;
    } finally {
      patch(key, { busy: null });
      // nothing shows them any more, and nothing is under way
      if (!watching.has(key)) drop(key);
    }
  };
  /** The files left as they were, each with why. */
  const sayLeft = (left: readonly LeftOut[], done: string, id?: string) => {
    const one = left.length === 1 ? left[0] : undefined;
    set({
      filesSaid: {
        text: one ? `${one.name} was not ${done}` : `${left.length} files were not ${done}`,
        more: one ? one.why : left.map((l) => `${l.name}: ${l.why}`).join("\n"),
        left: true,
        ...(id === undefined ? {} : { id }),
      },
    });
  };
  /** What a save did, for the toast where the page has nothing else to say it. */
  const say = (done: FilesSaved, short: readonly string[] = [], id?: string) => {
    const left = done.left_out ?? [];
    const n = `${done.files} ${done.files === 1 ? "file" : "files"}`;
    if (left.length > 0) {
      sayLeft(left, "saved", id);
    } else if (short.length > 0) {
      set({ filesSaid: { text: `Exported ${n}`, more: short.join("\n"), left: true } });
    } else if (done.path !== undefined) {
      const what = done.files === 1 ? done.name : n;
      // a place that gives no folder has nothing but the name again
      set({ filesSaid: { text: `Saved ${what}`, ...(done.path === what ? {} : { more: done.path }), left: false } });
    }
  };

  /** The notices of what was left out, after a save of the phone `key` that answered for the files `again` and missed
   *  `missed`: one whose files were all asked for again goes, saved now or named by this save's own, which takes its
   *  place. Gives the id of this save's notice, where it needs one. */
  const leftBy = (key: string, again: readonly string[], missed: ReadonlySet<string>): string | undefined => {
    const before = get().filesLeft;
    const now = before.map((l) =>
      l.key === key ? { ...l, files: new Set([...l.files].filter((f) => !again.includes(f))) } : l,
    );
    const id =
      missed.size === 0 ? undefined : (now.find((l) => l.files.size === 0)?.id ?? `files-left-${String(++notices)}`);
    const left = now.filter((l) => l.files.size > 0);
    set({ filesLeft: id === undefined ? left : [...left, { id, key, files: missed }] });
    return id;
  };

  /** Says what went wrong with a card, each number with its unit on one line: in its dialog, which lies over the status
   *  bar, or there where it was closed. */
  const cardWrong = (text: string) => {
    const said = unitsKept(text);
    if (get().cardOpen === null) get().showNotice({ text: said, error: true });
    else set({ cardWrong: said });
  };

  /** Whether the running phone `key` can be switched off now: it has written what it was writing to its memory, which is
   *  said while it takes a moment. Else why the card stays as it is. */
  const settled = async (key: string): Promise<string | null> => {
    if (!core.finishWriting) return null;
    const said = setTimeout(() => {
      set({ cardDoing: CARD_WAITS });
    }, WAIT_SAID_MS);
    try {
      const still = await core.finishWriting();
      const p = get().phone;
      if (p?.key !== key || typeof p.state === "object" || p.state === "closed") return CARD_STOPPED;
      return still ? null : CARD_WRITES;
    } catch (e) {
      return errorText(e);
    } finally {
      clearTimeout(said);
    }
  };

  /** `change` done to the memory card of the phone `key` while it is off: a running phone is switched off first, once it has
   *  written what it was writing, and on again by itself. Meanwhile what goes on is said (`off` while a running phone is
   *  off for it, else `doing`). Once the card is changed, what was done is said at once, in a toast, where a running phone's
   *  page says it too (Home's line alone would not; null: *Phone content* says it), the phone then starting again (its
   *  state says so); what went wrong is said once it has started, as a start clears what was said before it. Nothing else
   *  changes the card meanwhile. */
  const changeCard = async (key: string, change: () => Promise<string | null>, doing: string, off = doing) => {
    if (get().cardBusy) return;
    const runs = get().phone?.key === key;
    set({ cardBusy: true, cardDoing: runs ? null : doing, cardWrong: null, cardPut: null });
    const why = runs ? await settled(key) : null;
    if (why !== null) {
      set({ cardBusy: false, cardDoing: null });
      cardWrong(why);
      return;
    }
    if (runs) set({ cardDoing: off });
    const told: { wrong: string | null } = { wrong: null };
    const changed = async () => {
      try {
        const done = await change();
        set({ cardDoing: null, ...(done === null ? {} : { filesSaid: { text: done, left: false } }) });
      } catch (e) {
        told.wrong = errorText(e);
        set({ cardDoing: null });
      }
    };
    if (runs) await get().restart("kept", { off: changed });
    else await changed();
    set({ cardBusy: false, cardDoing: null });
    if (told.wrong !== null) cardWrong(told.wrong);
  };

  /** The running phone's files `ids` were deleted: its listing says so a moment later. */
  const wentAway = (ids: readonly string[]) => {
    const now = get().phoneFiles[""];
    if (!now) return;
    const all = new Set(ids.map(listedId));
    const marks = (now.view?.files ?? []).filter((f) => all.has(f.id)).map(fileMark);
    patch("", { gone: new Set([...now.gone, ...marks]) });
  };

  /** A folder `name` made in `into` of the running phone over a link, the phone on meanwhile. */
  const makeOver = async (into: PhoneFolder, name: string) => {
    const work = core.makeFolder;
    if (!work || get().cardBusy) return;
    const where = folderPlace(into.held.card === true);
    set({ cardBusy: true, cardDoing: `Creating the folder ${name} ${where}…`, cardWrong: null });
    let wrong: string | null;
    try {
      wrong = (await work(into, name)).error ?? null;
    } catch (e) {
      wrong = errorText(e);
    }
    set({ cardBusy: false, cardDoing: null });
    if (wrong !== null) cardWrong(wrong);
    else set({ filesSaid: { text: `Created the folder ${name} ${where}`, left: false } });
  };

  /** A folder of the running phone deleted over a link with all there is in it, the phone on meanwhile. */
  const deleteOver = async (folder: PhoneFolder) => {
    const work = core.deleteFiles;
    const now = get().phoneFiles[""];
    if (!work || !now?.view) return;
    const { files: listed, folders } = allIn(now.view, now.drives, folder);
    // one that went a moment ago is in the listing until the phone's files are read again
    const files = listed.filter((f) => !now.gone.has(fileMark({ ...f, id: listedId(f.id) })));
    const busy = { what: "delete", ids: [], done: 0, of: files.length + folders.length, waiting: [] } as const;
    const done = await run("", busy, () => work(files, folders));
    if (done === null) return;
    const left = done.left_out ?? [];
    // ended early, or with something left in it, only the listing can say what is gone
    if (done.error !== undefined) get().say(done.error, true);
    else if (left.length === 0) {
      wentAway(files.map((f) => f.id));
      const from = folder.held.card === true ? "the memory card" : "the phone";
      set({ filesSaid: { text: `Deleted the folder ${folder.folder.at(-1) ?? ""} from ${from}`, left: false } });
    }
    if (left.length > 0) sayLeft(left, "deleted");
  };

  /** The files of a phone that does not run, where they are shown, read anew with the card it has now, or none. */
  const readAnew = (key: string) => {
    if (!watching.has(key)) return;
    core.closeFiles?.(key);
    core.openFiles?.(key);
  };

  /** The files of `ask` put on the card, a running phone switched off and on again for them. */
  const putOnCard = async ({ key, folder, files }: CardAsk) => {
    const add = core.cardAdd;
    if (!add) return;
    const n =
      files === undefined
        ? "the files"
        : files.length === 1
          ? (files[0]?.name ?? "1 file")
          : `${String(files.length)} files`;
    await changeCard(
      key,
      async () => {
        const put = await add(key, folder, files ?? []);
        // where the way to it on the phone is known, *Phone content* says it, and stays
        const s = get();
        const known = faceOf(s, key)?.card_menu !== undefined && put.length > 0;
        if (known) set({ cardPut: { key, put } });
        const shown = s.phone?.key === key ? contentShown(s) : s.filesOpen === key;
        if (known && shown) return null;
        const there = files === undefined ? "The files are" : files.length === 1 ? `${n} is` : `${n} are`;
        return `${there} on the memory card`;
      },
      `Putting ${n} on the memory card…`,
      `Phone off while ${n} ${files?.length === 1 ? "goes" : "go"} on its memory card. It starts again by itself.`,
    );
  };

  return {
    phoneFiles: {},
    filesOpen: null,
    exportOpen: null,
    instanceOpen: null,
    cardOpen: null,
    cardBusy: false,
    cardDoing: null,
    cardWrong: null,
    cardAsk: null,
    cardMissing: null,
    cardPut: null,
    filesSaid: null,
    filesLeft: [],

    saidSaved(text) {
      set({ filesSaid: { text, left: false } });
    },

    watchFiles(key) {
      const n = watching.get(key) ?? 0;
      watching.set(key, n + 1);
      if (n === 0) {
        if (!get().phoneFiles[key]) patch(key, {});
        core.openFiles?.(key);
      }
      let ended = false;
      return () => {
        if (ended) return;
        ended = true;
        const left = (watching.get(key) ?? 1) - 1;
        if (left > 0) {
          watching.set(key, left);
          return;
        }
        watching.delete(key);
        core.closeFiles?.(key);
        const now = get().phoneFiles[key];
        // where it stood is kept for the running phone, whose section comes back; a window opens at its start
        if (key === "" && now)
          patch(key, { view: null, drives: {}, saved: new Set(), prebuilt: true, sort: DEFAULT_SORT });
        else if (!now?.busy) drop(key);
      };
    },

    refreshFiles(key) {
      core.refreshFiles?.(key);
    },

    goFiles(key, place) {
      patch(key, { place });
    },

    async readDrives(key) {
      const read = core.fileBytes;
      if (!read) return;
      const wanted = (get().phoneFiles[key]?.view?.drives ?? []).map(async ({ drive, list: id }) => {
        const now = `${key} ${id}`;
        if (get().phoneFiles[key]?.drives[drive]?.id === id || reading.has(now)) return;
        reading.add(now);
        try {
          const bytes = await (await read(key, id)).arrayBuffer();
          const list = JSON.parse(new TextDecoder().decode(bytes)) as DriveList;
          const s = get().phoneFiles[key];
          const listed = s?.view?.drives?.find((d) => d.drive === drive);
          // another one is on its way, over the one the page has
          if (!s || !listed || (listed.list !== id && s.drives[drive] !== undefined)) return;
          patch(key, { drives: { ...s.drives, [drive]: { id, list } } });
        } catch {
          // the drive changed meanwhile: the next listing names its new list
        } finally {
          reading.delete(now);
        }
      });
      await Promise.all(wanted);
    },

    fileBytes(key, id) {
      return core.fileBytes ? core.fileBytes(key, id) : Promise.reject(new Error(NO_FILES));
    },

    async saveFiles(key, ids, personal) {
      if (ids.length === 0 && personal === undefined) return false;
      const save = core.saveFiles;
      if (!save) return false;
      const { view, drives } = get().phoneFiles[key] ?? NONE;
      const at = key === "" ? (get().phone?.key ?? "") : key;
      const asked = new Set(ids);
      const marks = [
        ...(view?.files ?? []),
        ...(view === null ? [] : filesOnDrives(view, drives)),
        ...(view?.messages ?? []).flatMap((m) => [m, ...partsOf(m)]),
      ].filter((f) => asked.has(f.id));
      const busy = { what: "save", ids, done: 0, of: ids.length, waiting: [] } as const;
      const done = await run(key, personal === undefined ? busy : { ...busy, personal: true }, () =>
        save(key, ids, personal),
      );
      if (done === null) return false;
      const missed = new Set(done.missed ?? []);
      const parts = (view?.messages ?? []).filter((m) => asked.has(m.id)).flatMap((m) => m.parts.map((p) => p.id));
      const off = done.cancelled === true;
      if (!off || done.files > 0) say(done, [], leftBy(at, off ? [] : [...ids, ...parts], missed));
      const now = get().phoneFiles[key];
      if (off) return false;
      if (!now) return true;
      const whole = marks.filter((f) => !missed.has(f.id));
      patch(key, { saved: new Set([...now.saved, ...whole.map(fileMark)]) });
      return true;
    },

    async exportFiles(key, what, lists = []) {
      const make = core.exportFiles;
      if (!make) return;
      patch(key, { exported: null, noRoom: null });
      const busy: FilesBusy = { what: "export", ids: [], done: 0, of: 0, waiting: [] };
      const none: FilesSaved = { key, name: "", cancelled: true, files: 0, bytes: 0 };
      let short: readonly string[] = [];
      const work: typeof make = async (...asked) => {
        try {
          return await make(...asked);
        } catch (e) {
          // its dialog says so, with what helps; closed meanwhile, the page says it
          if (!(e instanceof Error && e.name === "NoRoomError") || get().exportOpen !== key) throw e;
          patch(key, { noRoom: noRoomWords(what.drives === true) });
          return none;
        }
      };
      // where the dialog has them from: in the phone's files, also of one that shows its drives over a link
      const inFiles = keepsInFiles(get(), key);
      const done = await run(key, lists.length === 0 || inFiles ? busy : { ...busy, reads: lists }, async () => {
        if (inFiles) {
          const personal = keptData(get().phoneFiles[key]?.view ?? null, lists);
          short = exportShort(personal);
          return work(key, lists.length === 0 && personal.unread === undefined ? what : { ...what, personal });
        }
        if (lists.length === 0) return work(key, what);
        // read now, whatever was read before: an export is the phone as it is
        const read = await get().readPersonal(lists);
        // stopped, or not to be read: the lists' rows say so
        if (read === null) return none;
        patch(key, { busy });
        const unread = lists.filter((l) => isShort(get().personal[l]));
        const personal = unread.length === 0 ? read : { ...read, unread };
        short = exportShort(personal);
        return work(key, { ...what, personal });
      });
      if (done === null || done.cancelled === true) return;
      // its dialog says how it ended; closed meanwhile, the page does
      if (get().exportOpen === key) patch(key, { exported: { ...done, short } });
      else say(done, short);
    },

    cancelFiles(key) {
      const busy = get().phoneFiles[key]?.busy;
      if (busy?.reads !== undefined) get().stopPersonal();
      else if (busy?.what === "delete") core.stopDelete?.();
      else core.cancelFiles?.(key);
    },

    async deleteFiles(files, key = "") {
      // a stopped phone's, and those of one that takes files on its card alone: on its memory card, as a card reader
      // deletes them
      const running = get().phone?.key;
      const at = key === "" ? (running ?? "") : key;
      if (at !== running || addsByCard(get())) {
        const work = core.cardDelete;
        const listed = get().phoneFiles[key]?.view?.files ?? [];
        const card = files.flatMap((f) => filesOf(f, listed)).filter((f) => f.held?.card === true);
        if (!work || card.length === 0) return;
        const n = files.length === 1 ? (files[0]?.name ?? "1 file") : `${String(files.length)} files`;
        await changeCard(
          at,
          async () => {
            await work(at, card);
            return `Deleted ${n} from the memory card`;
          },
          `Deleting ${n} from the memory card…`,
          `Phone off while ${n} ${files.length === 1 ? "is" : "are"} deleted from its memory card. It starts again by itself.`,
        );
        return;
      }
      const work = core.deleteFiles;
      if (!work || files.length === 0) return;
      const busy = { what: "delete", ids: files.map((f) => f.id), done: 0, of: files.length, waiting: [] } as const;
      const done = await run("", busy, () => work(files.map((f) => f.app ?? f)));
      if (done === null) return;
      const left = done.left_out ?? [];
      // ended early, only the listing can say which are gone
      if (done.error !== undefined) get().say(done.error, true);
      else {
        const names = new Set(left.map((l) => l.name));
        wentAway(idsOf(files.filter((f) => !names.has(f.name ?? ""))));
      }
      if (left.length > 0) sayLeft(left, "deleted");
    },

    async makeFolder(into, name, key = "") {
      const at = key === "" ? (get().phone?.key ?? "") : key;
      if (isOver(foldersOver(get(), at), into)) {
        await makeOver(into, name);
        return;
      }
      const work = core.cardFolder;
      if (!work) return;
      await changeCard(
        at,
        async () => {
          await work(at, into, name);
          return `Created the folder ${name} on the memory card`;
        },
        `Creating the folder ${name} on the memory card…`,
        `Phone off while the folder ${name} is created on its memory card. It starts again by itself.`,
      );
    },

    async deleteFolder(folder, key = "") {
      const at = key === "" ? (get().phone?.key ?? "") : key;
      if (isOver(foldersOver(get(), at), folder)) {
        await deleteOver(folder);
        return;
      }
      const work = core.cardDelete;
      if (!work) return;
      const name = folder.folder.at(-1) ?? "";
      await changeCard(
        at,
        async () => {
          await work(at, [], [folder]);
          return `Deleted the folder ${name} from the memory card`;
        },
        `Deleting the folder ${name} from the memory card…`,
        `Phone off while the folder ${name} is deleted from its memory card. It starts again by itself.`,
      );
    },

    addFiles(folder, files) {
      if (addsByCard(get())) void get().addToCard("", folder?.held.card === true ? folder : null, files);
      else if (files === undefined) core.pick?.("content", folder ?? undefined);
      else get().installFiles(files, folder ?? undefined);
    },

    showPrebuilt(key, on) {
      patch(key, { prebuilt: on });
    },

    sortFiles(key, sort) {
      patch(key, { sort });
    },

    showFiles(key) {
      set({ filesOpen: key, ...(key === null ? { cardPut: null } : {}) });
    },

    showExport(key) {
      if (key !== null && get().phone) core.focusLost();
      const was = get().exportOpen;
      set({ exportOpen: key });
      if (key === null && was !== null && get().phoneFiles[was]) patch(was, { exported: null, noRoom: null });
    },

    showInstance(key) {
      if (key !== null && get().phone) core.focusLost();
      set({ instanceOpen: key });
    },

    showCard(key) {
      if (key !== null && get().phone) core.focusLost();
      set({ cardOpen: key, cardWrong: null });
    },

    async insertCard(key, card, replace) {
      if (get().cardBusy) return;
      // made while the phone runs on: a dialog given up, or files that do not fit, change nothing
      let made: MadeCard | null = null;
      if (card.from === "out") made = { from: "out" };
      else {
        set({ cardBusy: true, cardWrong: null });
        try {
          made = (await core.makeCard?.(card)) ?? null;
        } catch (e) {
          cardWrong(errorText(e));
        }
        set({ cardBusy: false });
      }
      if (made === null) return;
      const given = made;
      await changeCard(
        key,
        async () => {
          await core.insertCard?.(key, given, replace);
          readAnew(key);
          return "Memory card inserted";
        },
        "Putting the memory card in…",
        "Phone off while a memory card goes in. It starts again by itself.",
      );
    },

    async takeOutCard(key, replace) {
      await changeCard(
        key,
        async () => {
          await core.takeOutCard?.(key, replace);
          readAnew(key);
          return "Memory card taken out";
        },
        "Taking the memory card out…",
        "Phone off while its memory card is taken out. It starts again by itself.",
      );
    },

    async addToCard(key, folder, files, held = false) {
      const s = get();
      if (!core.cardAdd) return;
      if (s.cardBusy) {
        // one change at a time. In a toast: the phone's start clears a notice
        const one = files?.length === 1 ? files[0] : undefined;
        const n =
          files === undefined ? "No files were" : one ? `${one.name} was not` : `${files.length} files were not`;
        const more = `The memory card is being changed. Add ${one ? "it" : "them"} again once the phone runs.`;
        set({ filesSaid: { text: `${n} added`, more, left: true } });
        return;
      }
      const phone = key === "" ? (s.phone?.key ?? "") : key;
      if (folder === null && !cardIn(s, phone)) {
        if (s.phone) core.focusLost();
        set({ cardMissing: phone });
        return;
      }
      // the host's own dialog first, a running phone running on meanwhile; none where the host holds them already
      if (files === undefined && !held) {
        let picked = false;
        try {
          picked = (await core.pickCardFiles?.()) ?? false;
        } catch (e) {
          cardWrong(errorText(e));
        }
        if (!picked) return;
      }
      const ask: CardAsk = files === undefined ? { key: phone, folder } : { key: phone, folder, files };
      // the card is under the phone's battery: the person is asked before the running phone is switched off
      if (get().phone?.key === phone) set({ cardAsk: ask });
      else await putOnCard(ask);
    },

    async answerCardAsk(go) {
      const ask = get().cardAsk;
      set({ cardAsk: null });
      if (!go || ask === null) return;
      // what goes on, and then where the files are, is said there
      if (addsByCard(get()) && !contentShown(get())) get().setMenu(true, "files");
      await putOnCard(ask);
    },

    answerCardMissing(go) {
      const key = get().cardMissing;
      set({ cardMissing: null });
      if (go && key !== null) get().showCard(key);
    },

    closeCardPut() {
      set({ cardPut: null });
    },

    async saveCard(key) {
      if (get().cardBusy) return;
      set({ cardBusy: true, cardWrong: null });
      const name = cardOf(get(), key)?.name ?? "Phone";
      try {
        await core.saveCard?.(key, `${name.replace(/[^\p{L}\p{N} .-]+/gu, "-")} memory card.img`);
      } catch (e) {
        cardWrong(errorText(e));
      }
      set({ cardBusy: false });
    },

    forgetFiles() {
      if (get().exportOpen === "") set({ exportOpen: null });
      if (get().instanceOpen === "") set({ instanceOpen: null });
      set({ cardAsk: null, cardMissing: null, cardPut: null });
      if (get().phoneFiles[""]) drop("");
    },
  };
}

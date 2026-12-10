// SPDX-License-Identifier: MPL-2.0
// A phone's own files (*Phone content*, *Export all content…*): the store's own slice, spread into `store.ts`. The core
// reads them from the phone's memory while something shows them (`watchFiles`), and sends them again whenever they
// change; it names, writes and packs what is saved. In a browser what is saved comes as a download, which says so
// itself; a host that wrote it where its dialog said leaves the saying to the page (`filesSaid`). The page keeps no
// record of what was saved: a tick lasts as long as the listing is shown.

import type { StoreApi } from "zustand/vanilla";

import type { Core, FilesSaved, LeftOut, PhoneFolder } from "../core/types";
import { idsOf } from "../model/files/apps";
import { fileMark, folderAt, KINDS } from "../model/files/listing";
import { DEFAULT_SORT } from "../model/files/order";
import { partsOf } from "../model/files/personal";
import { exportShort } from "../model/files/words";
import { errorText } from "../shared/lib/text";
import type { AppState, FilesBusy, FilesSlice, PhoneFilesState } from "./state";
import { menuShown } from "./ui";

const NONE: PhoneFilesState = {
  view: null,
  busy: null,
  exported: null,
  saved: new Set(),
  gone: new Set(),
  place: KINDS,
  prebuilt: true,
  sort: DEFAULT_SORT,
};

const NO_FILES = "This host does not read a phone's files.";

/** The folder of the running phone's Gallery that Phone content shows, where files can be put into it: what is dropped on the
 *  page then goes there. */
export function folderShown(s: Pick<AppState, "menu" | "phoneFiles">): PhoneFolder | null {
  const now = s.phoneFiles[""];
  const place = now?.place;
  if (!menuShown(s.menu) || s.menu.section !== "files" || now?.view?.state !== "ready" || place?.at !== "folder")
    return null;
  return folderAt(now.view.folders ?? [], place);
}

export function filesSlice(core: Core, set: StoreApi<AppState>["setState"], get: () => AppState): FilesSlice {
  /** How many views show each phone's files. */
  const watching = new Map<string, number>();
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
    const gone = get().phoneFiles[view.key]?.gone ?? NONE.gone;
    const marks = new Set(view.files.map(fileMark));
    patch(view.key, { view, gone: gone.size === 0 ? gone : new Set([...gone].filter((m) => marks.has(m))) });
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
  const sayLeft = (left: readonly LeftOut[], done: string) => {
    const one = left.length === 1 ? left[0] : undefined;
    set({
      filesSaid: {
        text: one ? `${one.name} was not ${done}` : `${left.length} files were not ${done}`,
        more: one ? one.why : left.map((l) => `${l.name}: ${l.why}`).join("\n"),
        left: true,
      },
    });
  };
  /** What a save did, for the toast where the page has nothing else to say it. */
  const say = (done: FilesSaved, short: readonly string[] = []) => {
    const left = done.left_out ?? [];
    const n = `${done.files} ${done.files === 1 ? "file" : "files"}`;
    if (left.length > 0) {
      sayLeft(left, "saved");
    } else if (short.length > 0) {
      set({ filesSaid: { text: `Exported ${n}`, more: short.join("\n"), left: true } });
    } else if (done.path !== undefined) {
      set({ filesSaid: { text: `Saved ${done.files === 1 ? done.name : n}`, more: done.path, left: false } });
    }
  };

  return {
    phoneFiles: {},
    filesOpen: null,
    exportOpen: null,
    instanceOpen: null,
    filesSaid: null,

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
        if (key === "" && now) patch(key, { view: null, saved: new Set(), prebuilt: true, sort: DEFAULT_SORT });
        else if (!now?.busy) drop(key);
      };
    },

    refreshFiles(key) {
      core.refreshFiles?.(key);
    },

    goFiles(key, place) {
      patch(key, { place });
    },

    fileBytes(key, id) {
      return core.fileBytes ? core.fileBytes(key, id) : Promise.reject(new Error(NO_FILES));
    },

    async saveFiles(key, ids, personal) {
      if (ids.length === 0 && personal === undefined) return;
      const save = core.saveFiles;
      if (!save) return;
      const view = get().phoneFiles[key]?.view;
      const marks = [...(view?.files ?? []), ...(view?.messages ?? []).flatMap((m) => [m, ...partsOf(m)])].filter((f) =>
        ids.includes(f.id),
      );
      const busy = { what: "save", ids, done: 0, of: ids.length, waiting: [] } as const;
      const done = await run(key, personal === undefined ? busy : { ...busy, personal: true }, () =>
        save(key, ids, personal),
      );
      if (done === null) return;
      if (done.cancelled !== true || done.files > 0) say(done);
      const now = get().phoneFiles[key];
      if (done.cancelled === true || !now) return;
      const left = new Set((done.left_out ?? []).map((l) => l.name));
      const whole = marks.filter((f) => !("name" in f && left.has(f.name ?? "")));
      patch(key, { saved: new Set([...now.saved, ...whole.map(fileMark)]) });
    },

    async exportFiles(key, what, lists = []) {
      const work = core.exportFiles;
      if (!work) return;
      patch(key, { exported: null });
      const busy: FilesBusy = { what: "export", ids: [], done: 0, of: 0, waiting: [] };
      const none: FilesSaved = { key, name: "", cancelled: true, files: 0, bytes: 0 };
      let short: readonly string[] = [];
      const done = await run(key, lists.length === 0 ? busy : { ...busy, reads: lists }, async () => {
        if (lists.length === 0) return work(key, what);
        // read now, whatever was read before: an export is the phone as it is
        const personal = await get().readPersonal(lists);
        // stopped, or not to be read: the lists' rows say so
        if (personal === null) return none;
        patch(key, { busy });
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

    async deleteFiles(files) {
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
        const ids = new Set(idsOf(files.filter((f) => !names.has(f.name ?? ""))));
        const now = get().phoneFiles[""];
        const marks = (now?.view?.files ?? []).filter((f) => ids.has(f.id)).map(fileMark);
        if (now) patch("", { gone: new Set([...now.gone, ...marks]) });
      }
      if (left.length > 0) sayLeft(left, "deleted");
    },

    addFiles(folder, files) {
      if (files === undefined) core.pick?.("content", folder ?? undefined);
      else get().installFiles(files, folder ?? undefined);
    },

    showPrebuilt(key, on) {
      patch(key, { prebuilt: on });
    },

    sortFiles(key, sort) {
      patch(key, { sort });
    },

    showFiles(key) {
      set({ filesOpen: key });
    },

    showExport(key) {
      if (key !== null && get().phone) core.focusLost();
      const was = get().exportOpen;
      set({ exportOpen: key });
      if (key === null && was !== null && get().phoneFiles[was]) patch(was, { exported: null });
    },

    showInstance(key) {
      if (key !== null && get().phone) core.focusLost();
      set({ instanceOpen: key });
    },

    forgetFiles() {
      if (get().exportOpen === "") set({ exportOpen: null });
      if (get().instanceOpen === "") set({ instanceOpen: null });
      if (get().phoneFiles[""]) drop("");
    },
  };
}

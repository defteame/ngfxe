// SPDX-License-Identifier: MPL-2.0
// The operator's Sync service: the store's own slice, spread into `store.ts`. What the service keeps (`sync`'s `kept`,
// told whenever it may have changed) and how the phone's synchronisation goes, both the running phone's; files added
// (`sync_in`), and all of it saved in the page. One with the computer (`pcSync`) ends twice: the computer says that it is
// done, and the service, which it then gives back, what changed. A phone that needs a restart first (`restarting`) switches
// itself off: it is switched on here, and synchronised once it is at its start screen. One whose own Sync program is to do
// it (`air`) is sent that program's settings then. A phone that is off answers nobody: the computer stops at once.

import type { StoreApi } from "zustand/vanilla";

import type { Core, Download } from "../core/types";
import { SYNC_FILES_MAX, SYNC_INFRARED_AGAIN, SYNC_OFF } from "../model/messages/sync";
import { dataUrlOf } from "../shared/lib/dataUrl";
import { errorText } from "../shared/lib/text";
import { formatSize } from "@ngfxe/ui-kit/format";
import { blobOfDataUrl } from "./mms";
import type { AppState, SyncShown, SyncSlice } from "./state";

/** Before the service tells anything. */
export const NO_SYNC: SyncShown = {
  stage: "none",
  counts: [],
  kept: {
    contacts: [],
    calendar: { events: [], todos: [], notes: [] },
    files: [],
    unsure: [],
    refused: [],
    deletions: [],
    short: false,
  },
  at: null,
  pc: { stage: "none" },
};

/** How long a phone switched on again has to come to its start screen, in its own time. */
export const START_SCREEN_MS = 30_000;

export function syncSlice(
  core: Core,
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
  save: (d: Download) => void,
): SyncSlice {
  /** The restart under way: whether the phone went off, and since when it is on again, by its own clock. */
  let restart: { off: boolean; on: number | null } | null = null;
  /** The computer was stopped because the phone is off. */
  let off = false;
  const sendSettings = () => {
    get().phoneCommand({ cmd: "settings", what: "sync" });
  };
  core.on("sync", (e) => {
    if (!get().phone) return;
    const was = get().sync;
    // what one with the computer changed
    const pcs = was.pc.stage === "done" && was.at === null && e.stage !== "running";
    // its end's time only where this page saw it end: a loaded snapshot tells an end of long ago
    const ended = pcs || (was.stage === "running" && e.stage !== "running");
    const same = e.stage === was.stage && e.stage !== "running";
    // one with the computer broke off, and what it left comes back: its reason stays, the service knows none
    const left = was.pc.stage === "failed" && was.stage !== "running" && e.stage === "ended";
    set({
      sync: {
        stage: e.stage,
        counts: e.counts,
        kept: e.kept ?? was.kept,
        at: ended ? Date.now() : same ? was.at : null,
        pc: pcs || same || left ? was.pc : NO_SYNC.pc,
      },
    });
  });
  core.on("pcSync", (told) => {
    if (!get().phone) return;
    const was = get().sync;
    const pc = off && told.stage === "failed" ? { ...told, why: SYNC_OFF } : told;
    if (pc.stage !== "waiting" && pc.stage !== "running") off = false;
    restart = pc.stage === "restarting" ? { off: false, on: null } : null;
    set({ sync: { ...was, pc, at: pc.stage === "done" ? null : was.at } });
    if (pc.stage === "ready") sendSettings();
  });
  core.on("status", (status) => {
    const { stage, air, why, over } = get().sync.pc;
    if (!status.powered && !off && (stage === "waiting" || stage === "running")) {
      off = true;
      core.stopSynchronise?.();
    }
    // whatever the computer said ended it: a phone that goes off drops its cable first
    if (!status.powered && stage === "failed" && why !== SYNC_OFF)
      set({ sync: { ...get().sync, pc: { stage, why: SYNC_OFF } } });
    if (restart === null || stage !== "restarting") return;
    if (!status.powered) {
      if (!restart.off) get().phoneCommand({ cmd: "power" });
      restart.off = true;
      return;
    }
    if (!restart.off) return;
    restart.on ??= status.guest_ms;
    if (status.guest_ms - restart.on < START_SCREEN_MS) return;
    restart = null;
    if (air === true) {
      set({ sync: { ...get().sync, pc: { stage: "ready", air } } });
      sendSettings();
    }
    // its infrared is off after a start, and only its person turns it on
    else if ((over ?? get().phone?.face.sync_way?.via) === "infrared")
      set({ sync: { ...get().sync, pc: { stage: "failed", why: SYNC_INFRARED_AGAIN } } });
    else core.synchronise?.(over === undefined ? undefined : { over });
  });
  return {
    sync: NO_SYNC,

    async addToSync(files) {
      const size = files.reduce((n, f) => n + f.size, 0);
      if (size > SYNC_FILES_MAX) {
        get().say(
          files.length === 1
            ? `${files[0]?.name ?? "The file"} is larger than ${formatSize(SYNC_FILES_MAX)}`
            : `The files are larger than ${formatSize(SYNC_FILES_MAX)} together`,
          true,
        );
        return;
      }
      const phone = get().phone?.key;
      try {
        const read = await Promise.all(files.map(async (f) => ({ name: f.name, data_url: await dataUrlOf(f) })));
        // the phone they were chosen for, still running
        if (read.length > 0 && phone !== undefined && get().phone?.key === phone)
          get().phoneCommand({ cmd: "sync_in", files: read });
      } catch (e) {
        get().say(errorText(e), true);
      }
    },

    synchronise(how) {
      core.synchronise?.(how);
    },

    stopSynchronise() {
      core.stopSynchronise?.();
    },

    sendUnsure() {
      get().phoneCommand({ cmd: "sync_in", files: [], again: true });
    },

    saveSync() {
      for (const f of get().sync.kept.files) {
        const blob = blobOfDataUrl(f.data_url);
        if (blob !== null) save({ name: f.name, blob });
      }
    },

    forgetSync() {
      if (get().sync !== NO_SYNC) set({ sync: NO_SYNC });
    },
  };
}

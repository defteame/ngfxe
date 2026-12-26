// SPDX-License-Identifier: MPL-2.0
// The operator's Sync service: the store's own slice, spread into `store.ts`. What the service keeps (`sync`'s `kept`,
// told whenever it may have changed) and how the phone's synchronisation goes, both the running phone's; files added
// (`sync_in`), and all of it saved in the page.

import type { StoreApi } from "zustand/vanilla";

import type { Core, Download } from "../core/types";
import { SYNC_FILES_MAX } from "../model/messages/sync";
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
    short: false,
  },
  at: null,
};

export function syncSlice(
  core: Core,
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
  save: (d: Download) => void,
): SyncSlice {
  core.on("sync", (e) => {
    if (!get().phone) return;
    const was = get().sync;
    // its end's time only where this page saw it end: a loaded snapshot tells an end of long ago
    const ended = was.stage === "running" && e.stage !== "running";
    set({
      sync: {
        stage: e.stage,
        counts: e.counts,
        kept: e.kept ?? was.kept,
        at: ended ? Date.now() : e.stage === was.stage ? was.at : null,
      },
    });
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

// SPDX-License-Identifier: MPL-2.0
// The running phone's contacts, messages, calendar and calls: the store's own slice, spread into `store.ts`. The core
// reads them over the phone's cable when the person opens one or exports it, never by itself, and keeps none of it: the
// only copy is here, and goes as the phone stops, restarts or goes back in time (its own clock says so).

import type { StoreApi } from "zustand/vanilla";

import type { Core, PersonalList } from "../core/types";
import { errorText } from "../shared/lib/text";
import type { AppState, ListRead, PersonalSlice } from "./state";

const UNREAD: ListRead = { row: null, found: null, at: null, pace: [] };
const NONE: PersonalSlice["personal"] = { contacts: UNREAD, messages: UNREAD, calendar: UNREAD, calls: UNREAD };

/** How long a read's pace is kept for its estimate, ms. */
const PACE_MS = 12_000;

export function personalSlice(core: Core, set: StoreApi<AppState>["setState"], get: () => AppState): PersonalSlice {
  /** The phone's own time when it was last told, ms. */
  let clock = 0;
  const patch = (list: PersonalList, p: Partial<ListRead>) => {
    const all = get().personal;
    set({ personal: { ...all, [list]: { ...all[list], ...p } } });
  };
  core.on("personal", ({ rows }) => {
    const now = Date.now();
    for (const row of rows) {
      const was = get().personal[row.list];
      const pace =
        row.state !== "reading"
          ? []
          : was.row?.state === "reading" && was.row.done === row.done && was.pace.length > 0
            ? was.pace
            : [...was.pace.filter((p) => now - p.at < PACE_MS), { at: now, done: row.done }];
      patch(row.list, { row, pace });
    }
  });
  core.on("personalFound", (found) => {
    patch(found.list, { found, at: Date.now() });
  });
  core.on("status", (s) => {
    if (s.guest_ms < clock) get().forgetPersonal();
    clock = s.guest_ms;
  });

  return {
    personal: NONE,

    async readPersonal(lists) {
      const read = core.readPersonal;
      if (!read) return null;
      for (const list of lists) patch(list, { row: { list, state: "waiting", done: 0, total: 0 }, pace: [] });
      try {
        return await read(lists);
      } catch (e) {
        // its rows say why, or that it was stopped; not where the phone or the core ended under it
        for (const list of lists) {
          const row = get().personal[list].row;
          if (row?.state === "waiting" || row?.state === "reading")
            patch(list, { row: { ...row, state: "failed", why: errorText(e) }, pace: [] });
        }
        return null;
      }
    },

    stopPersonal() {
      core.stopPersonal?.();
    },

    forgetPersonal() {
      clock = 0;
      if (get().personal !== NONE) set({ personal: NONE });
    },
  };
}

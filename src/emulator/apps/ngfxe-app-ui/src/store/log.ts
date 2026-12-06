// SPDX-License-Identifier: MPL-2.0
// The running phone's log as the Logs section reads it: the store's own slice, spread into `store.ts`. Every line the
// session prints goes into the book as it comes (`../model/log/book.ts`: each line once with its count, a developer's
// marked), a count rather than a render, and the book tells its view once a frame; a new session starts a new book.
// *Developer lines* is kept per browser, off unless chosen. Copy and Save take every line the page keeps as it came,
// developer's lines too and none collapsed: a bug report's whole log.

import type { StoreApi } from "zustand/vanilla";

import { LogBook } from "../model/log/book";
import type { AppState, Deps, LogSlice } from "./state";

/** Where *Developer lines* is kept (`on`; anything else: off). */
export const DEV_DETAILS_KEY = "ngfxe.log.developer";

/** `ms` of the page's clock as a file name's stamp, `YYYYMMDD-HHMMSS` in local time. */
export function stampOf(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
}

export function logSlice(
  set: StoreApi<AppState>["setState"],
  get: () => AppState,
  deps: Pick<Deps, "prefs" | "save" | "now">,
): LogSlice {
  return {
    logBook: new LogBook(),
    devDetails: deps.prefs.get(DEV_DETAILS_KEY) === "on",

    setDevDetails(on) {
      deps.prefs.set(DEV_DETAILS_KEY, on ? "on" : "off");
      set({ devDetails: on });
    },

    logText() {
      const book = get().logBook;
      const lines = book.rawLines();
      const lost = book.rawLost();
      const head =
        lost > 0
          ? [
              `(${lost.toLocaleString("en-US")} earlier lines dropped; the full log is session.log in the exported phone folder)`,
            ]
          : [];
      return [...head, ...lines].join("\n") + (lines.length > 0 ? "\n" : "");
    },

    saveLog() {
      const name = `${get().phone?.key ?? "phone"}-log-${stampOf(deps.now())}.txt`;
      deps.save({ name, blob: new Blob([get().logText()], { type: "text/plain;charset=utf-8" }) });
    },
  };
}

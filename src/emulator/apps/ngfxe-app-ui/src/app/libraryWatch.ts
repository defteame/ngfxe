// SPDX-License-Identifier: MPL-2.0
// The list of phones kept current with no Refresh (`../store/state.ts`'s `LibraryWatch`): the store reads it again when
// it may have changed outside this tab, and says when this tab changed it.
//
// - The page back in view (`visibilitychange` to visible) or its window focused again: another tab, another app, or a
//   person in the desktop app's data folder may have changed it meanwhile.
// - Another tab of the origin changed it (an import, a delete, a rename, a save): each tab tells the others on one
//   `BroadcastChannel`. A hidden tab waits until it is shown again.
//
// Each way is told at most once every `READ_GAP_MS`; one asked sooner is told when that time is up, so the last change
// is never missed.

import type { LibraryWatch } from "../store/state";

/** The channel the origin's tabs tell each other on. */
export const LIBRARY_CHANNEL = "ngfxe.library";

/** The least time between two reads asked, milliseconds (a tab's return fires both `focus` and `visibilitychange`). */
export const READ_GAP_MS = 2000;

/** The part of a window the watch uses (a test's stand-in, or the page's own). */
export interface WatchHost {
  document: Pick<Document, "visibilityState" | "addEventListener" | "removeEventListener">;
  addEventListener(type: "focus", f: () => void): void;
  removeEventListener(type: "focus", f: () => void): void;
  BroadcastChannel?: typeof BroadcastChannel;
  setTimeout(f: () => void, ms: number): number;
  clearTimeout(id: number): void;
}

/** The page's watch over `host` (the page's window); `now`, the clock. */
export function libraryWatch(host: WatchHost, now: () => number = Date.now): LibraryWatch & { dispose(): void } {
  const told = new Set<() => void>();
  let last = -Infinity;
  let waiting: number | null = null;
  const tell = () => {
    waiting = null;
    last = now();
    for (const f of told) f();
  };
  /** A read asked: now, else once the gap since the last is up. */
  const ask = () => {
    if (host.document.visibilityState !== "visible" || waiting !== null) return;
    const left = last + READ_GAP_MS - now();
    if (left <= 0) tell();
    else waiting = host.setTimeout(tell, left);
  };
  const shown = () => {
    if (host.document.visibilityState === "visible") ask();
  };
  host.document.addEventListener("visibilitychange", shown);
  host.addEventListener("focus", ask);
  const channel = typeof host.BroadcastChannel === "function" ? new host.BroadcastChannel(LIBRARY_CHANNEL) : null;
  if (channel !== null) channel.onmessage = ask;
  return {
    changed() {
      channel?.postMessage("changed");
    },
    onOutside(f) {
      told.add(f);
      return () => {
        told.delete(f);
      };
    },
    dispose() {
      host.document.removeEventListener("visibilitychange", shown);
      host.removeEventListener("focus", ask);
      if (waiting !== null) host.clearTimeout(waiting);
      channel?.close();
      told.clear();
    },
  };
}

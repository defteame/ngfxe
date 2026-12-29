// SPDX-License-Identifier: MPL-2.0
// What the phone's own list of programs says of a program the install queue sent: the PC can't see the phone's questions, so
// the queue learns here that a program was installed, or that nobody has pressed a key for a minute and it still isn't in
// the list. The phone's files are open meanwhile, as *Phone content* has them, and closed once nothing is waited for. Of a
// phone whose list can't be read nothing is said.

import type { StoreApi } from "zustand/vanilla";

import type { Core, ItemView } from "../core/types";
import { arrived, programs } from "../model/content/listed";
import { isApp } from "../model/content/says";
import type { AppState } from "./state";

/** How long nobody presses a key of the running phone before a program that isn't in its list is said to be missing, ms. */
export const LATE_MS = 60_000;
/** How often that is looked at, ms. */
const LOOK_MS = 5_000;

/** The programs the phone's list settles (their route says so), from the time they are given to the queue until the phone
 *  has them or they didn't go: while the phone installs one it writes, and its list can't be read, so what it had is read
 *  before the first is sent. */
const open = (i: ItemView): boolean =>
  isApp(i) &&
  i.routes[i.route ?? 0]?.listed === true &&
  !["installed", "refused", "cancelled", "cancelling"].includes(i.stage.stage);
/** One that is late is looked for while the queue is shown. */
const wanted = (i: ItemView, shown: boolean): boolean => i.stage.stage !== "sent" || !i.stage.late || shown;
/** Those the phone has whole: its person has the next step. */
const there = (i: ItemView): boolean => i.stage.stage === "sent" || i.stage.stage === "waiting_phone";

/** Watches the running phone's list for what the queue sends; `tell` says what it found, by the item's number. */
export function watchListed(
  core: Core,
  store: Pick<StoreApi<AppState>, "subscribe" | "getState">,
  tell: (item: number, there: boolean) => void,
): void {
  /** Closes the phone's files again; null while they aren't open for this. */
  let close: (() => void) | null = null;
  /** The programs the phone had before the queue sent one: their marks. */
  let before: Set<string> | null = null;
  /** The time since a key was pressed, ms of a running phone. */
  let quiet = 0;
  let clock: ReturnType<typeof setInterval> | undefined;

  const end = () => {
    clearInterval(clock);
    clock = undefined;
    const was = close;
    close = null;
    was?.();
  };
  const look = () => {
    const { content, phone, phoneFiles } = store.getState();
    const all = phone === null ? [] : (content.view?.items ?? []).filter(open);
    if (all.length === 0) before = null;
    const items = all.filter((i) => wanted(i, content.open));
    if (items.length === 0) {
      if (close) end();
      return;
    }
    if (!close) {
      if (!core.openFiles) return;
      quiet = 0;
      // set first: the store changes as the files open
      close = () => undefined;
      close = store.getState().watchFiles("");
      clock = setInterval(tick, LOOK_MS);
    }
    const files = phoneFiles[""];
    const now = programs(files?.view ?? null, files?.drives ?? {});
    if (now === null) {
      if (files?.view?.state === "ready") void store.getState().readDrives("");
      return;
    }
    const sent = items.filter(there);
    // before the first is there, whatever the list has is the phone's own
    if (before === null || sent.length === 0) {
      before = new Set(now.map((p) => p.mark));
      return;
    }
    for (const { item, mark } of arrived(sent, before, now)) {
      before.add(mark);
      tell(item, true);
    }
  };
  const tick = () => {
    const { content, phone } = store.getState();
    // a list nobody has read misses nothing
    if (phone?.state !== "running" || before === null) return;
    quiet += LOOK_MS;
    if (quiet < LATE_MS) return;
    for (const i of content.view?.items ?? [])
      if (open(i) && i.stage.stage === "sent" && !i.stage.late) tell(i.id, false);
  };
  core.on("status", (s) => {
    if (s.keys_down.length > 0) quiet = 0;
  });
  store.subscribe((s, was) => {
    const same = s.content === was.content && s.phoneFiles === was.phoneFiles && s.phone?.key === was.phone?.key;
    if (same) return;
    // another one was sent: its person has a minute of their own
    const n = (x: AppState) => (x.content.view?.items ?? []).filter((i) => open(i) && there(i)).length;
    if (n(s) > n(was)) quiet = 0;
    look();
  });
}

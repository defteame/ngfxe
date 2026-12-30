// SPDX-License-Identifier: MPL-2.0
// Home's words: when a phone last started, a snapshot's time and name, a flash image's size and source.

import { host } from "../../core/env";
import type { ImageRefusal, ImageSource, SnapshotInfo } from "../../core/types";
import { BEFORE_FAILURE } from "../status/failureWords";

/** Where the person's things are: *this computer* where the host keeps them in its own files (the desktop app), *this
 *  device* in the Android app, else *this browser*; never "this machine", which names the emulated machine. */
export interface Where {
  here: string;
  onHere: string;
}

/** The words for where things are (`files`: the host keeps them in its own files, `host_files`; `android`: the page is
 *  the Android app's). */
export function where(files: boolean, android: boolean = host() === "android"): Where {
  if (android) return { here: "this device", onHere: "on this device" };
  return files
    ? { here: "this computer", onHere: "on this computer" }
    : { here: "this browser", onHere: "in this browser" };
}

/** The machine the page runs on, where its speed or its folders are meant: this computer, or this device in the Android
 *  app. */
export const thisMachine = (android: boolean = host() === "android"): string =>
  android ? "this device" : "this computer";

/** Whether files can be dropped on the page: Android's web view takes none, so the Android app's page speaks of choosing
 *  them alone. */
export const filesDrop = (android: boolean = host() === "android"): boolean => !android;

/** How files come to the running phone, after what it takes (none said by a phone that takes them all the same way). */
export function filesCome(takes: string | undefined, android: boolean = host() === "android"): string {
  if (!filesDrop(android)) return `${takes === undefined ? "" : `${takes}. `}Choose files here.`;
  return `${takes === undefined ? "Drop files" : `${takes}. Drop them`} on the page or choose them here.`;
}

/** A time's day in this computer's time zone: its date, and a day count for differences. */
function localDay(unix: number): { date: string; n: number } {
  const t = new Date(unix * 1000);
  const [y, m, d] = [t.getFullYear(), t.getMonth(), t.getDate()];
  return {
    date: `${String(y).padStart(4, "0")}-${String(m + 1).padStart(2, "0")}-${String(d).padStart(2, "0")}`,
    n: Math.round(Date.UTC(y, m, d) / 86_400_000),
  };
}

/** When something happened, by this computer's calendar: *today*, *yesterday*, *3 days ago*, a date beyond a week;
 *  *never* for 0. */
export function ago(unix: number, now: number = Date.now() / 1000): string {
  if (unix <= 0) return "never";
  const then = localDay(unix);
  const d = localDay(now).n - then.n;
  if (d <= 0) return "today";
  if (d === 1) return "yesterday";
  if (d < 7) return `${d} days ago`;
  return then.date;
}

/** A moment: `2026-09-30 14:13 UTC` (snapshot names are stamped in UTC). */
export function moment(unix: number): string {
  if (unix <= 0) return "an unknown time";
  return `${new Date(unix * 1000).toISOString().slice(0, 16).replace("T", " ")} UTC`;
}

/** A snapshot's name: its own, else its time. */
export function snapshotName(s: Pick<SnapshotInfo, "name" | "taken" | "rewind">): string {
  if (s.rewind) return BEFORE_FAILURE;
  return s.name !== "" ? s.name : `Snapshot of ${moment(s.taken)}`;
}

/** What tells a capture from before a failure from the others: when the phone failed, which an earlier version did not
 *  say. */
export const failedAt = (s: SnapshotInfo): string =>
  s.taken > 0 ? `Failed ${moment(s.taken)}` : "From an earlier version";

/** Where a flash image came from: the registry, a build from firmware files, or imported (a file); none for a die read
 *  where it lies (the factory's own, or a folder the person gave the app), which was never imported. */
export function sourceWords(source: ImageSource): string | null {
  switch (source) {
    case "ready_made":
      return "Registry";
    case "built":
      return "Built from firmware";
    case "file":
      return "Imported";
    case "cache":
      return null;
  }
}

/** Why no phone can run an image: its refusal's kind in the page's words, else the core's `why`. */
export function refusalWords(why: string, refusal: ImageRefusal | null | undefined): string {
  switch (refusal) {
    case "not_an_image":
      return "Not a flash image";
    case "no_identity":
      return "Not a flash image ngfxe runs";
    case "unreadable":
      return "Unreadable";
    default:
      return `No phone can run it: ${why}`;
  }
}

/** "1 snapshot", "3 snapshots". */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

// SPDX-License-Identifier: MPL-2.0
// What the page says while the browser's database answers nothing the core asks (the core's `storageSilent`). It goes by
// itself if an answer comes after all.
//
// Closing the tab is what helps (`[C]` WebKitGTK 2.52.6): what an earlier page of the tab left open in the database ends
// with the tab's own process, not with a reload; a new tab opened beside it waits too, until that tab is closed.

/** Where what waits may stand for good: at the page's start, on Home, over a phone that is starting. */
export const STORAGE_SILENT = "The browser's storage doesn't answer. Close this tab, then open ngfxe in a new one.";

/** Of a phone that runs: its state goes nowhere meanwhile. */
export const STORAGE_UNSAVED =
  "The browser's storage doesn't answer, so this phone isn't being saved. Close this tab, then open ngfxe in a new one.";

/** Why the status `status`'s phone isn't kept: its keep did not open, or its writes are refused one after another; empty
 *  while it is, and from a core older than the field. */
export const notKept = (status: { not_kept?: string }): string => status.not_kept ?? "";

/** A running phone that isn't being saved. */
export interface Unsaved {
  /** Why, as a line has it in brackets. */
  why: string;
  /** Its browser deleted its files: a snapshot doesn't bring it back, since what it goes with is gone too; *Export phone
   *  instance…* keeps what the running phone still holds. */
  gone: boolean;
}

/** Why, where there is no room: the core's words (`ngfxe-host`'s `NO_ROOM`), of a computer's disk and of a device. Not a
 *  browser's: a snapshot leaves its storage as a download. */
const NO_ROOM: readonly string[] = ["the disk is full", "there is no room left on this device"];

/** Whether a snapshot would find no room either. */
export const noRoom = (u: Unsaved): boolean => !u.gone && NO_ROOM.includes(u.why);

/** Whether a running phone isn't being saved now: by what its status says, or the storage's silence (`silent`); null
 *  while it is saved. */
export function unsavedOf(status: { not_kept?: string; files_gone?: boolean }, silent: boolean): Unsaved | null {
  const why = notKept(status) || (silent ? "the browser's storage doesn't answer" : "");
  return why === "" ? null : { why, gone: status.files_gone === true };
}

/** How the words of a running phone whose files its browser deleted begin, the core's notice of it too. */
export const FILES_DELETED = "The browser deleted this phone's files.";

/** What is said of it where it runs. */
export const unsavedWords = (u: Unsaved): string =>
  u.gone
    ? `${FILES_DELETED} Export the phone now to keep it, without its snapshots, screenshots and captured sounds.`
    : `This phone isn't being saved (${u.why}).`;

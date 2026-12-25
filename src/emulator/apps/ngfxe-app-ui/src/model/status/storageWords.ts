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

// SPDX-License-Identifier: MPL-2.0
// What the page does when it is left (`pagehide`) and when it comes back (`pageshow`). Left, its core is ended (the
// worker terminated, so the phone's files are let go at once and nothing runs while the page is away), with the page's
// sound context and pickers; nothing is asked of the core then. A page brought back from the back-forward cache
// (`pageshow`, `persisted`) loads again, with a new core.
//
// The core ends even when the page may come back: a page in the back-forward cache keeps its workers, frozen, and
// Chrome crashes the tab's renderer when such a page's core writes a phone's file at that moment (a sync access
// handle's `truncate`, which asks the browser for room) and the page is then put out of the cache because another page
// asks for the same file. The next page in that tab (the app opened again, as Try it opens it) is lost with it. [C]
// Chrome 153 and 155 (Windows), a null pointer read in
// `FileSystemAccessFileModificationHostProxy::RequestCapacityChange`, reached from
// `FileSystemSyncAccessHandle::truncate` on the left page's worker; a minimal page reproduces it without ngfxe (a
// worker holding a file's access handle, a message from `pagehide` it takes a moment to answer with a `truncate`, the
// same tab sent to a page whose worker asks for the file), and neither crashes with the cache off, without that
// message, or when the left page's worker is ended at `pagehide`.
//
// A phone's state needs no goodbye: its memory is whole from its first moment and written in place every few seconds,
// at a pause and when the page is hidden (`keyListeners.ts`). A page closed or left keeps what was last written, like a
// phone whose battery is taken out.

/** Installs the page's leaving on `win`: `end` runs at every `pagehide`, and a page brought back from the back-forward
 *  cache loads again. Returns the listeners' removal. */
export function installLeave(win: Window, end: () => void): () => void {
  let ended = false;
  const hide = () => {
    if (ended) return;
    ended = true;
    end();
  };
  const show = (e: PageTransitionEvent) => {
    if (e.persisted) win.location.reload();
  };
  win.addEventListener("pagehide", hide);
  win.addEventListener("pageshow", show);
  return () => {
    win.removeEventListener("pagehide", hide);
    win.removeEventListener("pageshow", show);
  };
}

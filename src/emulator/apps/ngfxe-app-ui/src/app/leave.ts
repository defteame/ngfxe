// SPDX-License-Identifier: MPL-2.0
// What the page does when it is left (`pagehide`) and when it comes back (`pageshow`). Left, its core is ended (the
// worker terminated, so the phone's files are let go at once and nothing runs while the page is away), with the page's
// sound context and pickers; nothing is asked of the core then. A page brought back from the back-forward cache
// (`pageshow`, `persisted`) loads again, with a new core.
//
// A page that may come back shows the start (`./Starting.tsx`) from the moment it is left, its app taken down. Until the
// answer to its new load comes, which a slow network can take seconds for, the page it was stays on the screen, and the
// app would take the end of its core for a failure ("The emulator failed", over a phone that takes no key) and ask
// whether to leave the phone it thinks is running.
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

import { createElement } from "react";
import { flushSync } from "react-dom";
import type { Root } from "react-dom/client";

import { Starting } from "./Starting";

/** Shows the start in the app's place on `root`, at once. */
export function showStart(root: Pick<Root, "render">): void {
  flushSync(() => {
    root.render(createElement(Starting));
  });
}

/** Installs the page's leaving on `win`: `end` runs at the first `pagehide`, then, on a page the browser keeps for Back,
 *  `starting` puts the start in the app's place; a page brought back from the back-forward cache loads again. Returns
 *  the listeners' removal. */
export function installLeave(win: Window, end: () => void, starting: () => void): () => void {
  let ended = false;
  const hide = (e: PageTransitionEvent) => {
    if (ended) return;
    ended = true;
    end();
    if (e.persisted) starting();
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

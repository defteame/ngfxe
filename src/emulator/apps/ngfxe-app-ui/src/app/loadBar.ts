// SPDX-License-Identifier: MPL-2.0
// WebKit's loading bar (Safari and every iOS browser), ended for a page that is all there. WebKit shows a load as going
// on, at a tenth, while the browser itself has asked for one that has not begun (`PageLoadState::isLoading` and
// `estimatedProgress`, over its `pendingAPIRequest`). This site's isolation headers (COOP and COEP, which the core's
// threads need) make it move a load to another process at the answer; for a load that goes to an entry of the tab's
// history (Back, Forward, a tab the browser put away and opens again) it notes the request a second time there
// (`WebPageProxy::continueNavigationInNewProcess`), and the new process does not tell of a start it takes for told
// (`WebLocalFrameLoaderClient::dispatchDidStartProvisionalLoad`), so the note stands for good over a page that runs.
// [C] WebKit's sources, December 2026; WebKitGTK 2.52.6; the WebKit of macOS 27.3.
//
// A navigation within the document takes the note away (`WebPageProxy::didSameDocumentNavigationForFrameViaJS`): the
// page's own entry put in its own place, the same address and state. It adds no entry, and Back and Forward go where
// they went.

/** Puts the page's own entry of the tab's history in its own place, once, as the page starts. */
export function endStuckLoad(win: Pick<Window, "history" | "location">): void {
  try {
    win.history.replaceState(win.history.state, "", win.location.href);
  } catch {
    // a page that may not touch its history (a sandboxed frame): the bar is the browser's
  }
}

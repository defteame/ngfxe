// SPDX-License-Identifier: MPL-2.0
// A file handed to the browser as a download, or to the Android app's shell, whose web view has none.

import { host, shellSaves } from "./transport.ts";

/** How long a download's object URL is kept, ms: the browser holds its own reference once the download starts. */
const URL_KEPT_MS = 60_000;

/** Saves `blob` as a download named `name`, through a hidden link on the page; in the Android app where the person says.
 *  Does nothing where the page cannot make object URLs. */
export function saveDownload(name: string, blob: Blob, doc: Document = document): void {
  if (host() === "android") {
    void shellSaves(name, blob);
    return;
  }
  if (typeof URL.createObjectURL !== "function") return;
  const url = URL.createObjectURL(blob);
  const a = doc.createElement("a");
  a.href = url;
  a.download = name;
  a.hidden = true;
  doc.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => {
    URL.revokeObjectURL(url);
  }, URL_KEPT_MS);
}

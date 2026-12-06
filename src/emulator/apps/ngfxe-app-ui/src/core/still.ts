// SPDX-License-Identifier: MPL-2.0
// The page held still for screenshots (`?core=demo&still=1`: the shot matrix's, `test/matrix.mjs`): the demo core's
// machine and downloads hold (`./mock.ts`: its clock, meters, lights and screen the same every time), the page draws no
// caret and no motion (`data-still` on the root), and it marks when its fonts have loaded (`data-fonts-ready` on the
// root, taken off while a face loads).

/** Whether the query asks for the still page (`still=1`). */
export function stillAsked(search: string): boolean {
  return new URLSearchParams(search).get("still") === "1";
}

/** What `holdStill` reads of the page's fonts (`document.fonts`). */
export interface Fonts extends EventTarget {
  readonly status: string;
  readonly ready: Promise<unknown>;
}

/** Marks `root` held still: `data-still`, and `data-fonts-ready` while no face is loading. */
export function holdStill(root: HTMLElement, fonts: Fonts): void {
  root.dataset.still = "";
  const loaded = () => {
    if (fonts.status === "loaded") root.dataset.fontsReady = "";
  };
  fonts.addEventListener("loading", () => {
    delete root.dataset.fontsReady;
  });
  fonts.addEventListener("loadingdone", loaded);
  fonts.addEventListener("loadingerror", loaded);
  void fonts.ready.then(loaded);
}

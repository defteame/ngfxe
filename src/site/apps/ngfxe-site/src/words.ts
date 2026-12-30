// SPDX-License-Identifier: MPL-2.0
// Every word the landing page shows. Plain text: the page escapes it. Nokia is named only to say what the phones are,
// beside the not-affiliated note. Links are not here: the app's address comes from the environment (`targets.ts`), the
// downloads' from the releases (`release.ts`).

import { AUTHOR, DCT3_AUTHOR } from "@ngfxe/brand/project";

export const WORDS = {
  /** The browser tab's title and the search result's heading. */
  title: "ngfxe: Nokia emulator for DCT-4 and Symbian phones",
  /** The search result's line under it. */
  description:
    "Runs the original firmware of the Nokia 6600, 7610, 6230, 6220 and more in your browser. Low-level emulation of the ARM CPU and C55x DSP, with a GSM network.", // not-a-model-name: the phones a search is for
  /** What a shared link's picture shows, for a reader that cannot see it. */
  preview: "The outline of a phone with the name ngfxe on its screen",
  /** The name, which the wordmark draws. */
  name: "ngfxe",
  /** The page's heading, the project's description elsewhere without its "open-source" (the source and the licence say
   *  it here), and the two lines after it. */
  lede: "An emulator of Nokia DCT-4 (and beyond) phones, Symbian included.",
  /** The words in it kept together on a line. */
  generation: "DCT-4 (and beyond)",
  about:
    "Runs each phone's own firmware in your browser or on your desktop, with calls, messages and the internet over an emulated network.",
  depth: "Low-level emulation (LLE) of the ARM processor, the TI C55x DSP and the chips around them.",
  /** The words in it kept together on a line. */
  lowLevel: "Low-level emulation (LLE)",
  /** The foot's line for Nokia's DCT-3 phones, which ngfxe does not run: "For DCT-3 emulation, try the project by
   *  djr-747", the project and its author each a link. */
  also: { lead: "For DCT-3 emulation, try the", name: "project", by: "by", author: DCT3_AUTHOR },
  /** The main button: a Nokia 6220 opened at once. */
  tryIt: "Try Nokia 6220 now", // not-a-model-name: the phone the site opens first
  /** The web app, at Home. */
  launch: "Web app",
  /** The downloads (`release.ts`'s `DOWNLOADS`), by the system each is for: its button's words, then its row's in the
   *  list, the system and what the file is. */
  downloads: {
    windows: { get: "Download for Windows", name: "Windows", note: "Portable app" },
    android: { get: "Download for Android", name: "Android", note: "APK, early version" },
  },
  /** The button's end, which opens the list; the list's name for a screen reader; its last row, the release's files. */
  chooseDownload: "Choose another download",
  downloadList: "Downloads",
  allDownloads: "All downloads on GitHub",
  /** The line under the desktop app's button (natively compiled, not WebAssembly). */
  desktopNote: "Desktop app, portable, faster than in a browser",
  source: "Source on GitHub",
  /** The foot's row of links: the vote for the next phone and the roadmap (outside pages, each in a new tab), each its
   *  words and its whole name; then the notices and the licence. */
  bar: "Elsewhere",
  vote: "Vote for the next phone",
  voteName: "Vote for the next phone, on StrawPoll (opens in a new tab)",
  roadmap: "Roadmap",
  roadmapName: "Roadmap, on GitHub (opens in a new tab)",
  /** The foot's small print, first: who made ngfxe, their name a link to their profile. */
  madeBy: { lead: "Made by", author: AUTHOR },
  /** The licence (a link to its text). */
  licence: "MPL 2.0",
  /** ngfxe's notice and credits, and the third-party notices of what the page is built with. */
  notices: { notice: "Notice and credits", thirdParty: "Third-party notices" },
  /** The small print's end. */
  notAffiliated: "Not affiliated with Nokia.",
} as const;

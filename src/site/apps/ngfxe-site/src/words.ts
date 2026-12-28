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
  /** The page's heading, the project's description everywhere, and the lines after it (push-to-talk kept whole on its
   *  line: no-break hyphens). */
  lede: "An open-source emulator of Nokia DCT-4 (and beyond) phones, Symbian included.",
  /** The words in it kept together on a line. */
  generation: "DCT-4 (and beyond)",
  about:
    "It runs each phone's own firmware in your browser or on your desktop. Calls, text and multimedia messages, push\u2011to\u2011talk and the internet go over an emulated radio link to an emulated operator network.",
  depth:
    "It is a low-level emulator (LLE): the ARM processor, the TI C55x DSP and the chips around them are emulated, so Symbian, Series 40 and the phone's radio software run unmodified.",
  /** Under the buttons: the phones the page they lead to offers (`Targets.phones`). */
  runs: (phones: readonly string[]) =>
    `Runs the Nokia ${new Intl.ListFormat("en-GB").format(phones.map((p) => p.replace(/^Nokia /, "")))}.`,
  /** The last line under the ways in, for Nokia's DCT-3 phones, which ngfxe does not run: "For DCT-3 emulation, try the
   *  project by djr-747", the project and its author each a link. */
  also: { lead: "For DCT-3 emulation, try the", name: "project", by: "by", author: DCT3_AUTHOR },
  /** The main button: a Nokia 6220 opened at once. */
  tryIt: "Try Nokia 6220 now", // not-a-model-name: the phone the site opens first
  /** The web app, at Home. */
  launch: "Web app",
  /** The desktop app's portable zip, the line under it (natively compiled, not WebAssembly), the release's files. */
  desktop: "Get the desktop app",
  desktopNote: "Windows, portable, faster than in a browser",
  otherDownloads: "Other downloads",
  source: "Source on GitHub",
  /** Under the ways in, after who made ngfxe: the vote for the next phone and the roadmap (outside pages, each in a new
   *  tab), each its words and its whole name; then the DCT-3 line. */
  bar: "Elsewhere",
  vote: "Vote for the next phone",
  voteName: "Vote for the next phone, on StrawPoll (opens in a new tab)",
  roadmap: "Roadmap",
  roadmapName: "Roadmap, on GitHub (opens in a new tab)",
  /** Under the ways in, first: who made ngfxe, their name a link to their profile. */
  madeBy: { lead: "Made by", author: AUTHOR },
  /** The foot: the licence (a link to its text), the notices and the note. */
  licence: "MPL 2.0",
  /** ngfxe's notice and credits, and the third-party notices of what the page is built with. */
  notices: { notice: "Notice and credits", thirdParty: "Third-party notices" },
  notAffiliated: "Not affiliated with Nokia.",
} as const;

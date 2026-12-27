// SPDX-License-Identifier: MPL-2.0
// Every word the landing page shows. Plain text: the page escapes it. Nokia is named only to say what the phones are,
// beside the not-affiliated note. Links are not here: the app's address comes from the environment (`targets.ts`), the
// downloads' from the releases (`release.ts`).

import { AUTHOR, DCT3_AUTHOR } from "@ngfxe/brand/project";

export const WORDS = {
  /** The browser tab's title and the search result's heading. */
  title: "ngfxe — Nokia DCT-4 (and beyond) phones, emulated",
  /** The search result's line under it. */
  description:
    "An emulator of Nokia DCT-4 (and beyond) phones. Each runs its own firmware on an emulated operator network, in your browser or on your desktop.",
  /** The page's heading. */
  name: "ngfxe",
  /** The lede under the name, and the line after it (push-to-talk kept whole on its line: no-break hyphens). */
  lede: "An open-source emulator of Nokia DCT-4 (and beyond) phones.",
  about:
    "It runs each phone's own firmware in your browser or on your desktop. Calls, text and multimedia messages, push\u2011to\u2011talk and the internet go over an emulated radio link to an emulated operator network.",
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

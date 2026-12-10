// SPDX-License-Identifier: MPL-2.0
// Every word the landing page shows. Plain text: the page escapes it. Nokia is named only to say what the phones are,
// beside the not-affiliated note. Links are not here: the app's address comes from the environment (`targets.ts`), the
// downloads' from the releases (`release.ts`).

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
  /** The main button: a Nokia 6220 opened at once, and the line under it. */
  tryIt: "Try it now",
  tryItNote: "A Nokia 6220 in your browser, nothing to install.",
  /** The web app, at Home. */
  launch: "Web app",
  /** The desktop app's portable zip, the line under it (natively compiled, not WebAssembly), the release's files. */
  desktop: "Get the desktop app",
  desktopNote: "Windows, portable, faster than in a browser",
  otherDownloads: "Other downloads",
  source: "Source on GitHub",
  /** The top bar: the vote for the next phone and the roadmap (outside pages, each in a new tab), each its word and
   *  its whole name. */
  bar: "Elsewhere",
  vote: "Vote",
  voteName: "Vote for the next phone, on StrawPoll (opens in a new tab)",
  roadmap: "Roadmap",
  roadmapName: "Roadmap, on GitHub (opens in a new tab)",
  /** The foot: the licence (a link to its text), the notices and the note. */
  licence: "MPL 2.0",
  /** ngfxe's notice and credits, and the third-party notices of what the page is built with. */
  notices: { notice: "Notice and credits", thirdParty: "Third-party notices" },
  notAffiliated: "Not affiliated with Nokia.",
} as const;

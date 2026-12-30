// SPDX-License-Identifier: MPL-2.0
// Where the landing page's downloads, source and licence links go: the repository, its licence and the files every
// release carries (the release workflow publishes exactly these names). GitHub's `releases/latest` addresses always name
// the newest release, so the page names no version and is the same in every environment; the Android app's, which has
// releases of its own, is named by its tag.

import {
  ANDROID_DOWNLOAD,
  AUTHOR_PROFILE,
  DCT3_EMULATOR,
  DCT3_SOURCE,
  DESKTOP_DOWNLOAD,
  PHONE_VOTE,
  RELEASES,
  REPOSITORY,
  ROADMAP_URL,
  WINDOWS_PORTABLE,
} from "@ngfxe/brand/project";

/** The repository, the desktop app's portable zip and its newest download, and the Android app's
 *  (`@ngfxe/brand/project`, as the app links them). */
export { ANDROID_DOWNLOAD, DESKTOP_DOWNLOAD, REPOSITORY, WINDOWS_PORTABLE };

/** What the page has a download for, in the list's order, each at its newest file. `on`: the devices whose button it
 *  is, as far as the stylesheet can tell them apart (`styles.css`'s `android`, and every other); one without it is in
 *  the list alone. Another system is one more entry here, its words (`words.ts`) and its sign (`Downloads.tsx`). */
export const DOWNLOADS: readonly Download[] = [
  { id: "windows", href: DESKTOP_DOWNLOAD, on: "other" },
  { id: "android", href: ANDROID_DOWNLOAD, on: "android" },
];

/** One of them. */
export interface Download {
  id: "windows" | "android";
  href: string;
  on?: "android" | "other";
}

/** The newest release's page: every file it carries, the firmware studio's zip among them. */
export const ALL_DOWNLOADS = RELEASES;

/** The vote for the next phone, on StrawPoll (`@ngfxe/brand/project`, as the app's Help links it). */
export const VOTE = PHONE_VOTE;

/** The roadmap, on GitHub (`@ngfxe/brand/project`, beside the vote as the app links it). */
export const ROADMAP = ROADMAP_URL;

/** The DCT-3 emulator and its author's source (`@ngfxe/brand/project`, as the app's top bars link the emulator). */
export const DCT3 = DCT3_EMULATOR;
export const DCT3_AUTHOR_SOURCE = DCT3_SOURCE;

/** The project's author's profile (`@ngfxe/brand/project`), where the foot's credit links. */
export const AUTHOR_PAGE = AUTHOR_PROFILE;

/** The licence's text in the repository (the Mozilla Public License 2.0). */
export const LICENCE = `${REPOSITORY}/blob/main/LICENSE`;

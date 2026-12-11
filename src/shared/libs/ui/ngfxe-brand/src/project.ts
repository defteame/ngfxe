// SPDX-License-Identifier: MPL-2.0
// Where the project lives: its repository, the desktop app's download and the releases' page, as the landing, the app
// (top bar, Credits, the Source command) and the firmware studio link to them; the vote for the next phone and the
// roadmap; other people's emulators (the DCT-3 emulator today), which the landing points to and the app's *Try other
// emulators* lists; and the project's author, as the landing credits them.

/** The project's repository. */
export const REPOSITORY = "https://github.com/defteame/ngfxe";

/** The project's author, as the landing credits them. */
export const AUTHOR = "defteame";

/** Their profile on the repository's host, where the landing's credit links. */
export const AUTHOR_PROFILE = "https://github.com/defteame";

/** Its host's name, as a link names it. */
export const REPOSITORY_HOST = "GitHub";

/** The desktop app for Windows (x64), portable (a zip, nothing to install), as each release names it. */
export const WINDOWS_PORTABLE = "ngfxe-windows-x64-portable.zip";

/** The newest release's desktop app, a direct download (GitHub's `releases/latest` always names the newest). */
export const DESKTOP_DOWNLOAD = `${REPOSITORY}/releases/latest/download/${WINDOWS_PORTABLE}`;

/** The newest release's page: every file it carries (the landing's *Other downloads*). */
export const RELEASES = `${REPOSITORY}/releases/latest`;

/** The vote for the next phone to bring up, on StrawPoll: the landing's *Vote*, the app's *Vote for the next phone*
 *  (Help, and Home's card) open it in a new tab, the desktop app in the system's browser. */
export const PHONE_VOTE = "https://strawpoll.com/r/ow8f868A";

/** The roadmap, a project board on GitHub: beside the vote wherever it is linked (the landing's *Roadmap*, the app's
 *  Help and Home's card). */
export const ROADMAP_URL = "https://github.com/users/defteame/projects/2";

/** The DCT-3 emulator, retro-phone, for Nokia's DCT-3 phones, which ngfxe does not run: the landing's *Also try* line
 *  links to it and the app's *Try other emulators* lists it (`OTHER_EMULATORS`), a new tab in a browser, the system's
 *  browser from the desktop app. */
export const DCT3_EMULATOR = "https://retro-phone.com/";

/** Its host's name, as a link says where it goes. */
export const DCT3_HOST = "retro-phone.com";

/** Its author, as the landing and the app's card of it credit them. */
export const DCT3_AUTHOR = "djr-747";

/** Its source, where the landing's credit and the app's card of it link. */
export const DCT3_SOURCE = "https://github.com/djr-747/nokia-dct3-emulator";

/** Another emulator, as the app's *Try other emulators* lists it, a card each: its name, what it runs (a line), its
 *  author, its site and its source, each with its host's name, as a link says where it goes. */
export interface OtherEmulator {
  readonly name: string;
  readonly runs: string;
  readonly author: string;
  readonly site: string;
  readonly siteHost: string;
  readonly source: string;
  readonly sourceHost: string;
}

/** The emulators the app's *Try other emulators* lists, in its order: the DCT-3 emulator today; another is one more
 *  item. */
export const OTHER_EMULATORS: readonly OtherEmulator[] = [
  {
    name: "DCT-3 emulator",
    runs: "Nokia's DCT-3 phones, in your browser",
    author: DCT3_AUTHOR,
    site: DCT3_EMULATOR,
    siteHost: DCT3_HOST,
    source: DCT3_SOURCE,
    sourceHost: "GitHub",
  },
];

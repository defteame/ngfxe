// SPDX-License-Identifier: MPL-2.0
// Where the project lives: its repository, the desktop app's download and the releases' page, as the landing, the app
// (top bar, Credits, the Source command) and the firmware studio link to them; and the vote for the next phone and the
// roadmap.

/** The project's repository. */
export const REPOSITORY = "https://github.com/defteame/ngfxe";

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

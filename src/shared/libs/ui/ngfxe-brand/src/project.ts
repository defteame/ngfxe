// SPDX-License-Identifier: MPL-2.0
// Where the project lives: its repository, the desktop app's download and the releases' page, as the landing, the app
// (top bar, Credits, the Source command) and the firmware studio link to them.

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

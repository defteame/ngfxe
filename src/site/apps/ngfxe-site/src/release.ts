// SPDX-License-Identifier: MPL-2.0
// Where the landing page's downloads, source and licence links go: the repository, its licence and the files every
// release carries (the release workflow publishes exactly these names). GitHub's `releases/latest` addresses always name
// the newest release, so the page names no version and is the same in every environment.

import { DESKTOP_DOWNLOAD, RELEASES, REPOSITORY, WINDOWS_PORTABLE } from "@ngfxe/brand/project";

/** The repository, the desktop app's portable zip and its newest download (`@ngfxe/brand/project`, as the app links
 *  them). */
export { DESKTOP_DOWNLOAD, REPOSITORY, WINDOWS_PORTABLE };

/** The newest release's page: every file it carries, the firmware studio's zip among them. */
export const OTHER_DOWNLOADS = RELEASES;

/** The licence's text in the repository (the Mozilla Public License 2.0). */
export const LICENCE = `${REPOSITORY}/blob/main/LICENSE`;

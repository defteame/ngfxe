// SPDX-License-Identifier: MPL-2.0
// A Java app offered over the air, in the page's words: the command's name, where the app appears and the operator's
// server's limits (the core's ngfxe_app_model::ota).

import { OTA_APPEARS, OTA_APPEARS_AT, OTA_JAD_MAX as JAD_MAX, OTA_JAR_MAX as JAR_MAX } from "@ngfxe/core";

export { JAD_MAX, JAR_MAX };

/** The menus' words for the command. */
export const OTA_OFFER = "Java app over the air…";

/** Where an offered app appears, said before it is offered: by the way the running phone's menus name to the operator's
 *  home page (its face's `browser_home`, `Services › Home`), or the browser's home page where that is not known. The
 *  core's sentence (`ota::appears`). */
export function otaAppears(home: string | undefined): string {
  return home === undefined ? OTA_APPEARS : OTA_APPEARS_AT.replace("{home}", home);
}

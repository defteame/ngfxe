// SPDX-License-Identifier: MPL-2.0
// Where the app runs, for the privacy notice: the desktop app or the Android app (Privacy alone), a browser with ngfxe's
// gateway, or one without (a local build); and whether the page can send the anonymous counts, the one test the Settings menu's offer
// and every privacy text ask, so none claims more or less than the page does.

import type { PrivacyPlace } from "./notice";

import { host, inDesktop, nativeCore } from "../../core/env";
import { internetViaServer, pageEnv } from "../../core/flags";
import { countsUrl } from "../counts/counts";

/** Whether the page can send the anonymous counts: its environment names ngfxe's gateway at its own route (the
 *  Settings menu offers *Share anonymous counts* then, and the privacy texts name them). */
export function countsOffered(): boolean {
  return countsUrl(pageEnv()?.internet?.relay) !== null;
}

export function privacyPlace(desktop: boolean = inDesktop(), gateway: boolean = internetViaServer()): PrivacyPlace {
  if (desktop) return "desktop";
  if (host() === "android") return nativeCore() ? "android" : "android-page";
  return gateway ? "web" : "local";
}

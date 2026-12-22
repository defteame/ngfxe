// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (`../../features/pwa`), on a phone or tablet only (a computer's browser has
// its own install button, and the desktop app). On Android's Chrome (and browsers that give the page the install
// question) a quiet banner, *Install ngfxe*; on iOS, where no browser gives the question, a hint: Share, then *Add to
// Home Screen*, in the browsers whose share sheet has it. Both say why first, in the same words. Shown only on Home once
// a phone has run in this browser, never once dismissed, never inside the installed app or an app of its own (the
// desktop's, Android's).

import { THEME_COLOURS } from "@ngfxe/theme-default/meta";
import { iosBrowser } from "../options/mediaWhere";

/** Where a browser on iOS that can add a page to the Home Screen has its Share button: in its bar or the bar's menu
 *  (Safari, by the tabs' layout chosen in iOS Settings), or beside the address (Chrome, Firefox). */
export type IosShare = "bar" | "address";

/** What the page knows when it decides. */
export interface Situation {
  /** The page is an app of its own already: the desktop app's window, the Android app. */
  app: boolean;
  /** Opened as an installed app (display mode standalone or full screen; iOS's `navigator.standalone`). */
  installed: boolean;
  /** A touch screen is the pointer and nothing hovers: a phone or tablet. */
  touch: boolean;
  /** On iOS, where the browser's Share button stands, if it can add the page to the Home Screen; null elsewhere. */
  ios: IosShare | null;
  /** The browser gave the page its install question (`beforeinstallprompt`, held). */
  prompt: boolean;
  dismissed: boolean;
  ran: boolean;
}

/** The offer shown: the banner (the browser's question behind its button), iOS's hint, or none. */
export type Offer = "banner" | "ios" | null;

export function offerOf(s: Situation): Offer {
  if (s.app || s.installed || !s.touch || s.dismissed || !s.ran) return null;
  if (s.ios !== null) return "ios";
  return s.prompt ? "banner" : null;
}

/** Where Share stands in a browser on iOS or iPadOS that can add the page to the Home Screen; null for any other.
 *
 *  Since iOS 16.4 (ngfxe's own floor) any browser may have *Add to Home Screen* in its share sheet, and the page then
 *  opens as an app whichever added it (webkit.org/blog/13878). Chrome's help names it there, and Firefox has it since
 *  version 122. The others are left out until their makers say the same, and so is an app that shows pages inside
 *  itself. */
export function iosShare(ua: string, maxTouchPoints: number): IosShare | null {
  const b = iosBrowser(ua, maxTouchPoints);
  if (b === null) return null;
  if (b.kind === "safari") return "bar";
  return b.name === "Chrome" || b.name === "Firefox" ? "address" : null;
}

/** The storage keys: the offer dismissed, a phone run. */
export const DISMISSED_KEY = "ngfxe.install.dismissed";
export const RAN_KEY = "ngfxe.install.ran";

export const OFFER_WORDS = {
  title: "Install ngfxe",
  // why, before how: the banner's and the hint's
  why: "Runs full screen, without the browser's bars, and opens offline.",
  install: "Install",
  // "Home Screen", and the sign the hint names, each kept on one line (no-break spaces), as iOS writes them
  iosTitle: "Add ngfxe to Home\u00a0Screen",
  iosBefore: "Tap",
  iosShare: "Share",
  iosAfter: {
    bar: " in the bar or its menu, then Add\u00a0to\u00a0Home\u00a0Screen.",
    address: " beside the address, then Add\u00a0to\u00a0Home\u00a0Screen.",
  },
  dismiss: "Not now",
} as const;

/** The page's palette for the browser's own bars before the page runs (`<meta name="theme-color">`, the manifest): the
 *  default theme's `--background`, dark and light, in sRGB. */
export { THEME_COLOURS };

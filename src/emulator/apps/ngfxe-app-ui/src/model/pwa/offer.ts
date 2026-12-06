// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (`../../features/pwa`), on a phone or tablet only (a computer's browser has
// its own install button, and the desktop app). On Android's Chrome (and browsers that give the page the install
// question) a quiet banner, *Install ngfxe*; on iOS Safari, which asks nothing, a hint: Share, then *Add to Home
// Screen*. Shown only on Home once a phone has run in this browser, never once dismissed, never inside the installed
// app or the desktop app.

import { THEME_COLOURS } from "@ngfxe/theme-default/meta";

/** What the page knows when it decides. */
export interface Situation {
  desktop: boolean;
  /** Opened as an installed app (display mode standalone or full screen; iOS's `navigator.standalone`). */
  installed: boolean;
  /** A touch screen is the pointer and nothing hovers: a phone or tablet. */
  touch: boolean;
  iosSafari: boolean;
  /** The browser gave the page its install question (`beforeinstallprompt`, held). */
  prompt: boolean;
  dismissed: boolean;
  ran: boolean;
  /** Home is shown (no phone running, no other page). */
  home: boolean;
}

/** The offer shown: the banner (the browser's question behind its button), iOS's hint, or none. */
export type Offer = "banner" | "ios" | null;

export function offerOf(s: Situation): Offer {
  if (s.desktop || s.installed || !s.touch || s.dismissed || !s.ran || !s.home) return null;
  if (s.iosSafari) return "ios";
  return s.prompt ? "banner" : null;
}

/** Whether a user agent is iOS's or iPadOS's Safari (`maxTouchPoints`: iPadOS's Safari claims to be a Mac); not another
 *  browser on iOS, which has no Add to Home Screen of Safari's. */
export function isIosSafari(ua: string, maxTouchPoints: number): boolean {
  const ios = /\b(iPhone|iPad|iPod)\b/.test(ua) || (/\bMacintosh\b/.test(ua) && maxTouchPoints > 1);
  if (!ios || !/\bSafari\//.test(ua) || !/\bVersion\//.test(ua)) return false;
  return !/\b(CriOS|FxiOS|EdgiOS|OPiOS|OPT|GSA|YaBrowser|DuckDuckGo|FBAN|FBAV|Instagram|Line)\b/.test(ua);
}

/** The storage keys: the offer dismissed, a phone run. */
export const DISMISSED_KEY = "ngfxe.install.dismissed";
export const RAN_KEY = "ngfxe.install.ran";

export const OFFER_WORDS = {
  title: "Install ngfxe",
  banner: "Full screen from your home screen; opens offline.",
  install: "Install",
  // "Home Screen" kept on one line (a no-break space), as iOS names it
  iosTitle: "Add ngfxe to your Home\u00a0Screen",
  iosBefore: "Tap",
  iosShare: "Share",
  iosAfter: ", then Add to Home\u00a0Screen.",
  dismiss: "Not now",
} as const;

/** The page's palette for the browser's own bars before the page runs (`<meta name="theme-color">`, the manifest): the
 *  default theme's `--background`, dark and light, in sRGB. */
export { THEME_COLOURS };

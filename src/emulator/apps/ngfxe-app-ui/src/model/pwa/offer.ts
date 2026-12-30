// SPDX-License-Identifier: MPL-2.0
// The offer to install ngfxe (`../../features/pwa`), on a phone or tablet only (a computer's browser has its own
// install button, and the desktop app). On Android a card, *Install ngfxe*, with two ways side by side: the Android
// app, and the page on the Home Screen, by the browser's install question behind the page's button or, in Firefox,
// which gives none, by the way in its menu. On iOS, where no browser gives the question, a hint: Share, then *Add to
// Home Screen*, in the browsers whose share sheet has it. Elsewhere a quiet banner where the browser gives the
// question. Each says what one gets. Shown on Home, Android's card also at the foot of a model's page (a link leads
// straight there), once a phone has run in this browser, never once dismissed, never inside the installed app or an app
// of its own (the desktop's, Android's). On the page of a model the Android app doesn't run it offers the Home Screen
// alone.

import { THEME_COLOURS } from "@ngfxe/theme-default/meta";
import { iosBrowser } from "../options/mediaWhere";

/** Where a browser on iOS that can add a page to the Home Screen has its Share button: in its bar or the bar's menu
 *  (Safari, by the tabs' layout chosen in iOS Settings), or beside the address (Chrome, Firefox). */
export type IosShare = "bar" | "address";

/** A browser on Android, by how a page gets from it to the Home Screen: Chromium's (Chrome, Samsung's, Edge) gives the
 *  page its install question, Firefox has a row in its menu, any other has no way the page knows of. */
export type AndroidBrowser = "chromium" | "firefox" | "other";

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
  /** The browser on Android; null elsewhere. */
  android: AndroidBrowser | null;
  /** The browser gave the page its install question (`beforeinstallprompt`, held). */
  prompt: boolean;
  /** The time is over in which a browser gives it (`QUESTION_MS`). */
  settled: boolean;
  /** This offer was dismissed here (`dismissedKey`). */
  dismissed: boolean;
  /** The page on the Home Screen alone was dismissed here: the offer elsewhere, and Android's card where it leaves the
   *  app out (`apart`). */
  refused: boolean;
  /** It is asked for the page of a model the Android app doesn't run. */
  apart: boolean;
  ran: boolean;
}

/** The offer shown: Android's card, the banner (the browser's question behind its button), iOS's hint, or none. */
export type Offer = "android" | "banner" | "ios" | null;

export function offerOf(s: Situation): Offer {
  if (s.app || s.installed || s.dismissed || !s.ran) return null;
  // Android's whatever it is held with: a phone with a pen or a tablet with a mouse installs the app all the same
  if (!s.touch && s.android === null) return null;
  if (s.ios !== null) return "ios";
  if (s.android !== null) {
    if (s.apart) return homeWay(s) !== null && !s.refused ? "android" : null;
    // whole from the first: a card that grew a way as Chrome's question came would move the page under a finger
    return s.prompt || s.settled || s.android !== "chromium" ? "android" : null;
  }
  return s.prompt ? "banner" : null;
}

/** How long after its start the page waits for the browser's install question, ms: Chrome gives it once it has read the
 *  page's manifest and icons. */
export const QUESTION_MS = 2000;

/** The way to the Home Screen in the card on Android: the browser's question behind the page's button, Firefox's menu,
 *  or none known (Chrome with the page installed already, a browser whose maker names no way). */
export function homeWay(s: Pick<Situation, "android" | "prompt">): "question" | "firefox" | null {
  if (s.prompt) return "question";
  return s.android === "firefox" ? "firefox" : null;
}

/** The browser on Android (`android`: it runs there), null elsewhere and in an app that shows pages inside itself,
 *  which can neither take a download nor add a page to the Home Screen. */
export function androidKind(ua: string, android: boolean): AndroidBrowser | null {
  if (!android || ua.includes("; wv)")) return null;
  if (/\bFirefox\/\d/.test(ua)) return "firefox";
  return /\bChrome\/\d/.test(ua) ? "chromium" : "other";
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

/** The storage keys: the offer dismissed, Android's card with the app in it dismissed, a phone run. */
export const DISMISSED_KEY = "ngfxe.install.dismissed";
export const ANDROID_DISMISSED_KEY = "ngfxe.install.dismissed.android";
export const RAN_KEY = "ngfxe.install.ran";

/** Where the page keeps that this browser's offer was dismissed. Android's card has its own: who said no to the page on
 *  the Home Screen hasn't been told of the app yet. */
export const dismissedKey = (android: AndroidBrowser | null): string =>
  android === null ? DISMISSED_KEY : ANDROID_DISMISSED_KEY;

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
  // Android's two ways, each with what one gets in a line, broken at its comma alone where it takes two; "Home Screen"
  // as the hint writes it
  app: "Android app",
  appWhy: "Early version",
  appGet: "Download",
  home: "Home\u00a0Screen",
  homeWhy: "Every phone, opens\u00a0offline",
  // Firefox's own words (its menu's rows)
  firefox: "In Firefox's menu: More, then Add\u00a0app\u00a0to\u00a0Home\u00a0screen.",
  dismiss: "Not now",
} as const;

/** What one gets with the Android app: `appWhy`, and how many of the page's phones it runs (`runs` of `all`), unknown
 *  (null) until the page has its table. */
export function appSays(count: { runs: number; all: number } | null): string {
  if (count === null || count.runs === count.all) return OFFER_WORDS.appWhy;
  return `${OFFER_WORDS.appWhy}, ${count.runs}\u00a0of\u00a0${count.all}\u00a0phones`;
}

/** The download's words where a menu offers it. */
export const ANDROID_WORDS = "Download the Android app";

/** The page's palette for the browser's own bars before the page runs (`<meta name="theme-color">`, the manifest): the
 *  default theme's `--background`, dark and light, in sRGB. */
export { THEME_COLOURS };

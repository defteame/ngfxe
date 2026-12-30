// SPDX-License-Identifier: MPL-2.0
// The offer to install ngfxe (on a phone or a tablet alone, after a phone has run, never once dismissed): Android's
// card with the app and the page on the Home Screen, by the browser; the browsers on iOS that can add it to the Home
// Screen; and the browser's bars in the theme's colours.

import theme from "@ngfxe/theme-default";
import { themeColours } from "@ngfxe/ui-tokens/compile";
import { describe, expect, it } from "vitest";

import {
  ANDROID_DISMISSED_KEY,
  androidKind,
  appSays,
  DISMISSED_KEY,
  dismissedKey,
  homeWay,
  iosShare,
  OFFER_WORDS,
  offerOf,
  THEME_COLOURS,
  type Situation,
} from "./offer";

const PHONE: Situation = {
  app: false,
  installed: false,
  touch: true,
  ios: null,
  android: null,
  prompt: true,
  settled: false,
  dismissed: false,
  refused: false,
  apart: false,
  ran: true,
};
/** The same phone in Android's Chrome, its question given. */
const ANDROID: Situation = { ...PHONE, android: "chromium" };

const LINUX = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko)";

const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)";
/** An iPad's browsers claim to be a Mac's, and so does an iPhone's that asks for the desktop's page. */
const AS_MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";

describe("the offer to install", () => {
  it("is the banner where another phone's browser gives the question, the hint on iOS", () => {
    expect(offerOf(PHONE)).toBe("banner");
    expect(offerOf({ ...PHONE, ios: "bar", prompt: false })).toBe("ios");
    // a phone's browser that gave no install question has nothing to offer
    expect(offerOf({ ...PHONE, prompt: false })).toBeNull();
  });

  it("is Android's card once Chrome gave its question or had its time, at once in a browser that gives none", () => {
    expect(offerOf(ANDROID)).toBe("android");
    expect(homeWay(ANDROID)).toBe("question");
    // Chrome before its question: nothing yet; it gave none in its time (the page is installed already): the app alone
    const silent: Situation = { ...ANDROID, prompt: false };
    expect(offerOf(silent)).toBeNull();
    expect(offerOf({ ...silent, settled: true })).toBe("android");
    expect(homeWay(silent)).toBeNull();
    // Firefox gives none, and its menu has the way; a browser that names no way has the app
    const firefox: Situation = { ...silent, android: "firefox" };
    expect(offerOf(firefox)).toBe("android");
    expect(homeWay(firefox)).toBe("firefox");
    const other: Situation = { ...silent, android: "other" };
    expect(offerOf(other)).toBe("android");
    expect(homeWay(other)).toBeNull();
    // a pen or a mouse beside the finger: the app installs all the same
    expect(offerOf({ ...ANDROID, touch: false })).toBe("android");
  });

  it("is no card on Android in the app, on the installed page, before a phone ran, or once dismissed", () => {
    for (const not of [
      { app: true },
      { installed: true },
      { ran: false },
      { dismissed: true },
    ] as Partial<Situation>[]) {
      expect(offerOf({ ...ANDROID, settled: true, ...not }), JSON.stringify(not)).toBeNull();
      expect(offerOf({ ...ANDROID, android: "firefox", prompt: false, ...not }), JSON.stringify(not)).toBeNull();
    }
  });

  it("comes once more on Android to who dismissed it before it had the app, and elsewhere never", () => {
    expect(dismissedKey(null)).toBe(DISMISSED_KEY);
    for (const kind of ["chromium", "firefox", "other"] as const)
      expect(dismissedKey(kind)).toBe(ANDROID_DISMISSED_KEY);
    expect(offerOf({ ...ANDROID, refused: true })).toBe("android");
    expect(offerOf({ ...ANDROID, refused: true, dismissed: true })).toBeNull();
  });

  it("leaves the app out on the page of a model the app doesn't run: the Home Screen alone, else nothing", () => {
    const apart: Situation = { ...ANDROID, apart: true };
    expect(offerOf(apart)).toBe("android");
    expect(offerOf({ ...apart, prompt: false, settled: true })).toBeNull();
    expect(offerOf({ ...apart, prompt: false, android: "firefox" })).toBe("android");
    expect(offerOf({ ...apart, prompt: false, android: "other" })).toBeNull();
    // who said no to the page on the Home Screen, or to both, is not asked there again
    expect(offerOf({ ...apart, refused: true })).toBeNull();
    expect(offerOf({ ...apart, dismissed: true })).toBeNull();
  });

  it.each([
    ["Chrome", `${LINUX} Chrome/143.0.0.0 Mobile Safari/537.36`, "chromium"],
    ["Samsung Internet", `${LINUX} SamsungBrowser/29.0 Chrome/136.0.0.0 Mobile Safari/537.36`, "chromium"],
    ["Edge", `${LINUX} Chrome/143.0.0.0 Mobile Safari/537.36 EdgA/143.0.0.0`, "chromium"],
    ["Firefox", "Mozilla/5.0 (Android 16; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0", "firefox"],
    ["a browser that gives no name", LINUX, "other"],
    // an app's own page view takes no download and has no Home Screen to add to
    ["an app's page view", `${LINUX.replace("; K)", "; Pixel 9 Build/BP4A; wv)")} Version/4.0 Chrome/143.0.0.0`, null],
  ])("tells %s on Android", (_, ua, kind) => {
    expect(androidKind(ua, true)).toBe(kind);
    expect(androidKind(ua, false)).toBeNull();
  });

  it("says how many of the page's phones the Android app runs, once the page knows, where it runs not all", () => {
    expect(appSays({ runs: 3, all: 5 })).toBe("Early version, 3\u00a0of\u00a05\u00a0phones");
    expect(appSays({ runs: 5, all: 5 })).toBe("Early version");
    expect(appSays(null)).toBe("Early version");
  });

  it("says of the app that it is an early version, and nothing of its speed", () => {
    expect(OFFER_WORDS.appWhy).toMatch(/early version/i);
    expect(JSON.stringify(OFFER_WORDS)).not.toMatch(/fast|speed|real time/i);
  });

  it("is none on a computer, in the app itself, in an app of its own, before a phone ran, once dismissed", () => {
    for (const not of [
      { touch: false },
      { installed: true },
      { app: true },
      { ran: false },
      { dismissed: true },
    ] as Partial<Situation>[]) {
      expect(offerOf({ ...PHONE, ...not }), JSON.stringify(not)).toBeNull();
      expect(offerOf({ ...PHONE, ios: "bar", ...not }), JSON.stringify(not)).toBeNull();
    }
  });

  it.each([
    ["an iPhone's Safari 18", `${IPHONE} Version/18.5 Mobile/15E148 Safari/604.1`, "bar"],
    ["an iPhone's Safari 26", `${IPHONE} Version/26.0 Mobile/15E148 Safari/604.1`, "bar"],
    ["an iPhone's Safari 27", `${IPHONE} Version/27.2 Mobile/15E148 Safari/604.1`, "bar"],
    ["an iPad's Safari", `${AS_MAC} Version/27.2 Safari/605.1.15`, "bar"],
    ["an iPhone's Chrome", `${IPHONE} CriOS/143.0.7499.108 Mobile/15E148 Safari/604.1`, "address"],
    ["an iPad's Chrome", `${AS_MAC} CriOS/143 Version/11.1.1 Safari/605.1.15`, "address"],
    ["an iPhone's Firefox", `${IPHONE} FxiOS/146.0 Mobile/15E148 Safari/605.1.15`, "address"],
    ["an iPad's Firefox", `${AS_MAC} FxiOS/146.0 Safari/605.1.15`, "address"],
  ])("finds Share where %s has it", (_, ua, share) => {
    expect(iosShare(ua, 5)).toBe(share);
  });

  it.each([
    ["Edge", `${IPHONE} Version/27.0 EdgiOS/143.0.0.0 Mobile/15E148 Safari/605.1.15`],
    ["Opera", `${IPHONE} Version/27.0 Mobile/15E148 Safari/604.1 OPT/6.2.1`],
    ["Opera Mini", `${IPHONE} OPiOS/16.0.15.124050 Mobile/15E148 Safari/9537.53`],
    ["Yandex", `${IPHONE} Version/27.0 YaBrowser/25.12.0 Mobile/15E148 Safari/604.1`],
    ["DuckDuckGo", `${IPHONE} Version/27.0 Mobile/15E148 DuckDuckGo/7 Safari/605.1.15`],
    ["the Google app", `${IPHONE} GSA/395.0 Mobile/15E148 Safari/604.1`],
    ["Instagram", `${IPHONE} Mobile/15E148 Instagram 409.0.0 (iPhone17,1; iOS 27_2)`],
    ["Facebook", `${IPHONE} Mobile/15E148 [FBAN/FBIOS;FBAV/541.0.0;FBDV/iPhone17,1]`],
    ["LINE", `${IPHONE} Mobile/15E148 Safari Line/15.20.0`],
    ["an app that gives no name", `${IPHONE} Mobile/15E148`],
  ])("offers nothing in %s on iOS", (_, ua) => {
    expect(iosShare(ua, 5)).toBeNull();
  });

  it("takes no other machine's browser for one on iOS", () => {
    // a Mac's Safari sends an iPad's words, and has no touch points
    expect(iosShare(`${AS_MAC} Version/27.2 Safari/605.1.15`, 0)).toBeNull();
    const android = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0";
    expect(iosShare(`${android} Mobile Safari/537.36`, 5)).toBeNull();
  });

  it("keeps the sign's name whole on a line", () => {
    for (const way of Object.values(OFFER_WORDS.iosAfter)) expect(way).toContain("Add\u00a0to\u00a0Home\u00a0Screen.");
  });

  it("colours the browser's bars before the page runs as the default theme's own background", () => {
    // the theme's `--background` in both modes, in sRGB: the colours its compiler gives the bars
    expect(THEME_COLOURS).toEqual(themeColours(theme));
  });
});

// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (on a phone or a tablet alone, after a phone has run, never once dismissed),
// the browsers on iOS that can add it to the Home Screen, and the browser's bars in the theme's colours.

import theme from "@ngfxe/theme-default";
import { themeColours } from "@ngfxe/ui-tokens/compile";
import { describe, expect, it } from "vitest";

import { iosShare, OFFER_WORDS, offerOf, THEME_COLOURS, type Situation } from "./offer";

const PHONE: Situation = {
  desktop: false,
  installed: false,
  touch: true,
  ios: null,
  prompt: true,
  dismissed: false,
  ran: true,
};

const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)";
/** An iPad's browsers claim to be a Mac's, and so does an iPhone's that asks for the desktop's page. */
const AS_MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";

describe("the offer to install", () => {
  it("is the banner on an Android phone's Chrome, the hint on iOS", () => {
    expect(offerOf(PHONE)).toBe("banner");
    expect(offerOf({ ...PHONE, ios: "bar", prompt: false })).toBe("ios");
    // a phone's browser that gave no install question has nothing to offer
    expect(offerOf({ ...PHONE, prompt: false })).toBeNull();
  });

  it("is none on a computer, in the app itself, in the desktop app, before a phone ran, once dismissed", () => {
    for (const not of [
      { touch: false },
      { installed: true },
      { desktop: true },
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

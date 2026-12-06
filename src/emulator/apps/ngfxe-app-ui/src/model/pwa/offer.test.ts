// SPDX-License-Identifier: MPL-2.0
// The offer to install the page as an app (on a phone or a tablet alone, after a phone has run, on Home, never once
// dismissed), iOS Safari told apart, and the browser's bars in the theme's colours.

import theme from "@ngfxe/theme-default";
import { themeColours } from "@ngfxe/ui-tokens/compile";
import { describe, expect, it } from "vitest";

import { isIosSafari, offerOf, THEME_COLOURS, type Situation } from "./offer";

const PHONE: Situation = {
  desktop: false,
  installed: false,
  touch: true,
  iosSafari: false,
  prompt: true,
  dismissed: false,
  ran: true,
  home: true,
};

const UA = {
  iphoneSafari:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1",
  ipadSafari:
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15",
  iphoneChrome:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/138.0.7204.156 Mobile/15E148 Safari/604.1",
  iphoneFirefox:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/141.0 Mobile/15E148 Safari/605.1.15",
  androidChrome:
    "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0.0.0 Mobile Safari/537.36",
  macSafari:
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15",
};

describe("the offer to install", () => {
  it("is the banner on a phone's Chrome, the hint on iOS Safari", () => {
    expect(offerOf(PHONE)).toBe("banner");
    expect(offerOf({ ...PHONE, iosSafari: true, prompt: false })).toBe("ios");
    // a phone's browser that gave no install question has nothing to offer
    expect(offerOf({ ...PHONE, prompt: false })).toBeNull();
  });

  it("is none on a computer, in the app itself, in the desktop app, before a phone ran, off Home, once dismissed", () => {
    for (const not of [
      { touch: false },
      { installed: true },
      { desktop: true },
      { ran: false },
      { home: false },
      { dismissed: true },
    ] as Partial<Situation>[]) {
      expect(offerOf({ ...PHONE, ...not }), JSON.stringify(not)).toBeNull();
      expect(offerOf({ ...PHONE, iosSafari: true, ...not }), JSON.stringify(not)).toBeNull();
    }
  });

  it("tells iOS's Safari from the other browsers on iOS and from a Mac's", () => {
    expect(isIosSafari(UA.iphoneSafari, 5)).toBe(true);
    expect(isIosSafari(UA.ipadSafari, 5)).toBe(true);
    expect(isIosSafari(UA.macSafari, 0)).toBe(false);
    expect(isIosSafari(UA.iphoneChrome, 5)).toBe(false);
    expect(isIosSafari(UA.iphoneFirefox, 5)).toBe(false);
    expect(isIosSafari(UA.androidChrome, 5)).toBe(false);
  });

  it("colours the browser's bars before the page runs as the default theme's own background", () => {
    // the theme's `--background` in both modes, in sRGB: the colours its compiler gives the bars
    expect(THEME_COLOURS).toEqual(themeColours(theme));
  });
});

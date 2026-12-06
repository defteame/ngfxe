// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { ANDROID_DPI, applePointsPerInch, densityOf, hostOf, measured, MM_INCH, NOMINAL_DPI } from "./density";

const IPHONE_UA = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Version/17.0 Safari";
const IPAD_DESKTOP_UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/17.0 Safari";
const ANDROID_UA = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/128.0 Mobile Safari/537.36";
const WINDOWS_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/128.0 Safari/537.36";

describe("the screen's density", () => {
  it("is the desktop app's monitor first, else the host's best guess", () => {
    const s = { width: 1280, height: 800, dpr: 1.5 };
    expect(densityOf(s, { monitorDpi: 127, host: "other" })).toEqual({ perMm: 5, source: "monitor" });
    const iphone = { width: 393, height: 852, dpr: 3 };
    expect(densityOf(iphone, { monitorDpi: null, host: "apple" })).toEqual({
      perMm: (153 * 3) / MM_INCH,
      source: "apple",
    });
    const pixel = { width: 412, height: 915, dpr: 2.625 };
    expect(densityOf(pixel, { monitorDpi: null, host: "android" })).toEqual({
      perMm: (ANDROID_DPI * 2.625) / MM_INCH,
      source: "android",
    });
    expect(densityOf(s, { monitorDpi: null, host: "other" })).toEqual({
      perMm: (NOMINAL_DPI * 1.5) / MM_INCH,
      source: "nominal",
    });
    // a monitor that said nothing: the browser's guess
    expect(densityOf(s, { monitorDpi: 0, host: "other" }).source).toBe("nominal");
    expect(measured({ perMm: 1, source: "monitor" })).toBe(true);
    for (const source of ["apple", "android", "nominal"] as const) expect(measured({ perMm: 1, source })).toBe(false);
  });

  it("is CSS pixels an inch whatever the pixel ratio: a browser's zoom or a Retina screen leaves the phone's millimetres", () => {
    // the density is kept in device pixels (the scale's own unit); over the pixel ratio it is CSS pixels a millimetre
    for (const dpr of [1, 1.25, 2]) {
      const d = densityOf({ width: 1440, height: 900, dpr }, { monitorDpi: null, host: "other" });
      expect(d.perMm / dpr, `${dpr}`).toBeCloseTo(NOMINAL_DPI / MM_INCH, 12);
      // a 105 mm phone at its exact real scale (device pixels a phone pixel), drawn at 1.5 device pixels a millimetre
      // of it at scale 1: its CSS height the same at every ratio — 105 mm at 96 CSS pixels an inch
      const exact = d.perMm / 1.5;
      expect((105 * 1.5 * exact) / dpr).toBeCloseTo((105 * NOMINAL_DPI) / MM_INCH, 9);
    }
    // the iPhones' table is points (CSS pixels) an inch too
    for (const dpr of [2, 3]) {
      const d = densityOf({ width: 390, height: 844, dpr }, { monitorDpi: null, host: "apple" });
      expect(d.perMm / dpr).toBeCloseTo(applePointsPerInch({ width: 390, height: 844, dpr }) / MM_INCH, 12);
    }
    // the desktop app's monitor: its raw DPI is device pixels an inch, the ratio not taken twice
    expect(densityOf({ width: 1280, height: 720, dpr: 1.5 }, { monitorDpi: 140, host: "other" }).perMm).toBe(
      140 / MM_INCH,
    );
  });

  it("knows the iPhones' and iPads' points an inch", () => {
    // an iPhone of 3 pixels a point (460 dpi), of 2 (326 dpi); an iPad (264 dpi); the iPad mini 6 (326 dpi)
    expect(applePointsPerInch({ width: 393, height: 852, dpr: 3 })).toBe(153);
    expect(applePointsPerInch({ width: 852, height: 393, dpr: 3 })).toBe(153);
    expect(applePointsPerInch({ width: 375, height: 667, dpr: 2 })).toBe(163);
    expect(applePointsPerInch({ width: 820, height: 1180, dpr: 2 })).toBe(132);
    expect(applePointsPerInch({ width: 744, height: 1133, dpr: 2 })).toBe(163);
  });

  it("tells the host by what the browser says of itself", () => {
    expect(hostOf({ userAgent: IPHONE_UA })).toBe("apple");
    // iPadOS's Safari says it is a Mac; a touch screen says it is not
    expect(hostOf({ userAgent: IPAD_DESKTOP_UA, maxTouchPoints: 5 })).toBe("apple");
    expect(hostOf({ userAgent: IPAD_DESKTOP_UA, maxTouchPoints: 0 })).toBe("other");
    expect(hostOf({ userAgent: ANDROID_UA })).toBe("android");
    expect(hostOf({ userAgent: WINDOWS_UA })).toBe("other");
  });
});

// SPDX-License-Identifier: MPL-2.0
// The screen's density: how many device pixels make a millimetre, which the phone's real size (`./size.ts`) is laid out
// with. The best each host gives, in this order:
//
// - **the desktop app**: the monitor's raw DPI as the system has it, measured, so the real size is called real where
//   its crisp scale is near it;
// - **Safari on iOS and iPadOS** (and the app added to the home screen): a table of the iPhones' and iPads' points per
//   inch, by the screen's points and pixel ratio (Safari's CSS pixels are points);
// - **Android browsers**: a CSS pixel is Android's density-independent pixel, about 1/160 inch;
// - **any other browser**: a CSS pixel is about 1/96 inch, as the system's own scaling intends.
//
// A browser never gives the screen's true size, so there the real size is always approximate (≈ Real). A browser's
// guess is CSS pixels per inch whatever the pixel ratio (a Retina screen at 2 is still about 96), kept in device pixels
// (times the ratio) only because the phone's scale is counted in them. The monitor's raw DPI is in device pixels
// already.

/** Millimetres an inch. */
export const MM_INCH = 25.4;

/** CSS pixels an inch: CSS's own reference (a desktop browser's), and Android's density-independent pixel's. */
export const NOMINAL_DPI = 96;
export const ANDROID_DPI = 160;

/** Where a density came from. */
type DensitySource = "monitor" | "apple" | "android" | "nominal";

/** The screen's density: device pixels a millimetre, and where it came from. */
export interface Density {
  perMm: number;
  source: DensitySource;
}

/** Whether a density is measured (the desktop app's monitor), not a browser's best guess. */
export function measured(d: Density): boolean {
  return d.source === "monitor";
}

/** The screen as the page sees it: its size in CSS pixels (`screen.width`, `screen.height`) and its device pixels a
 *  CSS pixel. */
interface ScreenSize {
  width: number;
  height: number;
  dpr: number;
}

/** The host the page runs on, as far as the density goes: an iPhone's or an iPad's Safari, an Android's browser, or
 *  any other. */
type Host = "apple" | "android" | "other";

/** The host of a browser by what it says of itself (iPadOS's Safari says it is a Mac, but a Mac has no touch screen). */
export function hostOf(nav: { userAgent: string; maxTouchPoints?: number }): Host {
  if (/iPhone|iPad|iPod/.test(nav.userAgent)) return "apple";
  if (nav.userAgent.includes("Macintosh") && (nav.maxTouchPoints ?? 0) > 1) return "apple";
  return nav.userAgent.includes("Android") ? "android" : "other";
}

/** Points an inch of the Apple screens whose CSS pixels are points, by the screen's points and pixel ratio. iPhones of 3
 *  pixels a point have about 153 (458 to 460 pixels an inch; the minis 476, here as the others), of 2 about 163 (326
 *  an inch); iPads 132 (264 an inch), but the minis 163 (326 an inch: the mini 6's 744 × 1133 points; the older minis'
 *  768 × 1024 is the 9.7-inch iPads' as well, and taken as theirs). */
export function applePointsPerInch(s: ScreenSize): number {
  const short = Math.min(s.width, s.height);
  if (short < 700) return s.dpr >= 3 ? 153 : 163;
  return short === 744 ? 163 : 132;
}

/** The screen's density: the monitor's raw DPI (device pixels an inch) where the desktop app says it,
 *  else the host's best guess of CSS pixels an inch. */
export function densityOf(s: ScreenSize, from: { monitorDpi: number | null; host: Host }): Density {
  if (from.monitorDpi !== null && from.monitorDpi > 0) return { perMm: from.monitorDpi / MM_INCH, source: "monitor" };
  const css = from.host === "apple" ? applePointsPerInch(s) : from.host === "android" ? ANDROID_DPI : NOMINAL_DPI;
  const source: DensitySource = from.host === "other" ? "nominal" : from.host;
  return { perMm: (css * s.dpr) / MM_INCH, source };
}

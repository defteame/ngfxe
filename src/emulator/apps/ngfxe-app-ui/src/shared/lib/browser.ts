// SPDX-License-Identifier: MPL-2.0
// Which engine the browser is and what it runs on, for the few choices that hang on one.

/** Whether the browser is Chromium (Chrome, Edge, WebView2): from its client hints' brands, which no other engine
 *  gives, else its user agent's `Chrome/` (iOS's Chrome and Edge are WebKit and say `CriOS` and `EdgiOS`). */
export function chromiumBrowser(
  n: Pick<Navigator, "userAgent"> & { userAgentData?: { brands?: readonly { brand: string }[] } } = navigator,
): boolean {
  const brands = n.userAgentData?.brands;
  if (brands) return brands.some((b) => b.brand === "Chromium");
  return /\bChrom(e|ium)\/\d/.test(n.userAgent);
}

/** Whether the browser runs on Android: from its client hints' platform or its user agent. A tablet's Chrome may ask for
 *  a computer's pages and then names Linux in both, so the old `platform` is asked too, an ARM Linux's there. */
export function androidBrowser(
  n: Pick<Navigator, "userAgent" | "platform"> & { userAgentData?: { platform?: string } } = navigator,
): boolean {
  return (
    n.userAgentData?.platform === "Android" || /\bAndroid\b/.test(n.userAgent) || n.platform.startsWith("Linux arm")
  );
}

/** The browser where Apple's WebKit runs it: `"safari"` on a Mac, `"ios"` on an iPhone or iPad, where every browser is
 *  WebKit (Chrome and Firefox there say `CriOS` and `FxiOS`); null for any other, WebKit on Linux among them. An iPad
 *  asks for a computer's pages and then calls itself a Mac, an iPhone may be told to: no Mac has touch points. */
export function appleBrowser(n: Pick<Navigator, "userAgent" | "maxTouchPoints"> = navigator): "safari" | "ios" | null {
  if (!/\bAppleWebKit\//.test(n.userAgent) || /Chrom(e|ium)\//.test(n.userAgent)) return null;
  if (/\b(iPhone|iPad|iPod)\b/.test(n.userAgent)) return "ios";
  if (!/\bMacintosh\b/.test(n.userAgent)) return null;
  return n.maxTouchPoints > 1 ? "ios" : "safari";
}

/** Whether the browser is Firefox on a computer, by its user agent. On an iPhone it is WebKit (`appleBrowser`), and on
 *  Android it is another place (`androidBrowser`). */
export function firefoxBrowser(n: Pick<Navigator, "userAgent" | "platform"> = navigator): boolean {
  return /\bFirefox\/\d/.test(n.userAgent) && !androidBrowser(n);
}

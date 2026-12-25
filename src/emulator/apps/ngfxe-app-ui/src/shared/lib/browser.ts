// SPDX-License-Identifier: MPL-2.0
// Which engine the browser is and whether it runs on Android, for the few choices that hang on one.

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

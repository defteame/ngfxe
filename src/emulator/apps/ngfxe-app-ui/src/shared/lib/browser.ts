// SPDX-License-Identifier: MPL-2.0
// Which engine the browser is, for the few choices that hang on one.

/** Whether the browser is Chromium (Chrome, Edge, WebView2): from its client hints' brands, which no other engine
 *  gives, else its user agent's `Chrome/` (iOS's Chrome and Edge are WebKit and say `CriOS` and `EdgiOS`). */
export function chromiumBrowser(
  n: Pick<Navigator, "userAgent"> & { userAgentData?: { brands?: readonly { brand: string }[] } } = navigator,
): boolean {
  const brands = n.userAgentData?.brands;
  if (brands) return brands.some((b) => b.brand === "Chromium");
  return /\bChrom(e|ium)\/\d/.test(n.userAgent);
}

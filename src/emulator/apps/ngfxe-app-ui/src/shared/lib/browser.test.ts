// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { chromiumBrowser } from "./browser";

describe("the browser's engine", () => {
  it("is Chromium by its brands, else by its user agent; an iPhone's Chrome is WebKit", () => {
    const chromium = (userAgent: string, ...brands: string[]) =>
      chromiumBrowser(
        brands.length > 0
          ? { userAgent, userAgentData: { brands: brands.map((brand) => ({ brand })) } }
          : { userAgent },
      );
    expect(chromium("", "Not=A?Brand", "Chromium", "Microsoft Edge")).toBe(true);
    expect(chromium("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0")).toBe(
      true,
    );
    const iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)";
    expect(chromium(`${iphone} Version/18.6 Mobile/15E148 Safari/604.1`)).toBe(false);
    expect(chromium(`${iphone} CriOS/140.0.0.0 Mobile/15E148 Safari/604.1`)).toBe(false);
    expect(chromium("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0")).toBe(false);
  });
});

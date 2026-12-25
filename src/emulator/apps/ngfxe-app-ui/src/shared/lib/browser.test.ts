// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { androidBrowser, chromiumBrowser } from "./browser";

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

describe("the browser's system", () => {
  it("is Android by its client hints, its user agent or its platform, a computer's pages asked for or not", () => {
    const linux = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0";
    const phone = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile";
    const android = (userAgent: string, platform: string, hint?: string) =>
      androidBrowser({ userAgent, platform, ...(hint === undefined ? {} : { userAgentData: { platform: hint } }) });
    expect(android(phone, "Linux armv81", "Android")).toBe(true);
    expect(android(phone, "")).toBe(true);
    expect(android(linux, "Linux armv81", "Linux")).toBe(true);
    expect(android(linux, "Linux x86_64", "Linux")).toBe(false);
    expect(android(linux.replace("X11; Linux x86_64", "Windows NT 10.0; Win64; x64"), "Win32", "Windows")).toBe(false);
    expect(android(linux.replace("X11; Linux x86_64", "Macintosh; Intel Mac OS X 10_15_7"), "MacIntel")).toBe(false);
  });
});

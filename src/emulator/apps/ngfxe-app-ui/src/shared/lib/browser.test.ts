// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { androidBrowser, appleBrowser, chromiumBrowser, firefoxBrowser } from "./browser";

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

  it("is a Mac's Safari or an iPhone's or iPad's browser by its user agent and touch points, or neither", () => {
    const apple = (userAgent: string, maxTouchPoints: number) => appleBrowser({ userAgent, maxTouchPoints });
    const webkit = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
    const mac = `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${webkit}`;
    const iphone = `Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) ${webkit}`;
    expect(apple(`${mac} Version/18.6 Safari/605.1.15`, 0)).toBe("safari");
    // an app's web view
    expect(apple(mac, 0)).toBe("safari");
    // an iPad, or an iPhone that asks for a computer's pages
    expect(apple(`${mac} Version/18.6 Safari/605.1.15`, 5)).toBe("ios");
    for (const name of ["Version/18.6", "CriOS/140.0.0.0", "FxiOS/140.0", "EdgiOS/140.0.0.0"]) {
      expect(apple(`${iphone} ${name} Mobile/15E148 Safari/604.1`, 5)).toBe("ios");
    }
    expect(apple(iphone.replaceAll("iPhone", "iPad"), 5)).toBe("ios");
    const chrome = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
    expect(apple(`Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) ${chrome}`, 0)).toBe(null);
    expect(apple(`Mozilla/5.0 (Linux; Android 10; K) ${chrome}`, 5)).toBe(null);
    expect(apple("Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0", 0)).toBe(null);
    expect(apple(`Mozilla/5.0 (X11; Linux x86_64) ${webkit} Version/18.0 Safari/605.1.15`, 0)).toBe(null);
  });

  it("is Firefox on a computer by its user agent, not on Android and not on an iPhone", () => {
    const firefox = (system: string, platform: string) =>
      firefoxBrowser({ userAgent: `Mozilla/5.0 (${system}; rv:153.0) Gecko/20100101 Firefox/153.0`, platform });
    expect(firefox("Windows NT 10.0; Win64; x64", "Win32")).toBe(true);
    expect(firefox("Macintosh; Intel Mac OS X 10.15", "MacIntel")).toBe(true);
    expect(firefox("X11; Linux x86_64", "Linux x86_64")).toBe(true);
    expect(firefox("X11; Linux aarch64", "Linux aarch64")).toBe(true);
    expect(firefox("Android 16; Mobile", "Linux armv81")).toBe(false);
    // a computer's pages asked for on a phone
    expect(firefox("X11; Linux x86_64", "Linux armv81")).toBe(false);
    const other = (userAgent: string, platform: string) => firefoxBrowser({ userAgent, platform });
    const iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)";
    expect(other(`${iphone} FxiOS/153.0 Mobile/15E148 Safari/604.1`, "iPhone")).toBe(false);
    const chrome = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
    expect(other(`Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${chrome}`, "Win32")).toBe(false);
  });
});

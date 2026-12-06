// SPDX-License-Identifier: MPL-2.0
import { afterEach, describe, expect, it } from "vitest";

import { appHeight, iosHomeScreenApp, keepAppHeight } from "./appHeight";

afterEach(() => {
  document.documentElement.style.removeProperty("--app-h");
});

describe("the app's height", () => {
  it("is the dynamic viewport's in a browser, and in any app but iOS's home-screen one", () => {
    expect(appHeight({ iosApp: false, screen: { width: 393, height: 852 }, landscape: false })).toBe("100dvh");
    // a screen that says nothing: the viewport's
    expect(appHeight({ iosApp: true, screen: { width: 0, height: 0 }, landscape: false })).toBe("100dvh");
  });

  it("is the screen's own height in iOS's home-screen app: its long side upright, its short side turned", () => {
    expect(appHeight({ iosApp: true, screen: { width: 393, height: 852 }, landscape: false })).toBe("852px");
    expect(appHeight({ iosApp: true, screen: { width: 393, height: 852 }, landscape: true })).toBe("393px");
    // whichever way the screen reports itself
    expect(appHeight({ iosApp: true, screen: { width: 852, height: 393 }, landscape: false })).toBe("852px");
  });

  it("knows iOS's home-screen app by iOS's own word", () => {
    expect(iosHomeScreenApp({ standalone: true } as unknown as Navigator)).toBe(true);
    expect(iosHomeScreenApp({ standalone: false } as unknown as Navigator)).toBe(false);
    expect(iosHomeScreenApp({} as Navigator)).toBe(false);
  });

  it("is kept on the page's root, again at a resize", () => {
    const off = keepAppHeight(window);
    expect(document.documentElement.style.getPropertyValue("--app-h")).toBe("100dvh");
    Object.defineProperty(window.navigator, "standalone", { configurable: true, value: true });
    Object.defineProperty(window.screen, "width", { configurable: true, value: 393 });
    Object.defineProperty(window.screen, "height", { configurable: true, value: 852 });
    window.dispatchEvent(new Event("resize"));
    expect(["852px", "393px"]).toContain(document.documentElement.style.getPropertyValue("--app-h"));
    off();
    Object.defineProperty(window.navigator, "standalone", { configurable: true, value: undefined });
  });
});

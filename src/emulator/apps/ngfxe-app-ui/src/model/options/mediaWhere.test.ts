// SPDX-License-Identifier: MPL-2.0
// Where a blocked camera or microphone is allowed, by browser: iOS's other browser apps (Chrome, Edge, Firefox…), told
// apart by their user agents, name the app in iOS Settings and the site in the app; Safari and the rest name the site's
// settings. A refusal at once with no prompt is marked as given without asking.

import { describe, expect, it } from "vitest";

import { UNASKED_MS, allowWhere, blockedBody, iosBrowser, markUnasked, wasUnasked } from "./mediaWhere";

const UA = {
  chromeIos:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1",
  edgeIos:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 EdgiOS/131.2903.68 Mobile/15E148 Safari/605.1.15",
  firefoxIos:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/133.0 Mobile/15E148 Safari/605.1.15",
  safariIphone:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1",
  // iPadOS's Safari says it is a Mac's; only its touch points tell
  safariIpad:
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15",
  appView:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148",
  chromeWindows:
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
  chromeAndroid:
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
  firefoxWindows: "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0",
} as const;

describe("where a blocked camera or microphone is allowed", () => {
  it("tells iOS's other browser apps from Safari, and both from every browser elsewhere", () => {
    expect(iosBrowser(UA.chromeIos, 5)).toEqual({ kind: "app", name: "Chrome" });
    expect(iosBrowser(UA.edgeIos, 5)).toEqual({ kind: "app", name: "Edge" });
    expect(iosBrowser(UA.firefoxIos, 5)).toEqual({ kind: "app", name: "Firefox" });
    expect(iosBrowser(UA.safariIphone, 5)).toEqual({ kind: "safari" });
    expect(iosBrowser(UA.safariIpad, 5)).toEqual({ kind: "safari" });
    // an app's own view: no Safari's words, no name
    expect(iosBrowser(UA.appView, 5)).toEqual({ kind: "app", name: null });
    // a Mac's Safari (no touch), and the browsers of Windows and Android: none of iOS's
    expect(iosBrowser(UA.safariIpad, 0)).toBeNull();
    expect(iosBrowser(UA.chromeWindows, 0)).toBeNull();
    expect(iosBrowser(UA.chromeAndroid, 5)).toBeNull();
    expect(iosBrowser(UA.firefoxWindows, 0)).toBeNull();
  });

  it("names the app in iOS Settings and the site in the app, Chrome's place said; the site's settings elsewhere", () => {
    expect(allowWhere("Camera", { kind: "app", name: "Chrome" })).toBe(
      "allow Camera for Chrome in iOS Settings › Chrome, and for this site in Chrome (ⓘ by the address › Permissions)",
    );
    expect(allowWhere("Microphone", { kind: "app", name: "Edge" })).toBe(
      "allow Microphone for Edge in iOS Settings › Edge, and for this site in Edge's settings",
    );
    expect(allowWhere("Camera", { kind: "app", name: null })).toBe(
      "allow Camera for this app in iOS Settings, and for this site in the app's settings",
    );
    expect(allowWhere("Camera", { kind: "safari" })).toBe("allow it in site settings");
    expect(allowWhere("Camera", null)).toBe("allow it in site settings");
  });

  it("says the bar's words: as before for Safari and a computer's browser; a refusal without asking said, with its count", () => {
    const chrome = { kind: "app", name: "Chrome" } as const;
    expect(blockedBody("Camera", chrome, 0)).toBe(
      "Allow Camera for Chrome in iOS Settings › Chrome, and for this site in Chrome (ⓘ by the address › Permissions), then Ask again.",
    );
    expect(blockedBody("Microphone", chrome, 1)).toBe(
      "Chrome refused without asking: allow Microphone for Chrome in iOS Settings › Chrome, and for this site in Chrome (ⓘ by the address › Permissions), then Ask again.",
    );
    expect(blockedBody("Camera", chrome, 3)).toMatch(/^Chrome refused without asking \(3 times\): /);
    expect(blockedBody("Camera", { kind: "app", name: null }, 1)).toMatch(/^This app refused without asking: /);
    // Safari's and a computer's browser's words as they were; their refusal without asking said too
    expect(blockedBody("Camera", { kind: "safari" }, 0)).toBe("Allow it in site settings, then Ask again.");
    expect(blockedBody("Camera", null, 0)).toBe("Allow it in site settings, then Ask again.");
    expect(blockedBody("Camera", { kind: "safari" }, 1)).toBe(
      "Safari refused without asking: allow it in site settings, then Ask again.",
    );
    expect(blockedBody("Camera", null, 2)).toBe(
      "The browser refused without asking (2 times): allow it in site settings, then Ask again.",
    );
  });

  it("marks a refusal given at once with no prompt as given without asking; not one slower, after a prompt, or another error", () => {
    const refused = () => new DOMException("denied", "NotAllowedError");
    expect(wasUnasked(markUnasked(refused(), 12, false))).toBe(true);
    expect(wasUnasked(markUnasked(refused(), UNASKED_MS - 1, false))).toBe(true);
    // a person answered a prompt: slower, or the page left for it
    expect(wasUnasked(markUnasked(refused(), UNASKED_MS, false))).toBe(false);
    expect(wasUnasked(markUnasked(refused(), 12, true))).toBe(false);
    // no camera, a busy one: not a refusal
    expect(wasUnasked(markUnasked(new DOMException("none", "NotFoundError"), 12, false))).toBe(false);
    expect(wasUnasked(markUnasked(new DOMException("busy", "NotReadableError"), 12, false))).toBe(false);
    // the error itself goes on, its name kept
    const e = refused();
    expect(markUnasked(e, 1, false)).toBe(e);
    expect(e.name).toBe("NotAllowedError");
    expect(wasUnasked(new DOMException("denied", "NotAllowedError"))).toBe(false);
    expect(wasUnasked(null)).toBe(false);
  });
});

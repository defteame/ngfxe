// SPDX-License-Identifier: MPL-2.0
// The privacy notice's words for each host, whole (Privacy's) and in one sentence (Home's), and the notice's version.

import { describe, expect, it } from "vitest";

import {
  inBrowser,
  NOTICE_VERSION,
  noticeText,
  privacyNotice,
  RUNS_IN_BROWSER,
  RUNS_ON_COMPUTER,
  RUNS_ON_DEVICE,
  shortNotice,
} from "./notice";

/** A notice's sentences. */
const sentences = (t: string) => t.split(/(?<=\.) /).length;

describe("the privacy notice", () => {
  it("says in a browser with ngfxe's gateway that ngfxe runs there, what stays, and what uses a server", () => {
    const web = privacyNotice("web", true);
    expect(web.lead).toBe("ngfxe runs entirely in this browser:");
    expect(noticeText(web)).toBe(
      "ngfxe runs entirely in this browser: your phones, their data and the phone network stay here. A " +
        "server is used only for the phone's internet (ngfxe's gateway), flash image downloads and anonymous counts " +
        "you turn on.",
    );
    expect(sentences(noticeText(web))).toBe(2);
    expect(shortNotice("web", true)).toBe(
      "ngfxe runs entirely in this browser; a server is used only for the phone's internet, flash image downloads " +
        "and anonymous counts you turn on.",
    );
    expect(shortNotice("web", true).startsWith(RUNS_IN_BROWSER)).toBe(true);
  });

  it("says nothing of a gateway where there is none, nor of counts: the flash images alone use a server", () => {
    const local = privacyNotice("local", false);
    expect(noticeText(local)).toBe(
      "ngfxe runs entirely in this browser: your phones, their data and the phone network stay here. A " +
        "server is used only for flash image downloads.",
    );
    expect(shortNotice("local", false)).toBe(
      "ngfxe runs entirely in this browser; a server is used only for flash image downloads.",
    );
    expect(noticeText(local)).not.toMatch(/gateway|counts/);
    expect(shortNotice("local", false)).not.toMatch(/gateway|internet|counts/);
  });

  it("says in Home's one sentence only what the page can send: the counts where it offers them, the internet where it has the gateway", () => {
    expect(shortNotice("web", true)).toBe(
      "ngfxe runs entirely in this browser; a server is used only for the phone's internet, flash image downloads " +
        "and anonymous counts you turn on.",
    );
    expect(shortNotice("web", false)).toBe(
      "ngfxe runs entirely in this browser; a server is used only for the phone's internet and flash image downloads.",
    );
    expect(shortNotice("local", true)).toBe(
      "ngfxe runs entirely in this browser; a server is used only for flash image downloads and anonymous counts you " +
        "turn on.",
    );
    expect(shortNotice("local", false)).toBe(
      "ngfxe runs entirely in this browser; a server is used only for flash image downloads.",
    );
  });

  it("says the desktop app's own: the phone's internet its own connection, GitHub and a registry turned on alone", () => {
    const desktop = privacyNotice("desktop", false);
    expect(desktop.lead).toBe(`${RUNS_ON_COMPUTER}:`);
    expect(noticeText(desktop)).toBe(
      "ngfxe runs on this computer: your phones, their data and the phone network stay here, and the phone's " +
        "internet uses your own connection. Otherwise the app contacts only GitHub, for new versions, and a flash " +
        "image registry you turn on.",
    );
    expect(sentences(noticeText(desktop))).toBe(2);
    expect(noticeText(desktop)).not.toMatch(/gateway|browser|counts/);
  });

  it("says the Android app's own over either core: nothing of a browser it runs in, a computer or GitHub", () => {
    const links =
      "Links open in your browser. The app shows no page but its own, so Google's check of addresses (Safe Browsing) " +
      "is off in it.";
    const app = privacyNotice("android", false);
    expect(app.lead).toBe(`${RUNS_ON_DEVICE}:`);
    expect(noticeText(app)).toBe(
      "ngfxe runs on this device: your phones, their data and the phone network stay here, and the phone's internet " +
        `uses your own connection. Otherwise the app contacts only a flash image registry you turn on. ${links}`,
    );
    expect(noticeText(privacyNotice("android-page", false))).toBe(
      "ngfxe runs on this device: your phones, their data and the phone network stay here. A server is used only for " +
        `flash image downloads. ${links}`,
    );
    for (const place of ["android", "android-page"] as const) {
      expect(noticeText(privacyNotice(place, false))).not.toMatch(/computer|GitHub|gateway|counts|in this browser/);
      expect(inBrowser(place)).toBe(false);
    }
  });

  it("is version 3: the notice that names what uses a server", () => {
    // the counts named where they are offered alone
    expect(noticeText(privacyNotice("web", true))).toContain("anonymous counts you turn on");
    expect(NOTICE_VERSION).toBe(3);
  });

  it("says whole only what the page can send, as its one sentence does: no counts where none are offered", () => {
    // ngfxe's gateway at another address: the phone's internet through it, no counts
    expect(noticeText(privacyNotice("web", false))).toBe(
      "ngfxe runs entirely in this browser: your phones, their data and the phone network stay here. A server is " +
        "used only for the phone's internet (ngfxe's gateway) and flash image downloads.",
    );
    // counts offered without the gateway (no page does so today): named all the same
    expect(noticeText(privacyNotice("local", true))).toBe(
      "ngfxe runs entirely in this browser: your phones, their data and the phone network stay here. A server is " +
        "used only for flash image downloads and anonymous counts you turn on.",
    );
    // the desktop app sends none
    expect(noticeText(privacyNotice("desktop", true))).not.toMatch(/counts/);
  });
});

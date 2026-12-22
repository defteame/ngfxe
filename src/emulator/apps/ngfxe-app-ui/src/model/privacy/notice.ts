// SPDX-License-Identifier: MPL-2.0
// What leaves a person's machine, in a sentence or two: the one source of the privacy notice (Home, and once the
// phone's view in a browser that never saw it there) and of Privacy's dialog, so they never disagree. Each host has its
// own, true of the code:
// - a browser whose page names ngfxe's gateway: the emulator runs in the page (the core in a worker, the DSP, the
//   factory), and so does the phone network (cell, calls, text and multimedia messages, settings over the air, the
//   operator's pages: `ngfxe-vnet`, `ngfxe-ipnet`); what a person makes stays in the browser's storage, never uploaded.
//   A server is asked for the phone's internet beyond the operator's pages (the gateway,
//   `src/hosting/apps/ngfxe-gateway`), for flash images a person downloads (the registry the environment names: GETs
//   only), and for the anonymous counts while turned on where the page offers them (`model/counts/counts.ts`, sent
//   beside the gateway; `./place.ts`'s `countsOffered`, the one test every text asks); besides
//   the page's own files and an access code's cookie where the site has one;
// - a browser whose page names no gateway: the same, the phone's internet reaching the operator's pages alone, no
//   counts;
// - the desktop app: the emulator native, its phones in its folders, the phone network its own, the phone's internet
//   straight out through the computer's connection; it asks GitHub's releases for a newer version (anonymously: name
//   and version; `ngfxe-update`; the theme menu turns it off) and a registry only where the person turned one on; no
//   counts;
// - the Android app: over its native core as the desktop app, but that it asks for no newer version; over the page's own
//   core as a browser whose page names no gateway. In both its web view shows the app's own page alone and a link opens
//   in the person's browser (`ngfxe-android`'s `Addresses`), so Google's Safe Browsing, which looks an address up with
//   Google before a page is shown, has nothing to look up and is off.

/** The notice's title, and Privacy's. */
export const PRIVACY_TITLE = "Privacy";

/** The notice's version, raised whenever what it says changes, so a browser that saw it is shown it once more (where it
 *  was seen is kept by version). 3: the notice that names what uses a server. */
export const NOTICE_VERSION = 3;

export const RUNS_IN_BROWSER = "ngfxe runs entirely in this browser";

export const RUNS_ON_COMPUTER = "ngfxe runs on this computer";

export const RUNS_ON_DEVICE = "ngfxe runs on this device";

/** What stays, where the core is in the page: the words after the lead. */
const STAYS = "your phones, their data and the phone network stay here.";

/** What uses a server in a browser, as the page can send it: the phone's internet where it names ngfxe's gateway
 *  (`gateway`: how the whole notice names it), flash image downloads always, the anonymous counts where it offers
 *  them (`counts`); "a, b and c". */
function serverUses(place: "web" | "local", counts: boolean, gateway: string): string {
  const uses = [
    ...(place === "web" ? [`the phone's internet${gateway}`] : []),
    "flash image downloads",
    ...(counts ? ["anonymous counts you turn on"] : []),
  ];
  const last = uses.pop() ?? "";
  return uses.length === 0 ? last : `${uses.join(", ")} and ${last}`;
}

/** The desktop app's words after the lead: what stays, and what goes over the network. */
const DESKTOP =
  "your phones, their data and the phone network stay here, and the phone's internet uses your own connection. " +
  "Otherwise the app contacts only GitHub, for new versions, and a flash image registry you turn on.";

/** The Android app's words after the lead, over its native core. */
const ANDROID =
  "your phones, their data and the phone network stay here, and the phone's internet uses your own connection. " +
  "Otherwise the app contacts only a flash image registry you turn on.";

/** Why the Android app asks Google about no address, over either core. */
const ANDROID_LINKS =
  "Links open in your browser. The app shows no page but its own, so Google's check of addresses (Safe Browsing) is " +
  "off in it.";

/** Where the app runs, for its notice: a browser with ngfxe's gateway, one with no gateway (a local build), the desktop
 *  app, or the Android app over its native core or over the page's own (`android-page`). The apps have no notice on
 *  Home, only Privacy. */
export type PrivacyPlace = "web" | "desktop" | "local" | "android" | "android-page";

/** Whether `place` is a browser: Home and a phone's view show the notice there. */
export const inBrowser = (place: PrivacyPlace): place is "web" | "local" => place === "web" || place === "local";

/** A notice: its lead (shown stronger) and the rest. */
export interface Notice {
  lead: string;
  rest: string;
}

/** The notice for a host; in a browser, naming the counts where the page can send them (`counts`: `countsOffered`). */
export function privacyNotice(place: PrivacyPlace, counts: boolean): Notice {
  if (place === "desktop") return { lead: `${RUNS_ON_COMPUTER}:`, rest: DESKTOP };
  if (place === "android") return { lead: `${RUNS_ON_DEVICE}:`, rest: `${ANDROID} ${ANDROID_LINKS}` };
  if (place === "android-page") {
    const uses = serverUses("local", counts, "");
    return { lead: `${RUNS_ON_DEVICE}:`, rest: `${STAYS} A server is used only for ${uses}. ${ANDROID_LINKS}` };
  }
  return {
    lead: `${RUNS_IN_BROWSER}:`,
    rest: `${STAYS} A server is used only for ${serverUses(place, counts, " (ngfxe's gateway)")}.`,
  };
}

/** A browser's notice in one sentence (Home's): where it runs, then what uses a server, as the page can send it: the
 *  phone's internet where it names ngfxe's gateway (`place` "web"), flash image downloads always, and the anonymous
 *  counts where it offers them (`counts`: the Settings menu's *Share anonymous counts*). */
export function shortNotice(place: "web" | "local", counts: boolean): string {
  return `${RUNS_IN_BROWSER}; a server is used only for ${serverUses(place, counts, "")}.`;
}

export function noticeText(n: Notice): string {
  return [n.lead, n.rest].filter((t) => t !== "").join(" ");
}

// SPDX-License-Identifier: MPL-2.0
// The phone's internet options in the page's words. The operator's own internet (pages, multimedia messages, settings
// over the air, push-to-talk) comes with the emulated operator network; *Enable internet* adds the internet beyond it
// (`--net internet=host`): through ngfxe's gateway in a browser, through this computer in the desktop app. What the
// core says itself (its notices, `unavailable`, the status's `through`) is not repeated here.

import { formatSize } from "@ngfxe/ui-kit/format";

import type { ContentChoice, Face, InternetView, PhoneCommand, PhoneOptions } from "../../core/types";
import { where } from "../library/words";

/** The operator network option (`network`): a cell and the operator's services. */
export const NETWORK = "Emulate operator network";

export const NETWORK_NOTE = "Includes the operator's services";

/** The internet option (`internet_host`): the internet beyond the operator. */
export const INTERNET = "Enable internet";

/** Under *Enable internet* in a browser whose page names ngfxe's gateway. */
export const THROUGH_GATEWAY = "Through ngfxe's gateway";

/** Under *Enable internet* in the desktop app and in the Android app. */
export const THROUGH_HOST = `Direct, through ${where(true).here}`;

/** Why *Enable internet* is off without the operator network. */
export const NEEDS_NETWORK = "Needs the operator network";

/** The gateway's page conversion option (`internet_content`). */
export const CONTENT = "Convert pages to be viewable on the phone";

/** Under it while *Enable internet* is off: it still acts on the operator's own sample of the web (`sample.operator`,
 *  linked from the operator's About page), which the gateway converts or serves as is by the same choice. */
export const CONTENT_SAMPLE_ONLY = "Without Enable internet, this applies to the operator's Sample of the web only.";

/** Under it on a phone whose browser shows a page it has opened before without asking for it again (the face's
 *  `cache_menu`, in the phone's own words). */
export const keptPages = (menu: string) =>
  `Pages opened before stay as they were until you clear them on the phone: ${menu}.`;

/** Its two values (the core's `adapted` and `served`). */
export const CONTENT_WORDS: Record<ContentChoice, string> = {
  adapted: "On",
  served: "Off (bypass)",
};

/** The operator's push-to-talk service (`--net poc=on`): its settings over the air carry the client's, and the operator
 *  answers with its own test peers. */
export const POC = "Push-to-talk service";

/** Its help, behind the row's ⓘ. */
export const POC_NOTE =
  "On the phone, open Push to talk and choose Switch PTT on. In every group you join, the service plays back what " +
  "you say and a test caller talks to you.";

/** The phone's direct connections (`--net relay=on`): those past the operator's gateway, a Java app's own above all,
 *  carried to the internet by the host. */
export const RELAY = "Allow direct connections";

/** Under it. An `https://` site is the phone's own secure connection, which the operator's proxy passes on; a browser
 *  whose settings name no proxy opens each site itself, its pages not converted. */
export const RELAY_NOTE =
  "Java apps' sockets and datagrams, https:// sites, and a browser set up without the operator's proxy";

/** Their limits, behind the row's ⓘ: in the desktop app… */
export const RELAY_LIMITS = "Public internet only, no mail port; up to 4 at once, 1 MB each way.";

/** … and in a browser, through ngfxe's gateway. */
export const RELAY_LIMITS_GATEWAY = "Through ngfxe's gateway: the public internet only, no mail port; up to 4 at once.";

/** *Enable internet*'s line and the direct connections' limits for the page's host: through ngfxe's gateway where the
 *  environment names one (`server`), else through this computer. */
export function internetWords(server: boolean): { through: string; relayLimits: string } {
  return server
    ? { through: THROUGH_GATEWAY, relayLimits: RELAY_LIMITS_GATEWAY }
    : { through: THROUGH_HOST, relayLimits: RELAY_LIMITS };
}

/** What a settings command asks for: one kind, or all (the core's `SettingsKind`). */
export type SettingsKind = Extract<PhoneCommand, { cmd: "settings" }>["what"];

/** The commands that have the operator send its settings again, in the Phone menu's order. */
export const SEND: Record<SettingsKind, string> = {
  internet: "Send internet settings",
  mms: "Send multimedia settings",
  ptt: "Send PTT settings",
  mail: "Send e-mail settings",
  sync: "Send Sync settings",
  all: "Send all settings",
};

/** Under *Enable internet* while it is on: the phone browses only with the operator's settings saved, which the network
 *  sends a new phone once, when it is first on the network (`ngfxe_vnet::ota`), and again on *Send internet
 *  settings*. */
export const INTERNET_SETTINGS_NOTE = `To browse, save the operator's settings on the phone when they arrive at its first start, or use ${SEND.internet}.`;

/** Whether a phone with these keys has push to talk: it has where there is a key for it. */
export function hasPtt(keys: readonly string[]): boolean {
  return keys.includes("ptt");
}

/** Whether the phone's push to talk is on: a push-to-talk key, and the operator's service on. */
export function pttOn(keys: readonly string[], o: Pick<PhoneOptions, "network" | "poc">): boolean {
  return hasPtt(keys) && o.network && o.poc;
}

/** The settings commands offered: none on a phone without packet data; else the internet's, the multimedia messages'
 *  on a phone that has them, push-to-talk's on one with push to talk, the e-mail and Sync programs' on one that takes
 *  them, and all at once where there is more than one. */
export function settingsOffered(
  face: Pick<Face, "names" | "abilities">,
  o: Pick<PhoneOptions, "network" | "poc">,
): SettingsKind[] {
  if (!face.abilities.packet_data) return [];
  const kinds: SettingsKind[] = ["internet"];
  if (face.abilities.multimedia) kinds.push("mms");
  if (pttOn(face.names, o)) kinds.push("ptt");
  if (face.abilities.mail === "sent") kinds.push("mail");
  if (face.abilities.sync === "sent") kinds.push("sync");
  return kinds.length > 1 ? [...kinds, "all"] : kinds;
}

/** The internet status line (`3 requests, 11.2 KB through this computer`), then the last error. */
export function statusLine(v: InternetView): string {
  const n = v.requests;
  let s = `${n} request${n === 1 ? "" : "s"}, ${formatSize(v.octets)} through ${v.through}`;
  if (v.last_error) s += `; error: ${v.last_error}`;
  return s;
}

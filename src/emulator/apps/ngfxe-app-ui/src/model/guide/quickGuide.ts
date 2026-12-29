// SPDX-License-Identifier: MPL-2.0
// The quick guide's words (`../../features/guide/GuideDialog.tsx`): what ngfxe is, what it needs, how a phone starts,
// the DSP, the operator's network, Java apps, keeping your work and the keys, then where to read more. The one source
// of them; each sentence true of the code it names:
// - the phones and those with the DSP's stand-in from the factory's table (`Support`: a model whose revisions run, a
//   build whose DSP offer has `hle`), so a new phone joins the guide with its row;
// - the controls by their own words where the page keeps them (the network's options and settings commands,
//   `../options/internet.ts`; *From the phone*, `../messages/services.ts`; the offer over the air,
//   `../messages/ota.ts`);
// - the keyboard map's key as the core's shortcuts give it (the web's own in a browser), and the palette's; under a
//   finger alone (no keyboard is likely) the keys' part names no key or keyboard tool;
// - where the phones are kept by host: this browser, the desktop app's folder, or the Android app.
// The settings' sentence is the guide's (`docs/guide/running-ngfxe.md`, *Calls and messages*). The guide and the
// phones' page it links to are the repository's (`GUIDE_URL`, `PHONES_URL`).

import { REPOSITORY } from "@ngfxe/brand/project";
import { EARLY_TITLE, EARLY_WORDS } from "../early/words";

import type { Host } from "../../core/env";
import type { ShortcutInfo, Support } from "../../core/types";
import { shortcutOf } from "../input/shortcuts";
import { EXPORT_ALL, EXPORT_INSTANCE, FILES_TITLE } from "../files/words";
import { ALL_PHONES } from "../home/words";
import { SERVICES_TITLE } from "../messages/services";
import { OTA_OFFER } from "../messages/ota";
import { NOTICES_TITLE } from "../notices/recent";
import { CONTENT, INTERNET, NETWORK, RELAY, SEND } from "../options/internet";

/** The guide's title: the Help menu's item, the palette's and the dialog's. */
export const GUIDE_TITLE = "Quick guide";

/** What else finds it in the palette. */
export const GUIDE_KEYWORDS: readonly string[] = ["help", "how to", "getting started", "firmware", "what works"];

/** The bars' link to it, its word (its name is the title). */
export const GUIDE_WORD = "Guide";

/** The line under its title, one line on a phone's window (360 px). */
export const GUIDE_DESCRIPTION = "What ngfxe is and how to use it.";

/** The guide in the repository: running ngfxe. */
export const GUIDE_URL = `${REPOSITORY}/blob/main/docs/guide/running-ngfxe.md`;

/** What each phone supports, feature by feature. */
export const PHONES_URL = `${REPOSITORY}/blob/main/docs/reference/phones.md`;

/** A run of a paragraph's words: plain words, a control's name (shown apart from them), or a link. */
export type Run = string | { ui: string } | { link: string; href: string };

/** A part of the guide: its id, its head and its paragraphs. */
export interface GuidePart {
  id: string;
  title: string;
  paragraphs: readonly (readonly Run[])[];
}

/** What the guide reads of the app: the phones it runs, those with the stand-in, the host, the keys. */
export interface GuideFacts {
  /** The models whose hardware runs, by name (`Nokia 6220`). */
  phones: readonly string[];
  /** Those of them whose builds offer the DSP's stand-in. */
  standIn: readonly string[];
  /** Where the page runs: the desktop app (its phones in its folder), the Android app, or a browser. */
  place: Host;
  /** Whether a phone's own files can be saved here (*Phone content*). */
  files: boolean;
  /** Whether flash images are built here from firmware files. */
  builds: boolean;
  /** The keyboard map's shortcut, none where it has none of its own (or shares the palette's). */
  keymapKey: string | null;
  /** The palette's key (`Ctrl+K`, `⌘K`). */
  paletteKey: string;
  /** A finger alone: no keyboard is likely, so no key is named. */
  finger: boolean;
}

/** The facts from the factory's table, the core's shortcuts, the host and the palette's key. */
export function guideFacts(
  support: Support | null,
  shortcuts: readonly ShortcutInfo[],
  place: Host,
  paletteKey: string,
  finger = false,
  files = true,
  builds = true,
): GuideFacts {
  const running = (support?.models ?? []).filter((m) => m.revisions.some((r) => r.runs));
  const key = shortcutOf(shortcuts, "keymap") ?? null;
  return {
    phones: running.map((m) => m.model),
    standIn: running.filter((m) => m.builds.some((b) => b.dsp.includes("hle"))).map((m) => m.model),
    place,
    files,
    builds,
    keymapKey: key === paletteKey ? null : key,
    paletteKey,
    finger,
  };
}

/** Names in a line: `a`, `a and b`, `a, b and c`. */
export function inLine(names: readonly string[]): string {
  if (names.length <= 1) return names.join("");
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1) ?? ""}`;
}

const ui = (name: string): Run => ({ ui: name });

/** The guide, part by part. */
export function quickGuide(f: GuideFacts): GuidePart[] {
  return [
    {
      id: "what",
      title: "What ngfxe is",
      paragraphs: [
        [
          "ngfxe runs a Nokia phone's own firmware, unmodified, on emulated hardware. The operator's network is " +
            "emulated too, so the phone can call, send messages and go online.",
        ],
        ...(f.place === "android" ? [[`${EARLY_TITLE} ${EARLY_WORDS}`]] : []),
      ],
    },
    {
      id: "needs",
      title: "What you need",
      paragraphs: [
        [
          f.builds
            ? "Your own firmware: Nokia's Phoenix data package installer (.exe), which ngfxe opens but never runs or " +
              "installs, or the package's files unpacked. Or a ready-made flash image, where a registry offers one."
            : "The phone's flash image: a ready-made one, where a registry offers it, or one you have. The desktop app " +
              "and the web app build them from Nokia's own firmware files; this app doesn't yet.",
        ],
        ...(f.phones.length === 0 ? [] : [[`The phones it runs: ${inLine(f.phones)}.`]]),
      ],
    },
    {
      id: "start",
      title: "Starting a phone",
      paragraphs: [
        [
          "In ",
          ui(ALL_PHONES),
          ", under ",
          ui("Start new"),
          ...(f.builds
            ? [
                ", choose the phone. Its page builds a flash image from your firmware (",
                ui("New from firmware files"),
                ") or lists the ones you have or can download (",
                ui("New from flash image"),
                "). ",
              ]
            : [", choose the phone. Its page lists the flash images you have or can download. "]),
          ui("Start"),
          " asks the new phone's name and configuration, then switches it on. It is kept under ",
          ui("Phone instances"),
          ".",
        ],
      ],
    },
    {
      id: "dsp",
      title: "The DSP",
      paragraphs: [
        [
          "The DSP, the phone's second processor, does its sound, speech and radio. ngfxe runs the DSP's own code " +
            "in full (LLE) by default.",
          ...(f.standIn.length === 0
            ? []
            : [
                ` On the ${inLine(f.standIn)} a faster stand-in (HLE) can replace it, for slower ${
                  f.place === "android" ? "devices" : "computers"
                }. It has no ` +
                  "speech codec: your microphone is heard only by the echo test, and the voice recorder records " +
                  "silence. Choose it under ",
                ui("DSP"),
                " in the phone's configuration.",
              ]),
          " A snapshot loads only with the DSP it was taken with.",
        ],
      ],
    },
    {
      id: "network",
      title: "Calls, messages and the internet",
      paragraphs: [
        [
          "With ",
          ui(NETWORK),
          " on, the phone calls and sends messages through the emulated operator. In Actions, ",
          ui(SERVICES_TITLE),
          " lists the numbers that answer, and the ",
          ui("Network"),
          " group has the network call the phone or send it a message.",
        ],
        [
          "Browsing, multimedia messages and e-mail need the operator's settings on the phone: the network sends " +
            "them once, soon after a phone's first start, and ",
          ui(SEND.all),
          " sends them again. Save them when the phone shows them.",
        ],
        [
          'After that, if E-mail says "Invalid file" or "Invalid application": set the phone\'s date to 2015, open ' +
            "E-mail, then set the date back. If it then says that its settings are incomplete, switch the phone off " +
            "and on. It is needed once.",
        ],
        [
          "The operator's own pages work with the network alone. Other sites need ",
          ui(INTERNET),
          `: in the web app they come through ngfxe's gateway, in the ${
            f.place === "android" ? "Android" : "desktop"
          } app through your own connection. `,
          ui(CONTENT),
          " rebuilds a page for the phone's browser; with it off, pages come as their sites serve them.",
        ],
      ],
    },
    {
      id: "java",
      title: "Java apps",
      paragraphs: [
        [
          "Most of the phones run Java games and apps, with their own Java. Install one over the air from its page " +
            "in the phone's browser, or offer your .jad and .jar on the operator's home page with ",
          ui(OTA_OFFER),
          ", in Actions. Or install the files directly: drop them on the page, or use ",
          ui("Install content…"),
          " in Actions. ",
          ui(RELAY),
          " lets an app open connections of its own.",
        ],
      ],
    },
    {
      id: "keep",
      title: "Keeping your work",
      paragraphs: [
        f.place === "desktop"
          ? [
              "Your phones are kept on this computer, in ngfxe's data folder. ",
              ui(`${EXPORT_INSTANCE}…`),
              ", in Actions, saves one as a file with its memory, settings and snapshots.",
            ]
          : [
              f.place === "android"
                ? "Your phones are kept in the app, and are deleted with it. "
                : "Your phones are kept in this browser, which may clear its storage. ",
              ui(`${EXPORT_INSTANCE}…`),
              ", in Actions, saves one as a file with its memory, settings and snapshots; ",
              ui("Import phone instance…"),
              ", in ",
              ui(ALL_PHONES),
              ", takes it back.",
            ],
        ...(f.files
          ? [
              [
                ui(FILES_TITLE),
                ` saves your photos, messages and other files to this ${f.place === "desktop" ? "computer" : "device"}; `,
                ui(EXPORT_ALL),
                " takes everything the phone holds.",
              ],
            ]
          : []),
        [
          "A snapshot saves the whole phone at one moment, to load later. ",
          ui("Settings › Storage…"),
          " shows what is kept here and its size.",
        ],
      ],
    },
    {
      id: "keys",
      title: "Keys",
      paragraphs: [
        f.finger
          ? ["Tap the phone's keys. ", ui("Keyboard map"), " shows which key does what."]
          : [
              "Click or tap the phone's keys, or use your keyboard. ",
              ui("Keyboard map"),
              f.keymapKey === null ? "" : ` (${f.keymapKey})`,
              " shows which key does what, and ",
              ui("Edit keyboard map…"),
              ` changes it. ${f.paletteKey} finds any command by its name; `,
              ui(NOTICES_TITLE),
              " there shows a notice again that went before you read it.",
            ],
      ],
    },
    {
      id: "more",
      title: "More",
      paragraphs: [
        [
          { link: "The guide", href: GUIDE_URL },
          " on GitHub has the rest: the firmware you bring, registries and PC tools. ",
          { link: "The phones' page", href: PHONES_URL },
          " says what works on each phone, feature by feature.",
        ],
      ],
    },
  ];
}

/** A part's words as plain text (a test's, a search's). */
export function partText(p: GuidePart): string {
  return p.paragraphs
    .map((para) => para.map((r) => (typeof r === "string" ? r : "ui" in r ? r.ui : r.link)).join(""))
    .join("\n");
}

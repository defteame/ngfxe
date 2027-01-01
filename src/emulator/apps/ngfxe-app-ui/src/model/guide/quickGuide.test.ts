// SPDX-License-Identifier: MPL-2.0
// The quick guide's words: its parts in order; the phones and the stand-in's from the factory's table (the web's
// generated one: its phones, the stand-in on the 6220 and the 6610i), so a new row joins them; the keys as the
// host gives them; where the phones are kept by host; the controls by their own words; links to the repository's guide
// and phones' page; plain words throughout.

import { beforeAll, describe, expect, it } from "vitest";

import { MockCore } from "@ngfxe/core/mock";

import { REPOSITORY } from "@ngfxe/brand/project";
import type { ShortcutInfo, Support } from "../../core/types";
import { DEMO_SUPPORT } from "../../core/mock";
import { SPEED_TITLE, SPEED_WORDS } from "../speed/words";
import { SERVICES_TITLE } from "../messages/services";
import { OTA_OFFER } from "../messages/ota";
import { CONTENT, INTERNET, NETWORK, RELAY, SEND } from "../options/internet";
import {
  GUIDE_URL,
  guideFacts,
  inLine,
  partText,
  PHONES_URL,
  quickGuide,
  type GuideFacts,
  type GuidePart,
} from "./quickGuide";

const WEB_KEYS: ShortcutInfo[] = [{ command: "keymap", keys: ["Alt+Shift+K"], what: "Keyboard map" }];

/** A part's text by its id. */
function text(parts: readonly GuidePart[], id: string): string {
  const p = parts.find((x) => x.id === id);
  if (p === undefined) throw new Error(`no part ${id}`);
  return partText(p);
}

/** The factory's table as the web core has it (the generated one), without the core's mock's own phone. */
let firmware: Support;
beforeAll(async () => {
  const t = await new MockCore({ macos: false }).firmware();
  firmware = { ...t, models: t.models.filter((m) => m.product !== "MOCK-1") };
});

const facts = (more: Partial<GuideFacts> = {}): GuideFacts => ({
  ...guideFacts(firmware, WEB_KEYS, "browser", "Ctrl+K"),
  ...more,
});

describe("the quick guide", () => {
  it("has its parts in order, each with words", () => {
    const parts = quickGuide(facts());
    expect(parts.map((p) => p.title)).toEqual([
      "What ngfxe is",
      "What you need",
      "Starting a phone",
      "The DSP",
      "Calls, messages and the internet",
      "Java apps",
      "Keeping your work",
      "Keys",
      "More",
    ]);
    for (const p of parts) expect(partText(p).length).toBeGreaterThan(40);
  });

  it("names the phones and the stand-in's from the factory's table", () => {
    const f = facts();
    expect(f.phones).toEqual([
      "Nokia 1100",
      "Nokia 1600",
      "Nokia 2300",
      "Nokia 3100",
      "Nokia 3220",
      "Nokia 5140",
      "Nokia 6020",
      "Nokia 6220",
      "Nokia 6610i",
      "Nokia 7250i",
      "Nokia 8310",
    ]);
    expect(f.standIn).toEqual(["Nokia 6220", "Nokia 6610i"]);
    const parts = quickGuide(f);
    expect(text(parts, "needs")).toContain(
      "The phones it runs: Nokia 1100, Nokia 1600, Nokia 2300, Nokia 3100, Nokia 3220, Nokia 5140, Nokia 6020, Nokia 6220, Nokia 6610i, Nokia 7250i and Nokia 8310.",
    );
    expect(text(parts, "dsp")).toContain("On the Nokia 6220 and Nokia 6610i a faster stand-in (HLE) can replace it");
    // the demo's table: its own phones, the one not emulated left out
    const demo = guideFacts(DEMO_SUPPORT, [], "browser", "Ctrl+K");
    expect(demo.phones).toEqual(["Demo Phone", "Photo Phone"]);
    expect(demo.standIn).toEqual(["Demo Phone"]);
    // a table not read yet: no line of phones, no stand-in's sentence
    const none = quickGuide(facts({ phones: [], standIn: [] }));
    expect(text(none, "needs")).not.toContain("The phones it runs");
    expect(text(none, "dsp")).not.toContain("HLE");
    expect(text(none, "dsp")).toContain("(LLE) by default");
  });

  it("says what you need: your own firmware, opened but never run, or a ready-made flash image", () => {
    const needs = text(quickGuide(facts()), "needs");
    expect(needs).toContain(
      "Nokia's Phoenix data package installer (.exe), which ngfxe opens but never runs or installs",
    );
    expect(needs).toContain("the package's files unpacked");
    expect(needs).toContain("a ready-made flash image, where a registry offers one");
  });

  it("names the controls by their own words", () => {
    const parts = quickGuide(facts());
    const net = text(parts, "network");
    for (const w of [NETWORK, SERVICES_TITLE, SEND.all, INTERNET, CONTENT]) expect(net).toContain(w);
    expect(net).toContain("in the web app they come through ngfxe's gateway, in the desktop app through your own");
    expect(net).toContain("Browsing, multimedia messages and e-mail need the operator's settings on the phone");
    const java = text(parts, "java");
    for (const w of [OTA_OFFER, "Install content…", RELAY]) expect(java).toContain(w);
    // the names stand apart from the words around them
    const ui = parts.flatMap((p) => p.paragraphs.flat()).filter((r) => typeof r === "object" && "ui" in r);
    expect(ui).toContainEqual({ ui: NETWORK });
    expect(ui).toContainEqual({ ui: "Settings › Storage…" });
  });

  it("has the steps for an e-mail program that opens only with an earlier date", () => {
    // (the notice after the settings sends the person here: `ngfxe_app_model::mail::FIRST_OPENING`)
    const net = text(quickGuide(facts()), "network");
    expect(net).toContain(
      'if E-mail says "Invalid file" or "Invalid application": set the phone\'s date to 2015, open E-mail, then set the date back.',
    );
    expect(net).toContain("If it then says that its settings are incomplete, switch the phone off and on.");
  });

  it("gives the keys as the host has them: the key map's own, none where it is the palette's", () => {
    expect(text(quickGuide(facts()), "keys")).toContain("Keyboard map (Alt+Shift+K) shows which key does what");
    expect(text(quickGuide(facts()), "keys")).toContain(
      "Ctrl+K finds any command by its name; Recent notices there shows a notice again that went before you read it.",
    );
    // the desktop's map on Ctrl+K, which the palette takes: the palette's alone
    const desktop = guideFacts(
      firmware,
      [{ command: "keymap", keys: ["Ctrl+K"], what: "Keyboard map" }],
      "desktop",
      "Ctrl+K",
    );
    expect(desktop.keymapKey).toBeNull();
    expect(text(quickGuide(desktop), "keys")).toContain("Keyboard map shows which key does what");
    expect(text(quickGuide(facts({ paletteKey: "⌘K" })), "keys")).toContain("⌘K finds any command");
    // under a finger alone: no key and no keyboard tool named
    const finger = text(quickGuide(facts({ finger: true })), "keys");
    expect(finger).toBe("Tap the phone's keys. Keyboard map shows which key does what.");
  });

  it("says where the phones are kept: this browser, with an export to keep, or the desktop app's folder", () => {
    const web = text(quickGuide(facts()), "keep");
    expect(web).toContain("Your phones are kept in this browser, which may clear its storage.");
    expect(web).toContain("Export phone instance…, in Actions");
    expect(web).toContain("Phone content saves your photos, messages and other files to this device");
    expect(web).toContain("Import phone instance…, in All phones, takes it back");
    const desktop = text(quickGuide(facts({ place: "desktop" })), "keep");
    expect(desktop).toContain("Your phones are kept on this computer, in ngfxe's data folder.");
    expect(desktop).not.toContain("browser");
    expect(desktop).toContain("other files to this computer");
    const android = text(quickGuide(facts({ place: "android", files: false })), "keep");
    expect(android).toContain("Your phones are kept in the app, and are deleted with it.");
    expect(android).toContain("Import phone instance…, in All phones, takes it back");
    expect(android).not.toContain("browser");
    expect(android).not.toContain("Phone content");
    for (const t of [web, desktop, android]) expect(t).toContain("Settings › Storage… shows what is kept here");
  });

  it("names no build from firmware files where the host makes none", () => {
    const parts = quickGuide(facts({ place: "android", builds: false }));
    expect(text(parts, "needs")).toContain("The desktop app and the web app build them");
    expect(text(parts, "needs")).not.toContain("Phoenix");
    expect(text(parts, "start")).toContain("Its page lists the flash images you have or can download.");
    expect(text(parts, "start")).not.toContain("New from firmware files");
  });

  it("says that phones may run more slowly in the Android app, of no other host", () => {
    const what = (place: "android" | "desktop" | "browser") => text(quickGuide(facts({ place })), "what");
    expect(what("android")).toContain(`${SPEED_TITLE} ${SPEED_WORDS}`);
    for (const place of ["desktop", "browser"] as const) expect(what(place)).not.toContain(SPEED_TITLE);
  });

  it("links to the repository's guide and phones' page", () => {
    expect(GUIDE_URL).toBe(`${REPOSITORY}/blob/main/docs/guide/running-ngfxe.md`);
    expect(PHONES_URL).toBe(`${REPOSITORY}/blob/main/docs/reference/phones.md`);
    const more = quickGuide(facts()).find((p) => p.id === "more");
    const links = more?.paragraphs.flat().filter((r) => typeof r === "object" && "href" in r);
    expect(links).toEqual([
      { link: "The guide", href: GUIDE_URL },
      { link: "The phones' page", href: PHONES_URL },
    ]);
  });

  it("is in plain words: no marks, no shouting, no doubled spaces", () => {
    for (const f of [facts(), facts({ place: "desktop" }), facts({ phones: [], standIn: [], keymapKey: null })]) {
      for (const p of quickGuide(f)) {
        const t = partText(p);
        // (a file's extension aside: .jad, .exe)
        expect(t).not.toMatch(/\*|_|`|!|\s{2}| \.(?!\w)|\.\./);
        expect(t.trim()).toBe(t);
      }
    }
  });

  it("joins names in a line", () => {
    expect(inLine([])).toBe("");
    expect(inLine(["a"])).toBe("a");
    expect(inLine(["a", "b"])).toBe("a and b");
    expect(inLine(["a", "b", "c"])).toBe("a, b and c");
  });
});

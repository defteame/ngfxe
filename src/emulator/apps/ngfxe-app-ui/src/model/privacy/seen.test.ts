// SPDX-License-Identifier: MPL-2.0
// Where this browser was shown the privacy notice, as a table: Home, the phone view's card, a later version shown once
// more, and Home's notice collapsed by version.

import { describe, expect, it } from "vitest";

import { NOTICE_VERSION } from "./notice";

import { HOME_BEFORE, noteSeen, seenAnywhere, seenKey, takeCard, type Prefs } from "./seen";

/** A browser's preferences, as the page keeps them. */
function browser(start: Record<string, string> = {}): Prefs & { kept: Map<string, string> } {
  const kept = new Map(Object.entries(start));
  return {
    kept,
    get: (k) => kept.get(k) ?? null,
    set: (k, v) => {
      kept.set(k, v);
    },
  };
}

describe("where the privacy notice was seen", () => {
  it("is noted by version, at each place", () => {
    expect(NOTICE_VERSION).toBe(3);
    expect(seenKey("home")).toBe("ngfxe.privacy.v3.home");
    expect(seenKey("phone", 2)).toBe("ngfxe.privacy.v2.phone");
  });

  it.each([
    ["a fresh browser", {}, true],
    ["one whose Home showed it (expanded or collapsed: shown either way)", { "ngfxe.privacy.v3.home": "seen" }, false],
    ["one whose phone view showed it, closed or not", { "ngfxe.privacy.v3.phone": "seen" }, false],
    ["one that opened Privacy's dialog", { "ngfxe.privacy.v3.dialog": "seen" }, false],
    ["one that saw version 2 only, in its phone view", { "ngfxe.privacy.v2.phone": "seen" }, true],
    [
      "one whose Home listed its models (its gallery's note: the notice first above them)",
      { [HOME_BEFORE]: "5" },
      false,
    ],
  ])("in %s, the phone view's card is due: %s", (_, start, due) => {
    const b = browser(start);
    expect(takeCard(b)).toBe(due);
    // shown once: never again
    expect(takeCard(b)).toBe(false);
    if (due) expect(b.kept.get(seenKey("phone"))).toBe("seen");
  });

  it("is shown in a fresh browser's Home and noted; the phone view then shows nothing", () => {
    const b = browser();
    expect(seenAnywhere(b)).toBe(false);
    noteSeen(b, "home");
    expect(b.kept.get("ngfxe.privacy.v3.home")).toBe("seen");
    expect(takeCard(b)).toBe(false);
  });

  it("is shown once more for a later version: version 2's notes count for 2 alone, Home's gallery for every one", () => {
    expect(seenAnywhere(browser({ [HOME_BEFORE]: "5" }), 1)).toBe(false);
    expect(seenAnywhere(browser({ [HOME_BEFORE]: "5" }), 3)).toBe(true);
    const b = browser({ "ngfxe.privacy.v2.home": "seen", "ngfxe.privacy.v2.phone": "seen" });
    expect(seenAnywhere(b, 2)).toBe(true);
    expect(seenAnywhere(b, 3)).toBe(false);
    expect(takeCard(b, 3)).toBe(true);
    expect(takeCard(b, 3)).toBe(false);
  });
});

// SPDX-License-Identifier: MPL-2.0
// Home's words: an image's refusal said by its kind.

import { describe, expect, it } from "vitest";

import { ago, filesCome, filesDrop, moment, refusalWords, thisMachine, where } from "./words";

/** A local time in seconds, as this computer's clock reads it. */
const at = (y: number, m: number, d: number, h: number, min = 0) => new Date(y, m - 1, d, h, min).getTime() / 1000;

describe("Home's words", () => {
  it("call the Android app's place this device", () => {
    expect([where(false, false).here, where(true, false).here, thisMachine(false)]).toEqual([
      "this browser",
      "this computer",
      "this computer",
    ]);
    expect([where(false, true).here, where(true, true).here, thisMachine(true)]).toEqual(Array(3).fill("this device"));
  });

  it("speak of dropping files on the page only where they can be", () => {
    expect([filesDrop(false), filesDrop(true)]).toEqual([true, false]);
    expect(filesCome(undefined, false)).toBe("Drop files on the page or choose them here.");
    expect(filesCome("Music", false)).toBe("Music. Drop them on the page or choose them here.");
    expect(filesCome(undefined, true)).toBe("Choose files here.");
    expect(filesCome("Music", true)).toBe("Music. Choose files here.");
  });

  it("counts days by this computer's calendar", () => {
    expect(ago(at(2026, 3, 10, 0, 30), at(2026, 3, 10, 9))).toBe("today");
    expect(ago(at(2026, 3, 9, 23, 30), at(2026, 3, 10, 0, 30))).toBe("yesterday");
    expect(ago(at(2026, 3, 7, 12), at(2026, 3, 10, 9))).toBe("3 days ago");
    expect(ago(at(2026, 2, 1, 23, 59), at(2026, 3, 10, 9))).toBe("2026-02-01");
    expect(ago(0)).toBe("never");
  });

  it("says a moment in UTC, and says so", () => {
    expect(moment(Date.UTC(2026, 8, 30, 14, 13, 59) / 1000)).toBe("2026-09-30 14:13 UTC");
    expect(moment(0)).toBe("an unknown time");
  });

  it("says why no phone can run an image by its refusal's kind, else in the core's words", () => {
    expect(refusalWords("is 4321 bytes: not a phone image", "not_an_image")).toBe("Not a flash image");
    expect(refusalWords("has no identity block", "no_identity")).toBe("Not a flash image ngfxe runs");
    expect(refusalWords("cannot be read", "unreadable")).toBe("Unreadable");
    expect(refusalWords("no board takes this flash image (the demo's refusal)", null)).toBe(
      "No phone can run it: no board takes this flash image (the demo's refusal)",
    );
    expect(refusalWords("cannot be read", undefined)).toBe("No phone can run it: cannot be read");
  });
});

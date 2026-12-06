// SPDX-License-Identifier: MPL-2.0
// Whether and how many captured sounds a phone keeps: as its host keeps them where it does not say (a browser yes, the
// desktop app not until turned on), none while off, the count within its range while on.

import { DEFAULT_OPTIONS, SOUNDS_KEPT_MIN } from "@ngfxe/core";
import { describe, expect, it } from "vitest";

import { defaultOptions } from "./options";
import { keptSounds, soundsKeptOf, soundsOn } from "./soundsKept";

describe("the captured sounds a phone keeps", () => {
  it("are kept as its host keeps them where it does not say: in a browser yes, in the desktop app no", () => {
    // a phone kept before the choice: no key
    const old = { ...defaultOptions(), sounds_kept: 50 };
    expect("keep_sounds" in old).toBe(false);
    expect(soundsOn(old, false)).toBe(true);
    expect(soundsOn(old, true)).toBe(false);
    expect(soundsKeptOf({ options: old }, false)).toBe(50);
    expect(soundsKeptOf({ options: old }, true)).toBe(0);
    // turned on in the desktop app, off in a browser
    expect(soundsKeptOf({ options: { ...old, keep_sounds: true } }, true)).toBe(50);
    expect(soundsKeptOf({ options: { ...old, keep_sounds: false } }, false)).toBe(0);
    // a new phone's in this page (a browser's)
    expect(soundsKeptOf(null)).toBe(DEFAULT_OPTIONS.sounds_kept);
    expect(soundsKeptOf(null, true)).toBe(0);
  });

  it("are none while off, whatever the count, and within the count's range while on", () => {
    expect(soundsKeptOf({ options: { ...defaultOptions(), keep_sounds: true, sounds_kept: 1 } }, true)).toBe(
      SOUNDS_KEPT_MIN,
    );
    expect(keptSounds(["a", "b", "c"], 0)).toEqual({ sounds: [], letGo: 3 });
  });
});

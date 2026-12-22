// SPDX-License-Identifier: MPL-2.0
// The held sound's words (`./heldWords.ts`): a tap's on a touch screen, a click's or a key's elsewhere — the hint's
// and the sound sign's —, and the toast that says it where the status bar has no room for the hint.

import { describe, expect, it } from "vitest";

import { emptyStatus, indicators, soundOut } from "./status";
import { heldHint, heldToast, NO_OUTPUT, TAP_FOR_SOUND } from "./heldWords";

describe("the held sound's words", () => {
  it("say a tap brings the sound back on a touch screen", () => {
    expect(heldHint(true)).toBe("Tap anywhere for sound");
    expect(TAP_FOR_SOUND).toBe("Tap anywhere for sound");
  });

  it("say a click does elsewhere", () => {
    expect(heldHint(false)).toBe("Click for sound");
  });

  it("are the sound sign's too: its tooltip and its name for assistive technology", () => {
    const s = { ...emptyStatus(), powered: true };
    const sound = (touch: boolean) => indicators(s, "held", touch).find((m) => m.kind === "sound")?.said;
    expect(sound(true)).toBe("Sound held: tap anywhere for sound");
    expect(sound(false)).toBe("Sound held: click to hear it");
    // where it is heard or turned off, a touch screen changes nothing
    expect(indicators(s, "off", true)).toEqual(indicators(s, "off", false));
    expect(indicators(s, "on", true)).toEqual(indicators(s, "on", false));
  });
});

describe("a computer with no sound output", () => {
  const none = { ...emptyStatus(), powered: true, no_sound: "no default output device" };

  it("is where the phone's sound goes, whether or not the page holds it, unless the phone's own option is off", () => {
    expect(soundOut(none, true, false)).toBe("none");
    expect(soundOut(none, true, true)).toBe("none");
    expect(soundOut(none, false, false)).toBe("off");
    expect(soundOut(emptyStatus(), true, false)).toBe("on");
    expect(soundOut(emptyStatus(), true, true)).toBe("held");
    expect(soundOut(emptyStatus(), false, true)).toBe("off");
  });

  it("is said by the sound sign in the hint's words, the same on a touch screen: no tap brings it back", () => {
    const sound = (touch: boolean) => indicators(none, "none", touch).find((m) => m.kind === "sound");
    expect(NO_OUTPUT).toBe("No sound output on this computer");
    expect(sound(false)).toMatchObject({ value: "None", lit: false, said: "Sound: no sound output on this computer" });
    expect(sound(true)).toEqual(sound(false));
  });
});

describe("the held sound's toast", () => {
  it("is shown once a hold begins where no bar says the hint", () => {
    expect(heldToast(false, true, false)).toBe("show");
    // the hold going on: not again
    expect(heldToast(true, true, false)).toBeNull();
  });

  it("is not where the hint says it", () => {
    expect(heldToast(false, true, true)).toBeNull();
  });

  it("goes when the sound is let through, and nothing is done while it is heard", () => {
    expect(heldToast(true, false, false)).toBe("hide");
    expect(heldToast(true, false, true)).toBe("hide");
    expect(heldToast(false, false, false)).toBeNull();
  });
});

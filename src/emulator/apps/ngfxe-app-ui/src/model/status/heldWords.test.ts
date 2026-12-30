// SPDX-License-Identifier: MPL-2.0
// The held sound's words (`./heldWords.ts`): a tap's on a touch screen, a click's or a key's elsewhere, the note's and
// Status's; and the toast of a missing output where the status bar has no room for its hint.

import { describe, expect, it } from "vitest";

import { emptyStatus, soundOut, soundRow } from "./status";
import { heldHint, NO_OUTPUT, outputToast, TAP_FOR_SOUND } from "./heldWords";

describe("the held sound's words", () => {
  it("say a tap brings the sound back on a touch screen", () => {
    expect(heldHint(true)).toBe("Tap anywhere for sound");
    expect(TAP_FOR_SOUND).toBe("Tap anywhere for sound");
  });

  it("say a click does elsewhere", () => {
    expect(heldHint(false)).toBe("Click for sound");
  });

  it("are Status's too, as long as it is held", () => {
    const s = { ...emptyStatus(), powered: true };
    expect(soundRow(s, "held", true)).toEqual({ label: "Sound", value: "Held: tap anywhere for sound", tone: "warn" });
    expect(soundRow(s, "held", false).value).toBe("Held: click to hear it");
    // where it is heard or turned off, a touch screen changes nothing
    expect(soundRow(s, "off", true)).toEqual({ label: "Sound", value: "Off", tone: "dim" });
    expect(soundRow(s, "off", false)).toEqual(soundRow(s, "off", true));
    expect(soundRow(s, "on", true)).toEqual({ label: "Sound", value: "Silent", tone: "text" });
    expect(soundRow({ ...s, sound: true, sound_hz: 440 }, "on").value).toBe("Tone 440 Hz");
    expect(soundRow({ ...s, sound: true }, "on").value).toBe("Playing");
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

  it("is said by Status in the hint's words, the same on a touch screen: no tap brings it back", () => {
    expect(NO_OUTPUT).toBe("No sound output on this computer");
    expect(soundRow(none, "none")).toEqual({ label: "Sound", value: NO_OUTPUT, tone: "warn" });
    expect(soundRow(none, "none", true)).toEqual(soundRow(none, "none"));
  });
});

describe("a missing output's toast", () => {
  it("is shown once as the output goes where no bar says the hint", () => {
    expect(outputToast(false, true, false)).toBe("show");
    // it stays away: not again
    expect(outputToast(true, true, false)).toBeNull();
  });

  it("is not where the hint says it", () => {
    expect(outputToast(false, true, true)).toBeNull();
  });

  it("goes when one is back, and nothing is done while there is one", () => {
    expect(outputToast(true, false, false)).toBe("hide");
    expect(outputToast(true, false, true)).toBe("hide");
    expect(outputToast(false, false, false)).toBeNull();
  });
});

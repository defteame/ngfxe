// SPDX-License-Identifier: MPL-2.0
// A finding in words for people: a note of the fit said with the app's names, its look by its title and the phone's
// keys, lights and displays by theirs in a sentence; any other line in the core's words.

import { describe, expect, it } from "vitest";

import type { SkinFinding } from "@ngfxe/core";

import { findingWords } from "./findings";

const LOOKS = [
  { id: "nfc-shell", title: "NFC Shell" },
  { id: "plain", title: " " },
];

/** A note of the fit on the look `skin`, about `kind` and `names`, in the core's words `words`. */
const note = (kind: NonNullable<SkinFinding["about"]>["kind"], names: string[], skin = 0): SkinFinding => ({
  words: "the core's words",
  error: false,
  skin,
  about: { kind, names },
});

describe("a finding in words for people", () => {
  it("says the keys a look leaves out by their names in a sentence, the look by its title", () => {
    expect(findingWords(note("keys", ["charger", "headset", "hook", "simout"]), LOOKS)).toBe(
      "NFC Shell has no place for the charger, headset, headset button or SIM card. The phone's menu still offers them.",
    );
    expect(findingWords(note("keys", ["volup"]), LOOKS)).toBe(
      "NFC Shell has no place for the volume up key. The phone's menu still offers it.",
    );
  });

  it("says a display, a light and a pose no view shows, and a 3D model look", () => {
    expect(findingWords(note("display", ["cover"]), LOOKS)).toBe("No view of NFC Shell shows the outer screen.");
    expect(findingWords(note("light", ["keypad"]), LOOKS)).toBe("No view of NFC Shell shows the keypad light.");
    expect(findingWords(note("light", ["grip.upper-left"]), LOOKS)).toBe(
      "No view of NFC Shell shows the upper-left grip light.",
    );
    expect(findingWords(note("light", ["fun-shell"]), LOOKS)).toBe(
      "No view of NFC Shell shows the Fun Shell's lights.",
    );
    expect(findingWords(note("pose", ["closed"]), LOOKS)).toBe(
      "NFC Shell has no front view with the phone closed, so it is not offered then.",
    );
    expect(findingWords(note("model", []), LOOKS)).toBe(
      "NFC Shell is a 3D model. This app does not draw 3D models, so it is left out.",
    );
  });

  it("names a look without a title by its id, and keeps the core's words for any other line", () => {
    expect(findingWords(note("light", ["keypad"], 1), LOOKS)).toBe("No view of plain shows the keypad light.");
    // a look no longer in the package, a line about nothing of the kind
    expect(findingWords(note("light", ["keypad"], 5), LOOKS)).toBe("the core's words");
    expect(findingWords({ words: "`title` is empty", error: true, field: "title" }, LOOKS)).toBe("`title` is empty");
  });
});

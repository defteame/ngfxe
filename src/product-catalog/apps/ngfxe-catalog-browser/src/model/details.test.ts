// SPDX-License-Identifier: MPL-2.0
// Card details: a preset or a person's list of fields, in URL form, and the lines a card makes of them.
import { describe, expect, it } from "vitest";

import { PRESET_FIELDS, cardLines, customDetails, detailsText, presetDetails, readDetails } from "./details.ts";

describe("the cards' details", () => {
  it("reads a preset by its name, and a person's list of fields in its order", () => {
    expect(readDetails("standard")).toEqual(presetDetails("standard"));
    expect(readDetails("designator,model,badge.category")).toEqual({
      preset: "custom",
      fields: ["designator", "model", "badge.category"],
    });
    expect(readDetails(null)).toBeNull();
    // nothing ticked is the picture alone
    expect(readDetails("")).toEqual(presetDetails("photo-only"));
  });

  it("writes what it read, and a list that is a preset's is that preset", () => {
    const own = customDetails(["ui", "model", "ui", "parts.camera"]);
    expect(own).toEqual({ preset: "custom", fields: ["ui", "model", "parts.camera"] });
    expect(readDetails(detailsText(own))).toEqual(own);
    expect(customDetails([...PRESET_FIELDS.compact])).toEqual(presetDetails("compact"));
    expect(detailsText(presetDetails("full"))).toBe("full");
  });

  it("the default reads its five under the model, the designator, the firmware and the date", () => {
    expect(cardLines(PRESET_FIELDS.standard)).toEqual([
      ["model"],
      ["designator"],
      ["firmware"],
      ["date"],
      ["generation", "family", "ui"],
      ["main_asic"],
      ["pmic"],
    ]);
    // fields share a line only when adjacent; badges make no line
    expect(cardLines(["generation", "model", "family", "badge.photo"])).toEqual([
      ["generation"],
      ["model"],
      ["family"],
    ]);
    expect(cardLines(PRESET_FIELDS["photo-only"])).toEqual([]);
  });
});

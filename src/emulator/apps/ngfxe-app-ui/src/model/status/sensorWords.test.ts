// SPDX-License-Identifier: MPL-2.0
// The world around the phone in words: a heading, a temperature, a field, and each setting's label — a sensor the
// page has no words for by its name and its unit.

import { describe, expect, it } from "vitest";

import type { FaceSensor } from "../../core/types";
import { fieldWords, headingWords, temperatureWords, wordsOf } from "./sensorWords";

describe("the world's words", () => {
  it("say a heading by its degrees and its point, a temperature and a field", () => {
    expect(headingWords(450)).toBe("45° NE");
    expect(temperatureWords(253)).toBe("25.3 °C");
    expect(fieldWords(500)).toBe("500 mG");
  });

  it("label each setting, one the page does not know by its name and unit", () => {
    expect(wordsOf({ name: "heading", unit: "0.1°" } as FaceSensor).label).toBe("Compass heading");
    const other = wordsOf({ name: "humidity", unit: "%" } as FaceSensor);
    expect(other.label).toBe("humidity");
    expect(other.value(40)).toBe("40 (%)");
  });
});

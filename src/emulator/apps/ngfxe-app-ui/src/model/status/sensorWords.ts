// SPDX-License-Identifier: MPL-2.0
// The world around the phone in words: compass heading, temperature, magnetic field, and each setting's label.

import type { FaceSensor } from "../../core/types";

const POINTS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"] as const;

/** A heading in words: `90° E`. */
export function headingWords(tenths: number): string {
  const deg = Math.round(tenths / 10) % 360;
  return `${deg}° ${POINTS[Math.round(deg / 45) % 8] ?? "N"}`;
}

/** A temperature in words: `25.0 °C`. */
export function temperatureWords(tenths: number): string {
  return `${(tenths / 10).toFixed(1)} °C`;
}

/** A field in words: `500 mG`. */
export function fieldWords(mg: number): string {
  return `${mg} mG`;
}

/** Each setting's label and value words. */
const WORDS: Record<string, { label: string; value: (v: number) => string }> = {
  heading: { label: "Compass heading", value: headingWords },
  temperature: { label: "Temperature", value: temperatureWords },
  field: { label: "Magnetic field", value: fieldWords },
};

export function wordsOf(s: FaceSensor) {
  return WORDS[s.name] ?? { label: s.name, value: (v: number) => `${v} (${s.unit})` };
}

// SPDX-License-Identifier: MPL-2.0
// The details a gallery or timeline card shows under its picture: one of five presets, or the fields a person ticks
// (any of the list's fields, in their order, and the three badges). Gallery cards are roomy and timeline cards sit
// side by side, so each view has its own setting. The setting is in the URL (`details.gallery=`,
// `details.timeline=`), so bookmarks and saved views keep it; the last one chosen is kept in the browser and applies
// where the URL has none.

export type CardView = "gallery" | "timeline";

export const CARD_VIEWS: readonly CardView[] = ["gallery", "timeline"];

export type DetailPreset = "photo-only" | "compact" | "standard" | "full" | "spec";

export const DETAIL_PRESETS: readonly DetailPreset[] = ["photo-only", "compact", "standard", "full", "spec"];

export const DEFAULT_DETAILS: DetailPreset = "standard";

/** The badges a card can show beside its first line, as pseudo-fields of a custom list. */
export const BADGES = ["badge.photo", "badge.category", "badge.pictures"] as const;

export const BADGE_TITLES: Readonly<Record<string, string>> = {
  "badge.photo": "No photo of its own",
  "badge.category": "Not a phone",
  "badge.pictures": "How many pictures",
};

export const PRESET_TITLES: Readonly<Record<DetailPreset, string>> = {
  "photo-only": "Photo only",
  compact: "Compact",
  standard: "Standard",
  full: "Full",
  spec: "Specification",
};

export const PRESET_ABOUT: Readonly<Record<DetailPreset, string>> = {
  "photo-only": "the picture alone",
  compact: "model, designator, date",
  standard: "and generation · family · UI, main ASIC, PMIC, firmware read",
  full: "and radio · bands, display, camera, DSP, category",
  spec: "model, designator, date, weight · size, line, how many pictures",
};

const COMPACT = ["model", "designator", "date", "badge.category"];
const STANDARD = ["model", "designator", "firmware", "date", "generation", "family", "ui", "main_asic", "pmic"];

export const PRESET_FIELDS: Readonly<Record<DetailPreset, readonly string[]>> = {
  "photo-only": [],
  compact: COMPACT,
  standard: [...STANDARD, "badge.category"],
  full: [
    ...STANDARD,
    "dsp",
    "radio",
    "bands",
    "parts.display",
    "parts.camera",
    "category",
    "badge.photo",
    "badge.category",
  ],
  spec: ["model", "designator", "date", "weight_g", "size_mm", "line", "badge.pictures"],
};

/** A card's details: a preset, or a person's list (`custom`) of fields and badges in order. */
export interface Details {
  preset: DetailPreset | "custom";
  fields: readonly string[];
}

export function presetDetails(preset: DetailPreset): Details {
  return { preset, fields: PRESET_FIELDS[preset] };
}

/** Details for a list of fields: the preset whose list it matches exactly, else custom. */
export function customDetails(fields: readonly string[]): Details {
  const unique = [...new Set(fields.filter((f) => f !== ""))];
  const same = DETAIL_PRESETS.find((p) => {
    const want = PRESET_FIELDS[p];
    return want.length === unique.length && want.every((f, i) => unique[i] === f);
  });
  return same !== undefined ? presetDetails(same) : { preset: "custom", fields: unique };
}

/** Details in URL form: a preset's name, or the fields joined by commas. */
export function detailsText(d: Details): string {
  return d.preset === "custom" ? d.fields.join(",") : d.preset;
}

/** Details parsed from the URL or browser storage; null when absent. */
export function readDetails(text: string | null | undefined): Details | null {
  if (text === null || text === undefined) return null;
  const preset = DETAIL_PRESETS.find((p) => p === text);
  if (preset !== undefined) return presetDetails(preset);
  if (text.trim() === "") return presetDetails("photo-only");
  return customDetails(text.split(",").map((f) => f.trim()));
}

export function isBadge(field: string): boolean {
  return field.startsWith("badge.");
}

/** The fields that share a card line when adjacent, by line; a shared line joins them with ` · `. The main ASIC, the
 *  PMIC and the firmware get a line each: a small card would cut them beside another. */
export const CARD_LINE: Readonly<Record<string, string>> = {
  designator: "id",
  generation: "kind",
  family: "kind",
  ui: "kind",
  radio: "radio",
  bands: "radio",
  weight_g: "size",
  size_mm: "size",
  volume_cc: "size",
  form_factor: "line",
  line: "line",
};

/** A card's lines: its fields in order, badges left out, adjacent fields of one line sharing it. */
export function cardLines(fields: readonly string[]): string[][] {
  const lines: string[][] = [];
  for (const f of fields) {
    if (isBadge(f)) continue;
    const last = lines.at(-1);
    const line = CARD_LINE[f];
    const lastLine = last?.[0] === undefined ? undefined : CARD_LINE[last[0]];
    if (last !== undefined && line !== undefined && line === lastLine) last.push(f);
    else lines.push([f]);
  }
  return lines;
}

/** The fact cells a card's details read, fetched like a table's cell columns. */
export function detailCells(fields: readonly string[], lazy: (field: string) => boolean): string[] {
  return fields.filter((f) => !isBadge(f) && lazy(f));
}

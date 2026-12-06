// SPDX-License-Identifier: MPL-2.0
// A skin's manifest as the editor reads it: its text parsed into the format's types (`@ngfxe/core`'s `Skin5…`). The
// page never checks a skin (the core does, with the format's one reader): a text that is no manifest of this format at
// all (not JSON, not an object, another schema, no looks) is refused in words (a skin made for an older ngfxe named as
// such), and the rest is taken as the types say.

import type { Skin5Package } from "@ngfxe/core";

import { SCHEMA } from "../../model/skin-edit/document";
import { notJson } from "../../shared/lib/text";

export { SCHEMA };

/** Whether `v` is shaped as a manifest of this format: an object of its schema with its list of looks. */
function isPackage(v: unknown): v is Skin5Package {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return false;
  return "schema" in v && v.schema === SCHEMA && "looks" in v && Array.isArray(v.looks);
}

/** The schema a manifest's text names, where it names one. */
export function schemaOf(text: string): string | undefined {
  try {
    const v: unknown = JSON.parse(text);
    return typeof v === "object" && v !== null && "schema" in v && typeof v.schema === "string" ? v.schema : undefined;
  } catch {
    return undefined;
  }
}

/** A manifest's text read: the document, or why it is none (`error`, in words). */
export function readManifest(text: string): { doc: Skin5Package } | { error: string } {
  let v: unknown;
  try {
    v = JSON.parse(text);
  } catch (e) {
    return { error: notJson("skin.json", e) };
  }
  if (isPackage(v)) return { doc: v };
  const schema = typeof v === "object" && v !== null && "schema" in v ? v.schema : undefined;
  if (typeof schema === "string" && /^ngfxe\.skin\/[1-4]$/.test(schema)) {
    return { error: `Made for an older ngfxe (\`${schema}\`). This version reads \`${SCHEMA}\` only.` };
  }
  return { error: `skin.json is not an ${SCHEMA} manifest.` };
}

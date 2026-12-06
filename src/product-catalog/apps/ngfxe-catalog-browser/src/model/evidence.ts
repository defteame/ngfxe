// SPDX-License-Identifier: MPL-2.0
// What each evidence tag means (the data's `SCHEMA.md` defines them), for each of the schema's tags.

import type { Tag } from "./generated/schema.ts";

/** Each tag's meaning, in the schema's order. */
export const EVIDENCE_TAGS: Readonly<Record<Tag, string>> = {
  "[C]": "the record the catalog started from",
  "[C:hw]": "measured on a real phone",
  "[C:fw]": "read in a Nokia document or in the firmware",
  "[C:run]": "shown by a run of ngfxe or its tools",
  "[D]": "derived: the reasoning is in the note",
  "[S]": "supposed",
  "[U]": "unknown",
  "[R]": "read in a source whose licence allows facts only",
  "[W]": "read on the public web",
};

/** A tag's meaning, or null for a string that is no tag of the schema's. */
export const meaningOf = (tag: string): string | null =>
  Object.hasOwn(EVIDENCE_TAGS, tag) ? EVIDENCE_TAGS[tag as Tag] : null;

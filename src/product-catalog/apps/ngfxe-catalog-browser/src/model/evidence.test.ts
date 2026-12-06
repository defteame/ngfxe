// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { EVIDENCE_TAGS, meaningOf } from "./evidence.ts";
import { TAGS } from "./generated/schema.ts";

describe("the evidence tags", () => {
  it("are the schema's, in its order, each with a meaning", () => {
    expect(Object.keys(EVIDENCE_TAGS)).toEqual(TAGS);
    for (const tag of TAGS) expect(meaningOf(tag)).not.toBe("");
  });

  it("know no other tag", () => {
    for (const other of ["[X]", "C", "", "constructor", "[C] [D]"]) expect(meaningOf(other), other).toBeNull();
  });
});

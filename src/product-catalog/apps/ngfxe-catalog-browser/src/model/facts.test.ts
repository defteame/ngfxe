// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { cellKeys, cellRows, cellsOf, rowOf, rowsOf, sectionRows } from "./facts.ts";
import { FACTS, HARDWARE } from "./generated/schema.ts";

describe("the schema's tables, read by key", () => {
  it("give a mapping's rows, and none for a key that holds no mapping", () => {
    expect(rowsOf(FACTS, "summary")[0].key).toBe("designator");
    expect(rowsOf(HARDWARE, "items").map((r) => r.key)).toContain("part_numbers");
    expect(rowsOf(FACTS, "schema")).toEqual([]);
    expect(sectionRows("spec")[0]?.key).toBe("same_as");
  });

  it("give a row by its key, and refuse one the table does not have", () => {
    expect(rowOf(FACTS, "photos").ty.kind).toBe("maps");
    // a key the table's type does not name is a type error; at run time, an error
    expect(() => rowOf(FACTS, "nothing" as never)).toThrow("no key `nothing`");
  });

  it("know a section's fact cells", () => {
    expect(cellRows("about").every((r) => ["paragraph", "notable"].includes(r.ty.kind))).toBe(true);
    expect(cellKeys("about")).not.toContain("same_as");
    expect(cellKeys("identity")).toContain("designator");
  });

  it("read a product's cells in the schema's order, then its remarks", () => {
    const facts = {
      spec: { weight: { value: "92 g", evidence: "[W]" }, same_as: "ZZ-1" },
      about: {
        overview: [
          { value: "a", evidence: "[W]" },
          { value: "b", evidence: "[D]" },
        ],
      },
      open_questions: { remarks: { value: "r", evidence: "[D]" } },
    };
    expect(cellsOf(facts).map(([cell, s]) => `${cell} ${s.length}`)).toEqual([
      "about.overview 2",
      "spec.weight 1",
      "open_questions.remarks 1",
    ]);
  });
});

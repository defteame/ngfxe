// SPDX-License-Identifier: MPL-2.0
// The check, over the schema's tables as the library writes them. On the library's cases (`test/schema-cases.json`,
// from `ngfxe-catalog-facts`'s `schema/cases.rs`) this port finds what the library finds, word for word and in order.
import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import type { SchemaRow, SchemaType } from "../src/model/facts.ts";
import { TABLES } from "../src/model/generated/schema.ts";
import { check, isEvidence } from "./schema.ts";
import { parseYaml } from "./yaml.ts";

interface SchemaCase {
  table: string;
  yaml: string;
  findings: string[];
}
const CASES = JSON.parse(readFileSync(new URL("../test/schema-cases.json", import.meta.url), "utf8")) as {
  cases: SchemaCase[];
};

const row = (key: string, ty: SchemaType, req: SchemaRow["req"] = "must"): SchemaRow => ({
  key,
  req,
  title: "",
  doc: "",
  ty,
});

/** A small table in the schema's form. */
const SMALL: readonly SchemaRow[] = [
  row("name", { kind: "str" }),
  row("kind", { kind: "enum", set: ["a", "b"] }, "null"),
  row("cell", { kind: "facts" }, "may"),
  row("rows", { kind: "maps", fields: [row("value", { kind: "str" }, "null"), row("evidence", { kind: "str" })] }),
  row("tags", { kind: "enums", set: ["x", "y"] }, "may"),
  row(
    "more",
    { kind: "map", fields: [row("deep", { kind: "maps", fields: [row("n", { kind: "int" })] }, "may")] },
    "may",
  ),
  row(
    "about",
    {
      kind: "map",
      fields: [
        row("same_as", { kind: "str" }, "may"),
        row("overview", { kind: "paragraph" }, "own"),
        row("notable", { kind: "notable" }, "own"),
      ],
    },
    "may",
  ),
];

describe("a file held to the schema", () => {
  const findings = (text: string) => check(parseYaml(text), SMALL).map((f) => `${f.at}: ${f.message}`);

  it("passes a document that has every required key, typed", () => {
    expect(
      findings('name: "x"\nkind: null\ncell:\n  value: "v"\n  evidence: "[C:fw]"\n  source: "p. 1"\nrows: []\n'),
    ).toEqual([]);
    expect(
      findings(
        'name: "x"\nkind: "a"\nrows:\n  - value: null\n    evidence: "[U]"\ntags:\n  - "x"\nmore:\n  deep:\n    - n: 1\n',
      ),
    ).toEqual([]);
  });

  it("finds what the generator finds, each with the path of its key", () => {
    for (const [text, why] of [
      ["kind: null\nrows: []\n", "name: missing"],
      ["name: null\nkind: null\nrows: []\n", "name: null (the key is required)"],
      ['name: "x"\nrows: []\n', "kind: missing"],
      ['name: "x"\nkind: "c"\nrows: []\n', "kind: `c` is not one of a, b"],
      ["name: 3\nkind: null\nrows: []\n", "name: not a string"],
      ['name: " x"\nkind: null\nrows: []\n', "name: empty, or with outer spaces"],
      ['name: "x"\nkind: null\nrows: []\nmore_keys: 1\n', "unknown key `more_keys`"],
      [
        'name: "x"\nkind: null\ncell:\n  value: null\n  evidence: "[D]"\nrows: []\n',
        "cell: a null value is an unknown",
      ],
      ['name: "x"\nkind: null\ncell:\n  value: "v"\n  evidence: "[U]"\nrows: []\n', "has a null value"],
      [
        'name: "x"\nkind: null\ncell:\n  value: "v"\n  evidence: "[Q]"\nrows: []\n',
        "cell.evidence: `[Q]` is not an evidence tag",
      ],
      [
        'name: "x"\nkind: null\ncell:\n  - value: "v"\n    evidence: "[D]"\nrows: []\n',
        "cell: a list of facts has two or more",
      ],
      ['name: "x"\nkind: null\nrows:\n  - value: "v"\n', "rows[0].evidence: missing"],
      ['name: "x"\nkind: null\nrows: []\ntags:\n  - "z"\n', "tags[0]: not one of x, y"],
      ['name: "x"\nkind: null\nrows: []\nmore:\n  deep:\n    - n: "one"\n', "more.deep[0].n: not an integer"],
      ['name: "x"\nkind: null\nrows: "none"\n', "rows: not a list of mappings"],
    ] as const) {
      expect(
        findings(text).some((f) => f.includes(why)),
        `${JSON.stringify(text)} → ${JSON.stringify(findings(text))}`,
      ).toBe(true);
    }
  });

  it("holds a paragraph to the generator's rules, a notable fact to be known, and a cell to be there unless same_as", () => {
    const base = 'name: "x"\nkind: null\nrows: []\nabout:\n';
    const good = `${base}  overview:\n    value: >-\n      A paragraph,\n      folded.\n    evidence: "[W]"\n  notable: []\n`;
    expect(findings(good)).toEqual([]);
    expect(findings(`${base}  same_as: "ZZ-1"\n`)).toEqual([]);
    for (const [text, why] of [
      [`${base}  notable: []\n`, "about.overview: missing (or the section names a `same_as`)"],
      [good.replace("A paragraph,", "A *paragraph*,"), "about.overview.value: `*`: plain text"],
      // a paragraph written as one quoted line (the reader takes it; the generator writes it back as a block)
      [good.replace(">-\n      A paragraph,\n      folded.", `"${"x ".repeat(450)}x"`), "at most 900"],
      [good.replace("folded.", "see https://example.org"), "an address"],
      [
        good.replace("  notable: []\n", '  notable:\n    - value: null\n      evidence: "[U]"\n'),
        "about.notable[0]: a notable fact is known",
      ],
    ] as const) {
      expect(
        findings(text).some((f) => f.includes(why)),
        `${JSON.stringify(text)} → ${JSON.stringify(findings(text))}`,
      ).toBe(true);
    }
  });

  it("knows an evidence string: one tag, or distinct tags a space apart", () => {
    for (const ok of ["[C]", "[C:fw]", "[U]", "[D] [U]", "[U] [C:fw]", "[W]"]) expect(isEvidence(ok), ok).toBe(true);
    for (const bad of ["", "C", "[X]", "[D]  [U]", "[D] [D]", "[C:fw],[D]", "[D: because]"])
      expect(isEvidence(bad), bad).toBe(false);
  });
});

describe("the generator's cases", () => {
  it("are found here as the generator finds them", () => {
    expect(CASES.cases.length).toBeGreaterThan(5);
    for (const c of CASES.cases) {
      const table = Object.hasOwn(TABLES, c.table) ? TABLES[c.table as keyof typeof TABLES] : null;
      expect(table, c.table).not.toBeNull();
      const found = check(parseYaml(c.yaml), table ?? []).map((f) => `${f.at}: ${f.message}`);
      expect(found, `${c.table}: ${c.yaml}`).toEqual(c.findings);
    }
  });
});

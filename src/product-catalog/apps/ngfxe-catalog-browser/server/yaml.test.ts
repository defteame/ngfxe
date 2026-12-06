// SPDX-License-Identifier: MPL-2.0
// The catalog's YAML subset, read as the library reads it: every case of `ngfxe-catalog-facts`'s `yaml/cases.rs`
// (`test/yaml-cases.json`), its value or its refusal, word for word.
import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import type { Yaml } from "../src/model/wire.ts";
import { YamlError, parseYaml } from "./yaml.ts";

type YamlCase = { text: string; value: Yaml } | { text: string; error: string };
const { cases } = JSON.parse(readFileSync(new URL("../test/yaml-cases.json", import.meta.url), "utf8")) as {
  cases: YamlCase[];
};

/** What the port makes of a text: its value as JSON (a mapping's keys in order), or its refusal. */
function read(text: string): { value: string } | { error: string } {
  try {
    return { value: JSON.stringify(parseYaml(text)) };
  } catch (e) {
    if (!(e instanceof YamlError)) throw e;
    return { error: e.message };
  }
}

describe("the catalog's YAML", () => {
  it("has the library's cases, read and refused", () => {
    expect(cases.length).toBeGreaterThanOrEqual(60);
    expect(cases.filter((c) => "error" in c).length).toBeGreaterThanOrEqual(40);
  });

  it("reads what the library reads, as it reads it, a mapping's keys in the file's order", () => {
    for (const c of cases) if ("value" in c) expect(read(c.text), c.text).toEqual({ value: JSON.stringify(c.value) });
  });

  it("refuses what the library refuses, in its words", () => {
    for (const c of cases) if ("error" in c) expect(read(c.text), c.text).toEqual({ error: c.error });
  });
});

// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import { rowsOf } from "./facts.ts";
import {
  ACCOUNT_KEYS,
  SPEC_KEYS,
  cellNote,
  factCells,
  hardwareCatalogue,
  productCatalogue,
  sectionTitle,
} from "./fields.ts";
import { FACTS, SECTIONS } from "./generated/schema.ts";

const inventory = {
  families: [],
  nodes: [],
  kinds: [{ id: "rf", title: "RF ICs" }],
  items: [],
};

describe("the fields, from the schema", () => {
  it("take the specification's and the account's cells in the schema's order", () => {
    expect(SPEC_KEYS).toEqual(
      rowsOf(FACTS, "spec")
        .map((r) => r.key)
        .filter((k) => k !== "same_as"),
    );
    expect(SPEC_KEYS[0]).toBe("form_factor");
    expect(SPEC_KEYS).toContain("side_keys");
    expect(ACCOUNT_KEYS).toEqual(
      rowsOf(FACTS, "about")
        .map((r) => r.key)
        .filter((k) => k !== "same_as"),
    );
  });

  it("list every fact cell of every section, titled as the schema titles it", () => {
    const cells = factCells();
    expect([...new Set(cells.map((c) => c.section))]).toEqual(SECTIONS);
    expect(cells.find((c) => c.id === "spec.weight")).toMatchObject({
      section: "spec",
      key: "weight",
      title: "Weight",
    });
    expect(cells.some((c) => c.key === "same_as")).toBe(false);
    expect(sectionTitle("memory")).toBe("Memory and media");
  });

  it("title the lists' columns as the schema does", () => {
    expect(productCatalogue({ inventory }).get("designator")?.title).toBe("Type designator");
    expect(productCatalogue({ inventory }).get("form_factor")?.order).toContain("communicator");
    expect(hardwareCatalogue({ inventory }).get("names")?.title).toBe("Also printed");
  });
});

describe("the fields' notes", () => {
  it("say what a field holds in plain words, with no file, schema or code names", () => {
    const fields = [...productCatalogue({ inventory }).fields, ...hardwareCatalogue({ inventory }).fields];
    const notes = fields.flatMap((f) => (f.note === undefined ? [] : [`${f.id}: ${f.note}`]));
    expect(notes.length).toBeGreaterThan(100);
    expect(
      notes.filter((n) => /generator|same_as|\bnull\b|`|\.yaml|\[|<|read by this app|through|photos\[/i.test(n)),
    ).toEqual([]);
    expect(productCatalogue({ inventory }).get("line")?.note).toBe("Nokia's line (XpressMusic, Nseries)");
  });

  it("give a fact cell the first clause of its description, where it reads plainly", () => {
    expect(cellNote("words: the battery's name, chemistry, capacity in mAh")).toBe(
      "The battery's name, chemistry, capacity in mAh",
    );
    expect(cellNote("interesting facts: a first, an oddity — each a short statement")).toBe(
      "Interesting facts: a first, an oddity",
    );
    expect(cellNote("words")).toBeUndefined();
    expect(cellNote("`92 g`")).toBeUndefined();
    expect(cellNote("a model and its designator: `the <model> (<designator>)`")).toBeUndefined();
    expect(cellNote("the same, for what followed it")).toBeUndefined();
    expect(
      cellNote(
        "the devices and the partitions the builds write: BB5's table of contents and its partitions by name and size",
      ),
    ).toBe("The devices and the partitions the builds write");
  });
});

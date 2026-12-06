// SPDX-License-Identifier: MPL-2.0
// The compare's rows: which differ, a variant's inherited values, an optional cell only where stated, the hardware by
// kind, the fact cells, and the columns' order after Move earlier and Move later.
import { describe, expect, it } from "vitest";

import type { ShownSection } from "./account.ts";
import { stepped } from "./compare.ts";
import { type Column, READINGS, cellLines, differing, kindLines, readingLines, specLines } from "./compareRows.ts";
import { type FieldDef, productCatalogue } from "./fields.ts";
import type { Fact, FieldValue, ProductRow } from "./wire.ts";

const fact = (value: string | null, evidence = "[W]"): Fact => ({ value, evidence });

function row(id: string, cells: Record<string, FieldValue>): ProductRow {
  return {
    id,
    model: id,
    generation: "dct4",
    family: "upp",
    folder: `dct4/${id.toLowerCase()}`,
    year: null,
    date: null,
    picture: null,
    fold: id,
    types: [id],
    variantOf: null,
    sameAs: null,
    cells,
  };
}

const spec = (sameAs: string | null, cells: [key: string, statements: Fact[], from?: string][]): ShownSection => ({
  sameAs,
  cells: cells.map(([key, statements, from]) => ({ key, statements, from: from ?? null })),
});

const catalogue = productCatalogue({
  inventory: { kinds: [{ id: "rf", title: "RF ICs" }], items: [], families: [], nodes: [] },
});

const za1: Column = {
  row: row("ZA-1", { announced: "2003-06-17", main_asic: ["UPP8M v2"], "hw.rf": ["rf-alpha"] }),
  spec: spec(null, [
    ["weight", [fact("92 g")]],
    ["market", [fact(null, "[U]")]],
    ["battery", [fact("720 mAh"), fact("850 mAh")]],
  ]),
  cells: new Map([["parts.fm", [fact("none")]]]),
};

const za2: Column = {
  row: row("ZA-2", { announced: "2003-06-17", main_asic: ["UPP8M v3"], "hw.rf": ["rf-alpha", "rf-beta"] }),
  spec: spec("ZA-1", [
    ["weight", [fact("92 g")], "ZA-1"],
    ["market", [fact("the Americas")]],
    ["side_keys", [fact("volume")]],
  ]),
  cells: new Map([["parts.fm", [fact("an FM receiver")]]]),
};

const columns = [za1, za2];

const line = <T extends { key: string }>(lines: readonly T[], key: string): T => {
  const found = lines.find((l) => l.key === key);
  if (found === undefined) throw new Error(`no line ${key}`);
  return found;
};

describe("the compare's rows", () => {
  it("the specification: the dates first, then the cells, each marked where the columns differ", () => {
    const lines = specLines(columns, catalogue);
    expect(lines.slice(0, 2).map((l) => l.key)).toEqual(["announced", "released"]);
    expect(line(lines, "announced").differs).toBe(false);
    expect(line(lines, "weight").differs).toBe(false);
    expect(line(lines, "market").differs).toBe(true);
    expect(line(lines, "market").values.map((v) => v?.known)).toEqual([false, true]);
    // a cell whose sources differ is flagged; the first statement is the one compared
    expect(line(lines, "battery").values[0]?.flagged).toBe(true);
    expect(line(lines, "battery").values[0]?.text).toBe("720 mAh");
    // an optional cell is a row only where a column states it
    expect(lines.some((l) => l.key === "side_keys")).toBe(true);
    expect(specLines([za1], catalogue).some((l) => l.key === "side_keys")).toBe(false);
  });

  it("says where a variant's value is inherited from", () => {
    const weight = line(specLines(columns, catalogue), "weight");
    expect(weight.values.map((v) => v?.from)).toEqual([null, "ZA-1"]);
    expect(line(specLines(columns, catalogue), "market").values.map((v) => v?.from)).toEqual([null, null]);
  });

  it("a column still being read has no value, and differs from a known one", () => {
    const reading: Column[] = [za1, { ...za2, spec: null, cells: null }];
    expect(line(specLines(reading, catalogue), "weight").values[1]).toBeNull();
    expect(line(specLines(reading, catalogue), "weight").differs).toBe(true);
    expect(cellLines(reading).find((l) => l.key === "parts.fm")?.values[1]).toBeNull();
  });

  it("the readings, the hardware by kind and the fact cells", () => {
    const readings = readingLines(columns, catalogue);
    expect(line(readings, "main_asic").differs).toBe(true);
    expect(line(readings, "generation").differs).toBe(false);
    // a reading no column holds is no row
    expect(readings.some((l) => l.key === "pmic")).toBe(false);
    const rf = line(kindLines(columns, [{ id: "rf", title: "RF ICs" }]), "rf");
    expect(rf.differs).toBe(true);
    expect(rf.partial).toEqual(["rf-beta"]);
    const fm = line(cellLines(columns), "parts.fm");
    expect(fm.section).toBe("parts");
    expect(fm.differs).toBe(true);
    expect(differing([line(readings, "main_asic"), line(readings, "generation")])).toEqual({ differ: 1, of: 2 });
  });

  it("the readings are the summary's fields the product page shows too, each a field of the list", () => {
    expect(READINGS.slice(0, 4)).toEqual(["names", "aliases", "generation", "family"]);
    const defs = READINGS.map((id) => catalogue.get(id)).filter((d): d is FieldDef => d !== undefined);
    expect(defs).toHaveLength(READINGS.length);
  });

  it("the columns follow Move earlier and Move later", () => {
    const ids = ["ZA-1", "ZA-2", "ZA-3"];
    expect(stepped(ids, "ZA-3", -1)).toEqual(["ZA-1", "ZA-3", "ZA-2"]);
    expect(stepped(ids, "ZA-1", 1)).toEqual(["ZA-2", "ZA-1", "ZA-3"]);
    // past either end, nothing moves
    expect(stepped(ids, "ZA-1", -1)).toEqual(ids);
    expect(stepped(ids, "ZA-3", 1)).toEqual(ids);
    const by: Record<string, Column> = { "ZA-1": za1, "ZA-2": za2 };
    const order = stepped(["ZA-1", "ZA-2"], "ZA-2", -1).flatMap((id) => by[id] ?? []);
    expect(line(specLines(order, catalogue), "market").values.map((v) => v?.text)).toEqual(["the Americas", ""]);
  });
});

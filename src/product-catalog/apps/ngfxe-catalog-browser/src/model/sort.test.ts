// SPDX-License-Identifier: MPL-2.0
// The pages' natural orders over the test catalog's lists, reversed, and over made-up rows, pinned in
// `sort-cases.json` (`WRITE_CASES=1` writes it again): the product types by designator, the models by name, and the
// builds by each column of the Builds tab.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import { readCases, writeCases } from "../../test/cases.ts";
import { FIXTURE, catalogOf, madeRow } from "../../test/support.ts";
import { buildDate, comparePartialDates } from "./dates.ts";
import { maps, text } from "./facts.ts";
import { natural } from "./sort.ts";
import type { ProductRow, Row, YamlMap } from "./wire.ts";

/** A product page's previous and next. */
const byDesignator = (a: Row, b: Row) => natural(a.id, b.id);

/** The family page's phones on the same engine, after their share. */
const byModel = (a: ProductRow, b: ProductRow) => natural(a.model, b.model);

/** The Builds tab's columns (`features/product/BuildsTab.tsx`): a build with no value sorts last either way. */
type BuildSort = "version" | "date" | "decrypt" | "packages";
function byBuild(by: BuildSort, desc: boolean): (x: YamlMap, y: YamlMap) => number {
  const key = (b: YamlMap): string | number => {
    if (by === "date") return buildDate(text(b.date)) ?? "";
    if (by === "packages") return maps(b.packages).length;
    return text(b[by]);
  };
  return (x, y) => {
    const a = key(x);
    const b = key(y);
    if (a === "" || b === "") return a === b ? 0 : a === "" ? 1 : -1;
    const c =
      typeof a === "number" && typeof b === "number"
        ? a - b
        : by === "date"
          ? comparePartialDates(String(a), String(b))
          : natural(String(a), String(b));
    return desc ? -c : c;
  };
}

const catalog = await catalogOf(FIXTURE);
const { index } = catalog.current;
const rowsOf = (ids: readonly string[]): Row[] => ids.map((id) => madeRow(id));
/** Designators the test catalog lacks: numbers of every length, a letter after a number, small letters. */
const MADE_UP = ["ZZ-10", "ZZ-9", "zz-2", "ZZ-100", "ZZ-9a", "ZY-1", "ZZ-09", "ZZ-1"];
/** Models the test catalog lacks, the same way; the last has none, so its model is its designator. */
const MADE_UP_MODELS: ProductRow[] = [
  madeRow("ZX-1", { model: "N9" }),
  madeRow("ZX-2", { model: "n2" }),
  madeRow("ZX-3", { model: "3310" }),
  madeRow("ZX-4", { model: "N10b" }),
  madeRow("ZX-5", { model: "N10" }),
  madeRow("ZX-6", { model: "N100" }),
  madeRow("ZX-7"),
];

const packages = (n: number): YamlMap[] => Array.from({ length: n }, (_, i) => ({ file: `p${i}.exe` }));
/** Builds the test catalog lacks: no, one and three packages; no version; no date; a date the column cannot read. */
const MADE_UP_BUILDS: YamlMap[] = [
  { of: "ZX-1", version: "9.99", date: "01-02-05", decrypt: "supported", packages: packages(0) },
  { of: "ZX-2", version: "10.0", date: "15-Mar-05", decrypt: "partial", packages: packages(1) },
  { of: "ZX-3", version: "", date: "2005", decrypt: "", packages: packages(3) },
  { of: "ZX-4", version: "V 2.1", date: "", decrypt: "refused", packages: packages(3) },
];

const builds = [
  ...index.products.flatMap((p) => {
    const doc = catalog.product(p.id)?.builds;
    return maps(doc?.builds).map((b) => ({ ...b, of: p.id }));
  }),
  ...MADE_UP_BUILDS,
].reverse();
const buildName = (b: YamlMap) => `${text(b.of)} ${text(b.version)} ${text(b.date)} (${maps(b.packages).length})`;

interface Cases {
  designators: { input: string[]; sorted: string[] };
  made_up: { input: string[]; sorted: string[] };
  models: { input: string[]; sorted: string[] };
  builds: { input: string[] } & Record<string, string[]>;
}

const SORTS: BuildSort[] = ["version", "date", "decrypt", "packages"];

function measure(): Cases {
  const products = [...index.products].reverse();
  const models = [...products, ...MADE_UP_MODELS];
  const modelName = (r: ProductRow) => `${r.id} ${r.model}`;
  const out: Cases = {
    designators: { input: products.map((p) => p.id), sorted: [...products].sort(byDesignator).map((r) => r.id) },
    made_up: {
      input: MADE_UP,
      sorted: rowsOf(MADE_UP)
        .sort(byDesignator)
        .map((r) => r.id),
    },
    models: { input: models.map(modelName), sorted: [...models].sort(byModel).map(modelName) },
    builds: { input: builds.map(buildName) },
  };
  for (const by of SORTS) {
    for (const desc of [false, true])
      out.builds[`${desc ? "-" : ""}${by}`] = [...builds].sort(byBuild(by, desc)).map(buildName);
  }
  return out;
}

const FILE = join(dirname(fileURLToPath(import.meta.url)), "sort-cases.json");

describe("the natural orders", () => {
  const now = measure();
  writeCases(FILE, now);
  const pinned = readCases(FILE) as Cases;

  it("sorts the product types by designator, numbers by value", () => {
    expect(now.designators).toEqual(pinned.designators);
    expect(now.made_up).toEqual(pinned.made_up);
  });

  it("sorts the models by name, numbers by value", () => {
    expect(now.models).toEqual(pinned.models);
  });

  it("sorts the builds by each column, either way, the empty last", () => {
    expect(now.builds).toEqual(pinned.builds);
    expect(Object.keys(pinned.builds)).toHaveLength(1 + 2 * SORTS.length);
    expect(pinned.builds.input.length).toBeGreaterThan(5);
  });

  it("pins no order its input already had", () => {
    expect(now.designators.sorted).not.toEqual(now.designators.input);
    expect(now.made_up.sorted).not.toEqual(now.made_up.input);
    expect(now.models.sorted).not.toEqual(now.models.input);
    for (const by of SORTS) {
      expect(now.builds[by]).not.toEqual(now.builds.input);
      expect(now.builds[`-${by}`]).not.toEqual(now.builds.input);
      expect(now.builds[`-${by}`]).not.toEqual(now.builds[by]);
    }
  });
});

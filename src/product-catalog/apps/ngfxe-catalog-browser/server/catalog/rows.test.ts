// SPDX-License-Identifier: MPL-2.0
// From the files to the rows: the app's readings of the catalog's words (the bands, a year), a product type's row
// against every field `productCatalogue` lists, and an inventory item's row.
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { cellsOf, factsOf } from "../../src/model/facts.ts";
import { hardwareCatalogue, productCatalogue } from "../../src/model/fields.ts";
import type { YamlMap } from "../../src/model/wire.ts";
import { itemText, productText } from "../../src/model/rowText.ts";
import { cellOf } from "../../src/model/wire.ts";
import { FIXTURE, fieldsOf } from "../../test/support.ts";
import { parseYaml } from "../yaml.ts";
import { inventoryOf, itemRow } from "./inventory.ts";
import { deepText } from "./queries.ts";
import { productRow } from "./rows.ts";
import { bandsOf, earliestYear } from "./statements.ts";

const read = (rel: string): YamlMap => parseYaml(readFileSync(join(FIXTURE, rel), "utf8"));
const inventory = inventoryOf(read("hardware.yaml"));
const index = read("index.yaml");
const entry = (folder: string) => (index.products as YamlMap[]).find((p) => p.folder === folder) ?? null;
const row = (folder: string) =>
  productRow(
    { folder, index: entry(folder), facts: read(`${folder}/facts.yaml`), builds: read(`${folder}/builds.yaml`) },
    inventory,
  );

describe("the bands a Radio statement names", () => {
  it("reads a system's name and the band numbers after it", () => {
    for (const [statement, bands] of [
      ["tri-band EGSM 900 / GSM 1800 / GSM 1900; GPRS", ["GSM 900", "GSM 1800", "GSM 1900"]],
      [
        "GSM 850 / 900 / 1800 / 1900, EDGE (EGPRS) and GPRS multislot class 10; power class 4 (900), class 1 (1800 / 1900); no WCDMA",
        ["GSM 850", "GSM 900", "GSM 1800", "GSM 1900"],
      ],
      [
        "EGSM 850/900/1800/1900 + WCDMA 900/2100 (bands VIII and I) with HSDPA up to 3.6 Mbit/s; WCDMA 384/384 kbit/s",
        ["GSM 850", "GSM 900", "GSM 1800", "GSM 1900", "WCDMA 900", "WCDMA 2100"],
      ],
      [
        "dual band E-GSM 900 / GSM 1800; GSM 900 output 2 W (15 power levels), GSM 1800 1 W (16 levels)",
        ["GSM 900", "GSM 1800"],
      ],
      ["GSM E900/1800 dual band; AMR/HR/FR/EFR codecs", ["GSM 900", "GSM 1800"]],
      [
        "GSM/GPRS/EGPRS 850/900/1800/1900 + WCDMA VIII (900) / II (1900) / I (2100)",
        ["GSM 850", "GSM 900", "GSM 1800", "GSM 1900"],
      ],
      ["EGSM900/GSM1800/GSM1900", ["GSM 900", "GSM 1800", "GSM 1900"]],
      ["CDMA 800 / AMPS 800", ["CDMA 800", "AMPS 800"]],
      ["TDMA 800 single band + AMPS", ["TDMA 800"]],
      ["GSM 900/1800MHz", ["GSM 900", "GSM 1800"]],
    ] as const) {
      expect(bandsOf(statement), statement).toEqual(bands);
    }
  });

  it("takes no number that is not a system's band", () => {
    // no system named before the numbers; a rate, a level and a part number are not bands; a system with no number
    for (const statement of [
      "800 MHz single band",
      "900/1800 dual band",
      "GSM, 15 power levels, part 1800900",
      "CDMA (N2200)",
      "GSM",
      "",
    ]) {
      expect(bandsOf(statement), statement).toEqual([]);
    }
  });
});

describe("a year, the statements", () => {
  it("finds the earliest year a Dates statement names, and none in a number that is not a year", () => {
    const facts = (value: string) => [{ value, evidence: "[C:fw]" }];
    expect(earliestYear(facts("L3/L4 Issue 1 2004-04; schematics 1.0 14.08.2003; L1/L2 4.0 24.09.2007"))).toBe(2003);
    expect(earliestYear(facts("L3/L4 manual (part no. 9254056) original issue 09/2006"))).toBe(2006);
    expect(earliestYear(facts("L3/L4 manual Issue 2 dated 09/00"))).toBeNull();
    expect(earliestYear([{ value: null, evidence: "[U]" }])).toBeNull();
    expect(earliestYear([...facts("issued 1999"), ...facts("reissued 2001")])).toBe(1999);
  });

  it("reads a cell as its statements: a fact, or a list of facts", () => {
    expect(factsOf({ value: "x", evidence: "[D]", note: "n" })).toEqual([{ value: "x", evidence: "[D]", note: "n" }]);
    expect(
      factsOf([
        { value: "x", evidence: "[D]" },
        { value: null, evidence: "[U]", source: "s" },
      ]),
    ).toEqual([
      { value: "x", evidence: "[D]" },
      { value: null, evidence: "[U]", source: "s" },
    ]);
    // a picture's record is a mapping, not a fact; a scalar is not one either
    expect(factsOf({ file: "dct4/a100-za1/lead.webp" })).toEqual([]);
    expect(factsOf("x")).toEqual([]);
    expect(factsOf(undefined)).toEqual([]);
    const cells = cellsOf(read("dct4/a100-za1/facts.yaml"));
    expect(cells.map(([key]) => key)).toContain("identity.announced");
    expect(cells.map(([key]) => key)).not.toContain("identity.photo");
    // the account's paragraphs (a folded block, read whole) and the specification are cells
    expect(cells.find(([key]) => key === "about.overview")?.[1][0]?.value).toMatch(
      /^The A100 was an invented bar phone .* and a wallet for passwords\.$/,
    );
    expect(cells.find(([key]) => key === "spec.weight")?.[1][0]?.value).toBe("92 g");
    expect(cells.find(([key]) => key === "parts.display")?.[1][0]?.value).toBe(
      "130x130 passive-matrix colour, 4096 colours",
    );
  });
});

describe("a product type's row", () => {
  it("holds every field the catalogue lists, each of the catalogue's type", () => {
    const catalogue = productCatalogue({ inventory });
    // fields made elsewhere: the picture, account, specification and model fields need the other folders (`reading.ts`,
    // tested in catalog.test.ts); `shared` and `similarity` are the page's
    const elsewhere = new Set([
      "photo",
      "photo_of",
      "shared",
      "similarity",
      "account",
      "notable_count",
      "spec_known",
      "spec_count",
      "market",
      "price",
      "predecessor",
      "successor",
      "picture_views",
      "colours",
      "types",
      "model_types",
      "variant_of",
    ]);
    for (const folder of ["dct4/a100-za1", "dct4/e600-ze9", "bb5/n20-yb200", "dct3/3001-xa2"]) {
      const r = row(folder);
      for (const def of catalogue.fields) {
        if (def.lazy === true || elsewhere.has(def.id)) continue;
        const v = cellOf(r, def.id);
        expect(v, `${folder}: ${def.id}`).not.toBeUndefined();
        if (v === null) continue;
        const kind = Array.isArray(v) ? "list" : typeof v;
        const wanted = {
          text: "string",
          enum: "string",
          date: "string",
          list: "list",
          items: "list",
          products: "list",
          number: "number",
          bool: "boolean",
        }[def.type];
        expect(kind, `${folder}: ${def.id}`).toBe(wanted);
      }
    }
    // every hardware kind of the inventory is a field, and the fact cells are lazy columns
    expect(catalogue.get("hw.rf")?.type).toBe("items");
    expect(catalogue.get("rf")?.id).toBe("hw.rf");
    expect(catalogue.get("soc")?.id).toBe("hw.soc");
    expect(catalogue.get("pmic")?.id).toBe("pmic");
    expect(catalogue.get("parts.display")).toMatchObject({ lazy: true, title: "Display" });
    expect(catalogue.get("identity.released")).toMatchObject({ lazy: true, title: "Released" });
  });

  it("is the summary as written, the generator's fields copied, and the app's readings beside", () => {
    const r = row("dct4/a100-za1");
    expect(fieldsOf(r)).toMatchObject({
      id: "ZA-1",
      designator: "ZA-1",
      model: "A100",
      names: ["A100"],
      folder: "dct4/a100-za1",
      generation: "dct4",
      family: "upp",
      nodes: ["upp"],
      arrangement: "upp",
      radio: ["gsm"],
      category: "phone",
      main_asic: ["ZED8 v2.2"],
      pmic: ["POW-K v4.4"],
      ui: "S40 1st",
      census: "joined",
      builds: 2,
      firmware: true,
      depth: null,
      documents: "full",
      // the generator's
      conflicts: 0,
      unknown_cells: expect.arrayContaining(["identity.relations"]) as unknown,
      // the dates, as their sources give them
      announced: "2003-06-17",
      released: "2003-11",
      announced_year: 2003,
      announced_quarter: "2003-Q2",
      released_year: 2003,
      released_quarter: "2003-Q4",
      first_build: "2004-03-26",
      last_build: "2005-10-28",
      year: 2003,
      year_basis: "released",
      // the hardware list, whole and by kind
      hardware_count: 10,
      "hw.soc": ["zed8-v2"],
      "hw.rf": ["rf-alpha"],
      "hw.camera": ["cam-cif"],
      "hw.bluetooth": [],
      // read from the cells
      bands: ["GSM 900", "GSM 1800", "GSM 1900"],
      decrypt: ["supported"],
      asic_ids: ["0120"],
      flash_ids: ["0020:88BE", "0089:8808"],
    });
    expect(r.cells.kinds).toEqual([
      "soc",
      "core",
      "dsp",
      "pmic",
      "rf",
      "memory",
      "display",
      "display-driver",
      "camera",
      "fm",
    ]);
    expect(r.cells.evidence).toEqual(expect.arrayContaining(["[C]", "[C:fw]", "[W]", "[U]", "[D]"]));
    // free text matches the names, and each part under every name the inventory gives it
    const text = productText(r, new Map(inventory.items.map((i) => [i.id, i])));
    for (const word of ["za-1", "nokia a100", "zed8 v2.2", "alpha618", "9200001", "fm-one receiver"])
      expect(text, word).toContain(word);
    expect(text).not.toContain("torch");
  });

  it("takes a year from what there is: the release, the announcement, the first build, the documents", () => {
    expect(fieldsOf(row("dct4/a200-za3"))).toMatchObject({
      announced: "2004",
      released: null,
      announced_quarter: null,
      year: 2004,
      year_basis: "announced",
    });
    expect(fieldsOf(row("dct4/c400-communicator-zc5"))).toMatchObject({
      announced: null,
      first_build: "2004-06-14",
      year: 2004,
      year_basis: "first build",
    });
    expect(fieldsOf(row("dct3/3001-xa2"))).toMatchObject({ first_build: null, year: 1998, year_basis: "documents" });
    expect(fieldsOf(row("dct4/e600-ze9"))).toMatchObject({
      year: null,
      year_basis: null,
      arrangement: null,
      family: "unknown",
      firmware: false,
      builds: null,
    });
    // a build's date as its image prints it: day, month, year in four forms
    expect(fieldsOf(row("dct4/a110-za2"))).toMatchObject({
      first_build: "2004-05-11",
      last_build: "2005-11-17",
      decrypt: ["supported", "partial"],
    });
    expect(fieldsOf(row("dct3/3000-xa1"))).toMatchObject({ first_build: "1999-09-03", year: 1999 });
  });

  it("stands on the index's entry where facts.yaml was not read, and on the files alone where the index has none", () => {
    const fromIndex = productRow(
      { folder: "dct4/a100-za1", index: entry("dct4/a100-za1"), facts: null, builds: null },
      inventory,
    );
    expect(fieldsOf(fromIndex)).toMatchObject({
      id: "ZA-1",
      model: "A100",
      family: "upp",
      conflicts: 0,
      hardware_count: 10,
      "hw.rf": ["rf-alpha"],
      statements: 0,
      first_build: null,
    });
    const noIndex = productRow(
      { folder: "dct4/a100-za1", index: null, facts: read("dct4/a100-za1/facts.yaml"), builds: null },
      inventory,
    );
    expect(fieldsOf(noIndex)).toMatchObject({
      id: "ZA-1",
      model: "A100",
      unknown_cells: [],
      conflicts: null,
      hardware_count: 10,
    });
  });

  it("gathers every statement and note for the deep search, and no source", () => {
    const deep = deepText(read("dct4/a110-za2/facts.yaml"));
    for (const words of [
      "a torch",
      "same engine as the a100",
      "the parts list names alpha618, a bulletin beta73",
      "which radio chip a given hardware id carries",
    ]) {
      if (words === "a torch") expect(deep).not.toContain(words);
      else expect(deep, words).toContain(words);
    }
    expect(deep).not.toContain("a made-up manual p. 1");
    expect(deepText(read("dct4/a100-za1/facts.yaml"))).toContain("a remark the search can find");
    expect(deepText(null)).toBe("");
  });
});

describe("an inventory item's row", () => {
  const products = new Map(
    [
      "dct4/a100-za1",
      "dct4/a110-za2",
      "dct4/a200-za3",
      "dct4/b300-zb10",
      "dct4/c400-communicator-zc5",
      "dct4/d500-zd7",
      "bb5/n10-ya100",
    ].map((f) => {
      const r = row(f);
      return [r.id, r];
    }),
  );
  const of = (id: string) => {
    const item = inventory.items.find((i) => i.id === id);
    if (item === undefined) throw new Error(id);
    return itemRow(item, products);
  };

  it("holds every field the catalogue lists", () => {
    const catalogue = hardwareCatalogue({ inventory });
    const r = of("zed8-v2");
    for (const def of catalogue.fields) expect(cellOf(r, def.id), def.id).not.toBeUndefined();
    expect(catalogue.get("kind")?.labels?.rf).toBe("RF ICs");
  });

  it("says what processor it has, where it has one", () => {
    expect(fieldsOf(of("bt-one"))).toMatchObject({
      processor: true,
      processor_program: "on-chip",
      processor_isa: "arm",
    });
    expect(fieldsOf(of("rf-alpha"))).toMatchObject({ processor: false, processor_program: null, processor_isa: null });
  });

  it("counts who carries it: the product types, their generations and families", () => {
    expect(fieldsOf(of("zed8-v2"))).toMatchObject({
      product_count: 4,
      products: ["ZA-1", "ZA-2", "ZC-5", "ZD-7"],
      generations: ["dct4"],
      families: ["upp"],
    });
    expect(fieldsOf(of("bt-one"))).toMatchObject({
      product_count: 3,
      generations: ["dct4", "bb5"],
      families: ["tiku", "upp", "rap"],
    });
    expect(itemText(of("rf-alpha"), new Map(inventory.kinds.map((k) => [k.id, k])))).toContain("9200001");
  });
});

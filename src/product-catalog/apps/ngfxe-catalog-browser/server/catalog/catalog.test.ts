// SPDX-License-Identifier: MPL-2.0
// Reading the catalog: the test catalog whole, and copies with faults (a file that does not parse, an unknown key, files
// that disagree, a stale index), each reported with its path and reason while the rest is shown.
import { rmSync } from "node:fs";
import { join } from "node:path";

import { afterAll, describe, expect, it } from "vitest";

import { productCatalogue } from "../../src/model/fields.ts";
import { cellOf } from "../../src/model/wire.ts";
import { FIXTURE, catalogOf, cleanup, copyOfFixture, edit, fieldsOf } from "../../test/support.ts";

afterAll(cleanup);

const fixture = await catalogOf(FIXTURE);

describe("the test catalog, read whole", () => {
  const catalog = fixture;
  const { index } = catalog.current;

  it("lists every product type in the index's order, the inventory and the corrections, with no problem", () => {
    expect(index.problems).toEqual([]);
    expect(index.products.map((p) => p.id)).toEqual([
      "XA-1",
      "XA-2",
      "ZA-1",
      "ZA-2",
      "ZA-3",
      "ZB-10",
      "ZC-5",
      "ZD-7",
      "ZE-9",
      "YA-100",
      "YA-101",
      "YB-200",
    ]);
    expect(index.items.map((i) => i.id)).toEqual(index.inventory.items.map((i) => i.id));
    expect(index.inventory.families.map((f) => f.id)).toEqual(["mad", "upp", "tiku", "rap"]);
    // a family's page where its generation's folder holds one
    expect(index.inventory.families.map((f) => f.page)).toEqual([null, null, "dct4/family-tiku.md", null]);
    expect(index.inventory.nodes).toHaveLength(6);
    expect(index.inventory.kinds).toHaveLength(11);
    expect(index.inventory.items.find((i) => i.id === "cam-2mp")?.processor).toEqual({
      isa: null,
      program: "host-loaded",
      interface: "a serial camera bus",
      needed_for: "the camera application",
    });
    expect(Object.keys(index.corrections)).toEqual([
      "not_products",
      "documents_only",
      "other_platforms",
      "locked_shelves",
      "family_corrections",
    ]);
    expect(index.corrections.locked_shelves?.[0]).toMatchObject({
      shelf: "B300 ZB-10.zip",
      packages: 9,
      product_types: ["ZB-10"],
    });
    expect(index.files).toEqual({ facts: 12, builds: 12, photos: 0 });
    expect(index.schema_version).toBe(7);
    expect(index.reading).toMatch(/-1$/);
    expect(index.root).toBe(FIXTURE);
  });

  it("sends typed rows: the members every page reads, and the other fields in cells", () => {
    const members = ["cells", "date", "family", "fold", "folder", "generation", "id", "model", "picture", "sameAs"];
    members.push("types", "variantOf", "year");
    for (const r of index.products) expect(Object.keys(r).sort(), r.id).toEqual(members.sort());
    for (const r of index.items) expect(Object.keys(r).sort(), r.id).toEqual(["cells", "id", "kind", "name"]);
    expect(index.format).toBe(1);
    // the A110 shows the A100's account by `same_as`, and folds under it
    expect(index.products.find((p) => p.id === "ZA-2")).toMatchObject({
      sameAs: "ZA-1",
      fold: "ZA-1",
      variantOf: "ZA-1",
    });
  });

  it("gives a product type whole, a cell of every product type, the deep text and an item's carriers", () => {
    const detail = catalog.product("ZA-2");
    expect(detail).toMatchObject({
      id: "ZA-2",
      folder: "dct4/a110-za2",
      files: ["builds.yaml", "facts.yaml"],
      photo_of: null,
    });
    expect(detail?.folder_path.replaceAll("\\", "/").endsWith("/catalog/dct4/a110-za2")).toBe(true);
    expect(Object.keys(detail?.facts ?? {})).toEqual([
      "schema",
      "summary",
      "about",
      "spec",
      "photos",
      "identity",
      "silicon",
      "memory",
      "parts",
      "boards",
      "firmware",
      "hardware",
      "open_questions",
      "sources",
    ]);
    expect((detail?.builds?.builds as unknown[]).length).toBe(3);
    expect(catalog.product("NOPE-1")).toBeNull();

    const display = catalog.cells("parts.display");
    expect(display?.["ZA-1"]).toEqual([
      { value: "130x130 passive-matrix colour, 4096 colours", evidence: "[C:fw]", source: "a made-up manual p. 1" },
    ]);
    expect(display?.["ZE-9"]).toEqual([{ value: null, evidence: "[U]", note: "not read" }]);
    // every product type has the cell; five have a date in it, the rest an unknown
    const released = Object.entries(catalog.cells("identity.released") ?? {});
    expect(released.length).toBe(12);
    expect(released.filter(([, sts]) => sts.some((st) => st.value !== null)).map(([d]) => d)).toEqual([
      "ZA-1",
      "ZA-2",
      "ZD-7",
      "YA-100",
      "YA-101",
    ]);
    for (const not of ["summary.model", "parts", "parts.display.value", "../x.y", "hardware.item"])
      expect(catalog.cells(not), not).toBeNull();

    expect(catalog.deepText()["ZA-1"]).toContain("a torch on a spare line");
    expect(Object.keys(catalog.deepText())).toHaveLength(12);

    expect(catalog.carriers("rf-beta")).toEqual([
      { id: "ZA-2", basis: "documents", from: ["silicon.rf"] },
      { id: "ZA-3", basis: "documents", from: ["silicon.rf"] },
    ]);
    expect(catalog.carriers("nothing")).toEqual([]);
  });
});

describe("the lists' readings of schema 5", () => {
  const { index } = fixture.current;
  const row = (id: string) => index.products.find((p) => p.id === id);

  it("holds every field the catalogue lists on every row", () => {
    const catalogue = productCatalogue(index);
    const page = new Set(["shared", "similarity"]);
    for (const r of index.products)
      for (const def of catalogue.fields)
        if (def.lazy !== true && !page.has(def.id)) expect(cellOf(r, def.id), `${r.id}: ${def.id}`).not.toBeUndefined();
  });

  it("reads the specification's keys, the account and the cells known through `same_as`, and the lineage", () => {
    expect(fieldsOf(row("ZA-1"))).toMatchObject({
      form_factor: "bar",
      line: "A-series",
      weight_g: 92,
      size_mm: "107 x 45 x 19",
      volume_cc: 76,
      battery_mah: 720,
      account: ["overview", "lineup", "design", "inside", "notable"],
      notable_count: 1,
      spec_count: 7,
      successor: ["ZA-3"],
      predecessor: [],
      market: null,
    });
    expect(row("ZA-1")?.cells.spec_known).toEqual([
      "form_factor",
      "dimensions",
      "weight",
      "display",
      "battery",
      "line",
      "successor",
    ]);
    // the A110 inherits the A100's (`same_as`) beside its own market and paragraph
    expect(fieldsOf(row("ZA-2"))).toMatchObject({
      account: ["overview", "lineup", "design", "inside", "variant", "notable"],
      market: "the Americas",
      successor: ["ZA-3"],
    });
    expect(fieldsOf(row("ZA-3"))).toMatchObject({ predecessor: ["ZA-1"], weight_g: 88, account: [], spec_count: 4 });
    // no account or specification: empty lists, an unknown market
    expect(fieldsOf(row("ZE-9"))).toMatchObject({
      account: [],
      spec_known: [],
      spec_count: 0,
      market: null,
      picture_views: [],
    });
  });

  it("reads a cell of the account or the specification through its `same_as`, each inherited statement said whose", async () => {
    const catalog = await catalogOf(FIXTURE);
    expect(catalog.cells("spec.weight")?.["ZA-2"]).toEqual([
      { value: "92 g", evidence: "[W]", source: "maker-2003-06-17", from: "ZA-1" },
    ]);
    expect(catalog.cells("spec.market")?.["ZA-2"]?.[0]).not.toHaveProperty("from");
    // a section whole: every statement of its cells, for `about~word`
    const about = catalog.cells("about");
    expect(about?.["ZA-2"]?.map((s) => s.value?.slice(0, 18))).toContain("The A100 for the 8");
    expect(about?.["ZA-2"]?.some((s) => s.from === "ZA-1")).toBe(true);
    expect(catalog.cells("identity")).toBeNull();
    expect(catalog.cells("about.")).toBeNull();
  });
});

describe("a catalog with something wrong in it", () => {
  it("lists a product type whose facts.yaml does not parse from its index entry, and says which line", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', "model: A100");
    const { index } = (await catalogOf(root)).current;
    expect(index.problems).toEqual([
      {
        level: "error",
        kind: "unreadable",
        file: "dct4/a100-za1/facts.yaml",
        message:
          "line 6: `A100` is not a quoted string, an integer, null, true, false or [] (strings are always double-quoted)",
      },
    ]);
    expect(index.products).toHaveLength(12);
    expect(fieldsOf(index.products.find((p) => p.id === "ZA-1"))).toMatchObject({
      model: "A100",
      conflicts: 0,
      statements: 0,
      first_build: "2004-03-26",
    });
    expect(index.files.facts).toBe(11);
  });

  it("shows a file the schema would refuse, with every finding at its key", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a100-za1/facts.yaml", 'category: "phone"', 'category: "phablet"\n  colour: "blue"');
    edit(root, "dct4/a100-za1/builds.yaml", 'decrypt: "supported"', 'decrypt: "cracked"');
    edit(root, "hardware.yaml", 'program: "host-loaded"', 'program: "rom"');
    const { index } = (await catalogOf(root)).current;
    const said = index.problems.map((p) => `${p.level} ${p.kind} ${p.file} ${p.at ?? ""}: ${p.message}`);
    expect(said).toContain(
      "warning schema dct4/a100-za1/facts.yaml summary.category: `phablet` is not one of phone, car-phone, terminal",
    );
    expect(
      said.some((s) => s.startsWith("warning schema dct4/a100-za1/facts.yaml summary: unknown key `colour`")),
    ).toBe(true);
    expect(
      said.some((s) =>
        s.startsWith("warning schema dct4/a100-za1/builds.yaml builds[0].decrypt: `cracked` is not one of"),
      ),
    ).toBe(true);
    expect(
      said.some((s) => s.startsWith("warning schema hardware.yaml items[21].processor.program: `rom` is not one of")),
    ).toBe(true);
    // the product type is shown as its file has it
    expect(fieldsOf(index.products.find((p) => p.id === "ZA-1"))).toMatchObject({
      category: "phablet",
      decrypt: ["cracked", "supported"],
    });
  });

  it("says where the index has not followed an edit, and shows the file's own summary", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a200-za3/facts.yaml", 'ui: "S40 2nd"', 'ui: "S40 3rd"');
    const { index } = (await catalogOf(root)).current;
    expect(index.problems).toHaveLength(1);
    expect(index.problems[0]).toMatchObject({ level: "warning", kind: "stale-index", file: "index.yaml" });
    expect(index.problems[0]?.message).toContain("`ZA-3`: `ui` differs from dct4/a200-za3/facts.yaml");
    expect(fieldsOf(index.products.find((p) => p.id === "ZA-3"))).toMatchObject({ ui: "S40 3rd", conflicts: 0 });
  });

  it("finds files that disagree: a folder the index does not list, one it lists that is gone, an unknown item, a family, a node", async () => {
    const root = copyOfFixture();
    rmSync(join(root, "bb5/n20-yb200"), { recursive: true });
    edit(root, "index.yaml", 'folder: "dct3/3001-xa2"', 'folder: "dct3/3001-xa9"');
    edit(root, "dct4/a200-za3/facts.yaml", 'item: "rf-beta"', 'item: "rf-gamma"');
    edit(root, "dct4/b300-zb10/facts.yaml", 'family: "tiku"', 'family: "tiki"');
    edit(root, "dct4/c400-communicator-zc5/facts.yaml", '- "omap1"', '- "omap9"');
    edit(root, "dct4/d500-zd7/builds.yaml", 'designator: "ZD-7"', 'designator: "ZD-8"');
    const { index } = (await catalogOf(root)).current;
    const said = index.problems.map((p) => `${p.kind} ${p.file}: ${p.message}`);
    for (const wanted of [
      "between-files index.yaml: lists the folder `bb5/n20-yb200`, which has no facts.yaml",
      "between-files index.yaml: lists the folder `dct3/3001-xa9`, which has no facts.yaml",
      "stale-index index.yaml: does not list the folder `dct3/3001-xa2`",
      "between-files dct4/a200-za3/facts.yaml: carries `rf-gamma`, which hardware.yaml does not list: add what is missing there, or correct the hardware list",
      "between-files dct4/b300-zb10/facts.yaml: the family `tiki` is not a family of `dct4` in hardware.yaml: add it there, or correct the family",
      "between-files dct4/c400-communicator-zc5/facts.yaml: the node `omap9` is not a node of hardware.yaml: add it there, or correct the nodes",
      "between-files dct4/d500-zd7/builds.yaml: is for `ZD-8` and the folder's facts.yaml for `ZD-7`: make the two designators the same",
      "between-files hardware.yaml: `rf-beta`'s `products` list does not match the product types' hardware lists (2 listed, 1 carry it)",
    ]) {
      expect(
        said.some((s) => s.startsWith(wanted)),
        `${wanted}\n${said.join("\n")}`,
      ).toBe(true);
    }
    // the folder the index does not list is shown last, without the generator's fields
    expect(fieldsOf(index.products.at(-1))).toMatchObject({ id: "XA-2", conflicts: null, family: "mad" });
    expect(index.products).toHaveLength(11);
  });

  it("holds the files to the schema it was built with, SCHEMA.md or none, and shows nothing when the folder is not there", async () => {
    const root = copyOfFixture();
    rmSync(join(root, "SCHEMA.md"));
    edit(root, "dct4/a100-za1/facts.yaml", 'category: "phone"', 'category: "pager"');
    const { index } = (await catalogOf(root)).current;
    expect(index.problems).toEqual([
      {
        level: "warning",
        kind: "schema",
        file: "dct4/a100-za1/facts.yaml",
        at: "summary.category",
        message: "`pager` is not one of phone, car-phone, terminal",
      },
      // the index is held to the file
      expect.objectContaining({ kind: "stale-index" }),
    ]);
    expect(index.products).toHaveLength(12);

    const gone = (await catalogOf(join(root, "nowhere"))).current.index;
    expect(gone.products).toEqual([]);
    expect(gone.problems[0]).toMatchObject({ level: "error", kind: "unreadable", file: "." });
    expect(gone.problems.map((p) => p.file)).toEqual([
      ".",
      "hardware.yaml",
      "corrections.yaml",
      "sources.yaml",
      "index.yaml",
    ]);
  });

  it("says a schema newer than it knows, and two versions in one catalog", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a100-za1/builds.yaml", "schema: 7", "schema: 8");
    const said = (await catalogOf(root)).current.index.problems.map((p) => p.message);
    expect(said.some((s) => s.startsWith("the files state more than one schema version (7, 8)"))).toBe(true);
    expect(said.some((s) => s.startsWith("schema 8 is newer than this browser's (7)"))).toBe(true);
  });

  it("lists one designator once, and says which folder is left out", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a110-za2/facts.yaml", 'designator: "ZA-2"', 'designator: "ZA-1"');
    const { index } = (await catalogOf(root)).current;
    expect(index.products.filter((p) => p.id === "ZA-1")).toHaveLength(1);
    expect(
      index.problems.some(
        (p) => p.level === "error" && p.message.includes("the designator `ZA-1` is also the folder `dct4/a100-za1`'s"),
      ),
    ).toBe(true);
  });
});

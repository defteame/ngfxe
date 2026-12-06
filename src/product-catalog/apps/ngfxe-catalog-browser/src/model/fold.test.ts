// SPDX-License-Identifier: MPL-2.0
// Folding variants under their model: which types form a model and which leads it, folded rows, short designator
// lists; over small inputs, then the test catalog's rows.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf, examplesFixture, madeRow } from "../../test/support.ts";
import { type FoldInput, foldKey, foldRows, membersOf, modelsOf, typesParts, typesWords } from "./fold.ts";

const t = (id: string, model: string | null, more: Partial<FoldInput> = {}): FoldInput => ({
  id,
  generation: "bb5",
  model,
  sameAs: null,
  ownPictures: false,
  ...more,
});

describe("which product types are one model", () => {
  it("those sold under one model's name in one generation; the one the others name leads", () => {
    const models = modelsOf([
      t("RM-417", "5320 XpressMusic", { sameAs: "RM-409" }),
      t("RM-416", "5320 XpressMusic"),
      t("RM-409", "5320 XpressMusic", { ownPictures: false }),
      t("RM-410", "5220 XpressMusic"),
    ]);
    expect(models.get("RM-416")).toEqual({ lead: "RM-409", types: ["RM-409", "RM-416", "RM-417"] });
    expect(models.get("RM-417")?.lead).toBe("RM-409");
    expect(models.get("RM-410")).toEqual({ lead: "RM-410", types: ["RM-410"] });
  });

  it("a variant sold under another name folds under the type it names; a model `unknown` folds nothing", () => {
    const models = modelsOf([
      t("RH-19", "3100", { generation: "dct4", ownPictures: true }),
      t("RH-50", "3100b", { generation: "dct4", sameAs: "RH-19" }),
      t("NPB-1BB", "unknown", { generation: "dct3" }),
      t("NPB-1RB", "unknown", { generation: "dct3" }),
    ]);
    expect(models.get("RH-50")).toEqual({ lead: "RH-19", types: ["RH-19", "RH-50"] });
    expect(models.get("NPB-1BB")?.types).toEqual(["NPB-1BB"]);
    expect(models.get("NPB-1RB")?.types).toEqual(["NPB-1RB"]);
  });

  it("without a `same_as`, the type with pictures of its own leads, else the first by designator (numbers by value)", () => {
    expect(modelsOf([t("RH-99", "1112"), t("RH-100", "1112", { ownPictures: true })]).get("RH-99")?.lead).toBe(
      "RH-100",
    );
    expect(modelsOf([t("RH-100", "1112"), t("RH-99", "1112")]).get("RH-100")).toEqual({
      lead: "RH-99",
      types: ["RH-99", "RH-100"],
    });
    // one model name in two generations is two models
    expect(modelsOf([t("A-1", "X", { generation: "dct4" }), t("B-1", "X")]).get("A-1")?.types).toEqual(["A-1"]);
  });
});

describe("the rows a list folds", () => {
  const row = (id: string, fold: string) => madeRow(id, { fold, model: "M" });

  it("one row a model where its first type is, its lead's row where the lead is shown, the types it stands for", () => {
    const folded = foldRows([row("B-2", "B-1"), row("C-1", "C-1"), row("B-1", "B-1"), row("B-3", "B-1")]);
    expect(folded.map((r) => r.id)).toEqual(["B-1", "C-1"]);
    expect(folded.map(membersOf)).toEqual([["B-1", "B-2", "B-3"], ["C-1"]]);
    // with the lead filtered out, the first type shown stands for the model
    const without = foldRows([row("B-3", "B-1"), row("B-2", "B-1")]);
    expect(without.map((r) => [r.id, membersOf(r)])).toEqual([["B-3", ["B-3", "B-2"]]]);
    expect(foldKey(madeRow("Z-1"))).toBe("Z-1");
    expect(membersOf(madeRow("Z-1"))).toEqual(["Z-1"]);
  });

  it("writes a model's designators in few characters", () => {
    expect(typesWords(["RM-409", "RM-416", "RM-417"])).toBe("RM-409 · 416 · 417");
    expect(typesWords(["RH-19", "NHM-5"])).toBe("RH-19 · NHM-5");
    expect(typesWords(["ZA-1"])).toBe("ZA-1");
    expect(typesWords([])).toBe("");
    expect(typesParts(["RM-409", "RM-416", "NHM-5"])).toEqual(["RM-409", "416", "NHM-5"]);
    expect(typesParts([])).toEqual([]);
  });

  it("over the test catalog: the A110 shows the A100's account and folds under it", async () => {
    const { index } = (await catalogOf(FIXTURE)).current;
    const by = (id: string) => index.products.find((r) => r.id === id);
    expect(by("ZA-2")).toMatchObject({
      fold: "ZA-1",
      types: ["ZA-1", "ZA-2"],
      variantOf: "ZA-1",
      cells: { model_types: 2 },
    });
    expect(by("ZA-1")).toMatchObject({ fold: "ZA-1", types: ["ZA-1", "ZA-2"], variantOf: null });
    expect(by("YA-101")).toMatchObject({ fold: "YA-101", types: ["YA-101"], cells: { model_types: 1 } });
    expect(foldRows(index.products)).toHaveLength(11);
    // the worked examples: the 5320 XpressMusic's two types, led by the model's folder
    const examples = (await catalogOf(examplesFixture())).current.index;
    expect(examples.products.find((r) => r.id === "RM-417")).toMatchObject({
      fold: "RM-409",
      types: ["RM-409", "RM-417"],
    });
  });
});

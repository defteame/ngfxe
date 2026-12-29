// SPDX-License-Identifier: MPL-2.0
// A type sold under two names, as the gallery has it: from the factory's table (the web's generated one), listed once
// under its first name, with the other beside its designator on the model's page; a type with one name, or one known
// from the library alone before the table has come, says its designator alone.

import { beforeAll, describe, expect, it } from "vitest";

import { MockCore } from "@ngfxe/core/mock";

import type { CoreInfo, Library, Support } from "../../core/types";
import { modelLine, modelsOf, modelSummary, typeLine, type ModelOffer } from "./models";

let models: ModelOffer[];
beforeAll(async () => {
  const support: Support = await new MockCore({ macos: false }).firmware();
  models = modelsOf({ support, images: { catalog: null }, library: null });
});

const of = (product: string): ModelOffer => {
  const o = models.find((m) => m.product === product);
  if (!o) throw new Error(`${product}: not listed`);
  return o;
};

describe("a type sold under two names", () => {
  it("is one model, under its first name, and its page names the other", () => {
    const o = of("RH-19");
    expect(o.model).toBe("Nokia 3100");
    expect(models.some((m) => m.model === "Nokia 3120")).toBe(false);
    expect(typeLine(o)).toBe("RH-19 · sold as the Nokia 3120 too");
    // the card stays short: the designator alone
    expect(modelLine(o)).toBe("RH-19");
    expect(typeLine({ ...o, also: ["One", "Two"] })).toBe("RH-19 · sold as the One and the Two too");
  });

  it("leaves a type with one name, and one known before the table has come, as they were", () => {
    expect(typeLine(of("RH-20"))).toBe("RH-20");
    const library = { images: [], phones: [{ product: "RH-19", model: "Nokia 3100 (RH-19)" }] } as unknown as Library;
    const [o] = modelsOf({ support: null, images: { catalog: null }, library });
    if (!o) throw new Error("no model");
    expect(typeLine(o)).toBe("RH-19");
  });
});

describe("a host that builds no flash image", () => {
  it("offers no model's firmware for a build, and every model still", async () => {
    const support: Support = await new MockCore({ macos: false }).firmware();
    const on = (info: Pick<CoreInfo, "capabilities"> | null) =>
      modelsOf({ support, images: { catalog: null }, library: null, info }).map((o) => modelSummary(o));
    const builds = models.map((o) => modelSummary(o));
    expect(builds).toContain("Build your own");
    expect(on({ capabilities: ["build_images"] })).toEqual(builds);
    // the core has not said yet what it can do
    expect(on(null)).toEqual(builds);
    expect(on({ capabilities: [] })).toEqual(models.map(() => ""));
  });
});

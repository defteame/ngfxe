// SPDX-License-Identifier: MPL-2.0
// The phones a page offers by name (`offered.ts`): the core's table, with the families' where the flag offers them.

import { describe, expect, it } from "vitest";

import { familiesOffered } from "./families.ts";
import firmware from "./generated/firmware.json" with { type: "json" };
import { FLAGS, type FlagKey } from "./generated/protocol.ts";
import { offeredModels } from "./offered.ts";

const core = firmware.models.map((m) => m.model);
const of = (flag: FlagKey) => familiesOffered((f) => f === flag).flatMap((f) => f.table.models.map((m) => m.model));
const early = of("models.early");
const next = of("models.next");

describe("the phones a page offers", () => {
  it("are the core's and those of each family whose flag is on, the core's alone where both are off", () => {
    expect(early.length).toBeGreaterThan(0);
    const all = (...names: string[][]) => names.flat().sort((a, b) => a.localeCompare(b));
    const flags = (e: boolean, n: boolean) => ({ "models.early": e, "models.next": n });
    expect(offeredModels(flags(true, true))).toEqual(all(core, early, next));
    expect(offeredModels(flags(true, false))).toEqual(all(core, early));
    expect(offeredModels(flags(false, true))).toEqual(all(core, next));
    expect(offeredModels(flags(false, false))).toEqual(all(core));
  });

  it("follow a flag's default where the environment names no value", () => {
    const byDefault = (key: FlagKey) => FLAGS.find((f) => f.key === key)?.value.default;
    expect(typeof byDefault("models.early")).toBe("boolean");
    // no released site offers a phone still being made
    expect(byDefault("models.next")).toBe(false);
    expect(offeredModels()).toEqual(offeredModels({ "models.early": byDefault("models.early"), "models.next": false }));
    expect(offeredModels({ "images.premade": false })).toEqual(offeredModels());
  });

  it("stand in the order of their names", () => {
    const names = offeredModels({ "models.early": true, "models.next": true });
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
  });
});

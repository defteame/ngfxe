// SPDX-License-Identifier: MPL-2.0
// The phones a page offers by name (`offered.ts`): the core's table, with the families' where the flag offers them.

import { describe, expect, it } from "vitest";

import { FAMILIES } from "./families.ts";
import firmware from "./generated/firmware.json" with { type: "json" };
import { FLAGS } from "./generated/protocol.ts";
import { offeredModels } from "./offered.ts";

const core = firmware.models.map((m) => m.model);
const apart = FAMILIES.flatMap((f) => f.table.models.map((m) => m.model));

describe("the phones a page offers", () => {
  it("are the core's and the families' where the flag is on, the core's alone where it is off", () => {
    expect(apart.length).toBeGreaterThan(0);
    const on = offeredModels({ "models.early": true });
    expect(new Set(on)).toEqual(new Set([...core, ...apart]));
    expect(on).toHaveLength(core.length + apart.length);
    expect(offeredModels({ "models.early": false })).toEqual([...core].sort((a, b) => a.localeCompare(b)));
  });

  it("follow the flag's default where the environment names no value", () => {
    const early = FLAGS.find((f) => f.key === "models.early")?.value.default;
    expect(typeof early).toBe("boolean");
    expect(offeredModels()).toEqual(offeredModels({ "models.early": early }));
    expect(offeredModels({ "images.premade": false })).toEqual(offeredModels());
  });

  it("stand in the order of their names", () => {
    const names = offeredModels({ "models.early": true });
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
  });
});

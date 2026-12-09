// SPDX-License-Identifier: MPL-2.0
// A family of models still being brought up, in the store over the demo core given the family's switch: its model's
// page switches the core to the family's module where the page offers it (never where it does not), the choice kept
// for the next load while the page or the library holds the family; not while a phone runs.

import { describe, expect, it } from "vitest";

import { FAMILIES } from "@ngfxe/core";

import { FAMILY_KEY } from "../core/family";
import { createMockCore } from "../core/mock";
import type { Core } from "../core/types";
import { running, started, wait } from "../test/harness";

const FAMILY = FAMILIES[0]?.name ?? "";
const PRODUCT = FAMILIES[0]?.table.models[0]?.product ?? "";

/** The demo core with a family switch: the families it offers, and each switch it was asked for. */
function withFamilies(offered: string[]): { core: Core; asked: (string | null)[] } {
  const asked: (string | null)[] = [];
  const base = createMockCore({ tickMs: 20 });
  let family: string | null = null;
  const core: Core = Object.assign(Object.create(base) as Core, {
    family: () => family,
    families: () => offered,
    setFamily: (f: string | null) => {
      asked.push(f);
      family = f;
      return Promise.resolve();
    },
  });
  return { core, asked };
}

describe("a family of models still being brought up", () => {
  it("switches the core to its module on its model's page where the page offers it, and keeps the choice", async () => {
    const { core, asked } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().openModel(PRODUCT);
    await wait(20);
    expect(asked).toEqual([FAMILY]);
    expect(h.store.getState().family).toBe(FAMILY);
    expect(h.deps.stored.get(FAMILY_KEY)).toBe(FAMILY);
    // today's model's page asks no switch: the family's module runs every phone
    h.store.getState().openModel("RH-20");
    await wait(20);
    expect(asked).toEqual([FAMILY]);
  });

  it("is never switched to where the page does not offer it", async () => {
    const { core, asked } = withFamilies([]);
    const h = await started({ tickMs: 20 }, core);
    h.store.getState().openModel(PRODUCT);
    await wait(20);
    expect(asked).toEqual([]);
    expect(h.store.getState().family).toBeNull();
  });

  it("is not switched to while a phone runs", async () => {
    const { core, asked } = withFamilies([FAMILY]);
    const h = await started({ tickMs: 20 }, core);
    await h.store.getState().powerOn();
    await running(h);
    await h.store.getState().setFamily(FAMILY);
    expect(asked).toEqual([]);
    expect(h.store.getState().notice?.text ?? h.store.getState().message?.text).toBe("Stop the phone first");
  });
});

// SPDX-License-Identifier: MPL-2.0
// The screenshots' fixed reading (`./shots.mjs`): the test catalog's folder one name every run, outside the account's
// folders, and the clock stood still while the catalog is read, as it was after; each view named once.
import { homedir, tmpdir } from "node:os";

import { describe, expect, it } from "vitest";

import { atTime, FIXTURE_DIR, READ_AT, VIEWS } from "./shots.mjs";

describe("the catalog's screenshots", () => {
  it("write the test catalog to one folder, outside the account's", () => {
    expect(FIXTURE_DIR).toMatch(/ngfxe-catalog-shots$/);
    expect(FIXTURE_DIR.startsWith(homedir())).toBe(false);
    if (process.platform === "win32") expect(FIXTURE_DIR.startsWith(tmpdir())).toBe(false);
  });

  it("stand the clock still while the catalog is read, and give it back", async () => {
    const seen: unknown = await atTime(READ_AT, () =>
      Promise.resolve([Date.now(), new Date().toISOString(), new Date(0).getTime()]),
    );
    expect(seen).toEqual([READ_AT, "2026-01-01T12:00:00.000Z", 0]);
    expect(Date.now()).not.toBe(READ_AT);
    expect(new Date().getTime()).not.toBe(READ_AT);
  });

  it("name each view once, a strip by the control it shoots", () => {
    const names = VIEWS.map((v: { name: string }) => v.name);
    expect(new Set(names).size).toBe(names.length);
    const strips = VIEWS.filter((v: { strip?: { sel: string } }) => v.strip !== undefined);
    expect(strips.length).toBeGreaterThan(5);
    for (const v of strips) expect(v.name).toMatch(/^strip-/);
  });
});

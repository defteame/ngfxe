// SPDX-License-Identifier: MPL-2.0
// How far a phone's start is, by what it says itself.

import { describe, expect, it } from "vitest";

import { startOf } from "./power";

describe("how far a phone's start is", () => {
  it("is what the phone says, percent, and nothing where it says nothing", () => {
    const of = (starting?: number | null) =>
      startOf({ state: "running", status: { powered: true, drawn: false, starting } });
    expect([0, 7, 400, 999, 1000].map(of)).toEqual([0, 0, 40, 99, 100]);
    expect([undefined, null].map(of)).toEqual([null, null]);
  });

  it("is nothing before the phone runs, and once the display in sight has drawn", () => {
    expect(startOf({ state: "opening", status: { powered: true, drawn: false, starting: 10 } })).toBeNull();
    expect(startOf({ state: "running", status: { powered: true, drawn: true, starting: 700 } })).toBeNull();
  });
});

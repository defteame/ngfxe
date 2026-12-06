// SPDX-License-Identifier: MPL-2.0
// The top bar's room for the phone's name: whole where it fits, else left out — never cut short, whatever the type.

import { describe, expect, it } from "vitest";

import { nameShows } from "./nameRoom";

describe("the phone's name in the top bar", () => {
  it("shows whole where it fits", () => {
    // "Demo phone": 80 px
    expect(nameShows(120, 80)).toBe(true);
    expect(nameShows(80, 80)).toBe(true);
  });

  it("is left out where it does not, never cut short", () => {
    expect(nameShows(79, 80)).toBe(false);
    expect(nameShows(56, 80)).toBe(false);
    expect(nameShows(0, 80)).toBe(false);
  });
});

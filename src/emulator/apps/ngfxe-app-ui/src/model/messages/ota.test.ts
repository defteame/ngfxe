// SPDX-License-Identifier: MPL-2.0
// Where an offered app appears: the way the phone's menus name, or the browser's home page.

import { describe, expect, it } from "vitest";

import { otaAppears } from "./ota";

describe("where an offered app appears", () => {
  it("names the running phone's way to the operator's home page", () => {
    expect(otaAppears("Services › Home")).toBe(
      "The app appears on the operator's home page: on the phone, save the internet settings, then open Services › Home.",
    );
    expect(otaAppears("Web › Home")).toContain("then open Web › Home.");
  });

  it("says the browser's home page where the way is not known", () => {
    expect(otaAppears(undefined)).toContain("then open the browser's home page.");
    expect(otaAppears(undefined)).not.toContain("{home}");
  });
});

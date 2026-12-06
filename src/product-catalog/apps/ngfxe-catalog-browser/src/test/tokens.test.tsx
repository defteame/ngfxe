// SPDX-License-Identifier: MPL-2.0
// The theme's tokens as the page reads them, in each colour mode.
import { afterEach, describe, expect, it } from "vitest";

const read = (mode: "dark" | "light", name: string) => {
  document.documentElement.dataset.mode = mode;
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
};

afterEach(() => {
  delete document.documentElement.dataset.mode;
});

describe("the theme's tokens", () => {
  it("change with the colour mode", () => {
    expect(read("dark", "--background")).not.toBe("");
    expect(read("dark", "--background")).not.toBe(read("light", "--background"));
  });

  it("give the picture ground in both modes", () => {
    expect(read("dark", "--catalog-picture")).not.toBe("");
    expect(read("light", "--catalog-picture")).not.toBe("");
    expect(read("dark", "--catalog-picture")).not.toBe(read("light", "--catalog-picture"));
  });
});

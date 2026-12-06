// SPDX-License-Identifier: MPL-2.0
// The problems page over the test catalog: none, with the catalog's corrections and the photos still to take; then a
// catalog with an unreadable file and an index that has not followed an edit, each problem with its level.
import { screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, addPhoto, catalogOf, copyOfFixture, edit, sharePhoto } from "../../../test/support.ts";
import { forgetKept, renderAt } from "../../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

describe("the problems", () => {
  it("says there are none, and lists the catalog's corrections", () => {
    renderAt("/problems", catalog);
    expect(screen.getByText("No problems")).toBeDefined();
    expect(screen.getByText(/^Every file was read/).textContent).toMatch(
      /: 12 facts\.yaml files, \d+ builds\.yaml files,/,
    );
    expect(screen.getByText("Corrections: Locked shelves")).toBeDefined();
    const problems = screen.getByTestId("problems");
    expect(problems.textContent).toContain("B300 ZB-10.zip");
    expect(within(problems).getAllByRole("link", { name: "ZB-10" })[0]?.getAttribute("href")).toBe("/products/ZB-10");
    expect(screen.getByRole("link", { name: "12 product types" }).getAttribute("href")).toBe("/products?q=no:photo");
    expect(screen.getByText(/no photo/).closest("p")?.textContent).toBe(
      "12 product types of 12 show no photo, and 11 of them are phones. 0 more show a related type’s picture.",
    );
    expect(problems.querySelector("[data-level]")).toBeNull();
  });

  it("says the photos still to take with verbs that agree with their counts", async () => {
    const root = copyOfFixture();
    addPhoto(root, "dct4/a100-za1", 300, 600);
    sharePhoto(root, "dct4/a110-za2", "ZA-1");
    renderAt("/problems", await catalogOf(root));
    expect(screen.getByText(/no photo/).closest("p")?.textContent).toBe(
      "10 product types of 12 show no photo, and 9 of them are phones. 1 more shows a related type’s picture.",
    );
  });

  it("marks each problem with its level: an error, or a warning", async () => {
    const root = copyOfFixture();
    edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', "model: A100");
    edit(root, "dct4/a200-za3/facts.yaml", 'ui: "S40 2nd"', 'ui: "S40 3rd"');
    renderAt("/problems", await catalogOf(root));
    expect(screen.queryByText("No problems")).toBeNull();
    const level = (kind: string) =>
      [...document.querySelectorAll<HTMLElement>(`[data-problems=${kind}] [data-level]`)].map((row) => [
        row.dataset.level,
        row.querySelector<HTMLElement>("[data-tone]")?.dataset.tone,
        row.querySelector("[data-tone]")?.textContent,
      ]);
    expect(level("unreadable")).toEqual([["error", "error", "Error"]]);
    expect(level("stale-index")).toEqual([["warning", "warn", "Warning"]]);
    expect(document.querySelector("[data-problems=unreadable]")?.textContent).toContain("dct4/a100-za1/facts.yaml");
    // a message's code spans in the code's face, the backticks gone; its designator a link
    const stale = document.querySelector("[data-problems=stale-index] [data-level]");
    expect(stale?.textContent).not.toContain("`");
    expect([...(stale?.querySelectorAll("code") ?? [])].map((c) => c.textContent)).toEqual([
      "ZA-3",
      "ui",
      "cargo xtask catalog gen",
    ]);
    expect(stale?.querySelector("code a")?.getAttribute("href")).toBe("/products/ZA-3");
  });
});

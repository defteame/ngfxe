// SPDX-License-Identifier: MPL-2.0
// A skin's card: its actions in one row, their icons beside their words in a gallery as wide as most, their words
// alone in a phone's narrow one.

import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { SkinPackage } from "@ngfxe/core";

import { renderIn, started } from "../../test/harness";
import { SkinCard } from "./SkinCard";

const PKG: SkinPackage = {
  id: "demo-phone",
  title: "Demo Phone",
  built_in: true,
  skins: [{ id: "grey", title: "Grey", kind: "picture", swatch: null, front: "front.svg" }],
  fits: ["AB-12"],
  findings: [],
  files: [],
  front: "front.svg",
};

const nothing = () => undefined;

/** The built-in card's actions, in a gallery `narrow` or not. */
async function actions(narrow: boolean) {
  const h = await started();
  renderIn(
    h,
    <SkinCard
      pkg={PKG}
      nameOf={() => "Demo Phone (AB-12)"}
      act={{ preview: nothing, duplicate: nothing, edit: nothing, exportIt: nothing }}
      exportWords="Export…"
      narrow={narrow}
    />,
  );
  const row = screen.getByRole("article").querySelector("[data-skin-actions]");
  if (!(row instanceof HTMLElement)) throw new Error("no actions");
  return within(row).getAllByRole("button");
}

describe("a skin's card", () => {
  it("shows its actions' icons beside their words where the gallery has room", async () => {
    const buttons = await actions(false);
    expect(buttons.map((b) => b.textContent.trim())).toEqual(["Edit", "Export…", "Duplicate…"]);
    for (const b of buttons) expect(b.querySelector("svg")).not.toBeNull();
  });

  it("keeps their words without their icons in a phone's narrow gallery, so they stand in one row", async () => {
    const buttons = await actions(true);
    expect(buttons.map((b) => b.textContent.trim())).toEqual(["Edit", "Export…", "Duplicate…"]);
    for (const b of buttons) expect(b.querySelector("svg")).toBeNull();
  });
});

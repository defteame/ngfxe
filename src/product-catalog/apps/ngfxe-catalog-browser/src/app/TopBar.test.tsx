// SPDX-License-Identifier: MPL-2.0
// The top bar as every ngfxe page draws it: the wordmark at its own size (alone on a narrow bar), Settings behind the
// settings' sign, as the app's and the studio's.
import { screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { forgetKept, renderAt } from "../test/render.tsx";

const catalog = await catalogOf(FIXTURE);

afterEach(forgetKept);

describe("the top bar", () => {
  it("gives the wordmark no icon size and its words a narrow bar's fold, and shows the settings' sign on Settings", () => {
    renderAt("/", catalog);
    const name = document.querySelector("[data-top-bar] h1 a");
    expect(name?.querySelector("svg")?.getAttribute("class")).toContain("w-13.5");
    expect(name?.className).not.toMatch(/size-icon/);
    expect(name?.querySelector(".font-heading")?.className).toContain("@max-md:sr-only");
    const settings = screen.getByRole("button", { name: "Settings" });
    expect(settings.querySelector("svg")?.getAttribute("class")).toMatch(/lucide-settings-2/);
  });
});

// SPDX-License-Identifier: MPL-2.0
// A model's picture on Home's card and its page: the look its default skin names, as the Skins page lists it, fitted
// by the phone's frame in it; the phone drawn where it names none.

import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "../../app/App";
import { renderIn, started } from "../../test/harness";

describe("a model's picture", () => {
  it("is its default skin's look, fitted by the phone's frame, on Home's card and on the model's page", async () => {
    const h = await started({ tickMs: 20, skins: "library" });
    renderIn(h, <App />);
    const card = await screen.findByRole("button", { name: "Demo Phone (AB-12)" });
    // the library is asked for where none is listed yet: the picture comes with it
    const img = await waitFor(() => {
      const i = card.querySelector("[data-model-picture] img");
      if (!(i instanceof HTMLImageElement)) throw new Error("no picture yet");
      return i;
    });
    expect(card.querySelector("[data-model-picture]")).toHaveAttribute("data-model-picture", "demo-colours");
    // its tile framed by the hairline, drawn over the picture (a ring of the tile itself lay under it): its box in sight
    // under the card's hover in light too
    const tile = card.querySelector("[data-model-picture]")?.className ?? "";
    expect(tile).toContain("after:ring-border");
    expect(tile).toContain("after:absolute");
    expect(tile).not.toMatch(/(^| )ring-border/);
    expect(img.getAttribute("src")).toMatch(/^data:image\/svg\+xml/);
    expect(img).toHaveAttribute("data-frame", "40,60,520,1280");
    // the blue look's drawing (`demo-colours`' second look), not the graphite one
    expect(decodeURIComponent(img.getAttribute("src") ?? "")).toContain("#4f86e0");
    await userEvent.setup().click(card);
    const page = await screen.findByRole("heading", { level: 2, name: "Demo Phone" });
    const header = page.closest("header");
    expect(header?.querySelector("[data-model-picture] img")).toHaveAttribute("data-frame", "40,60,520,1280");
  });

  it("is the phone drawn where the model's default skin names none", async () => {
    const h = await started();
    renderIn(h, <App />);
    const card = await screen.findByRole("button", { name: "Demo Phone (AB-12)" });
    expect(card.querySelector("[data-model-picture]")).toBeNull();
    expect(card.querySelector("svg")).not.toBeNull();
    // its tile framed by the same hairline over it, so its box shows under the card's hover in light too
    expect(card.querySelector(".thumb-stage")?.className).toContain("after:ring-border");
  });
});

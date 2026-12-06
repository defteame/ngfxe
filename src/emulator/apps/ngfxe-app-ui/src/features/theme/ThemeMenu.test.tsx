// SPDX-License-Identifier: MPL-2.0
// The app's Settings menu: the appearance first (theme, accent and stage, the one in force ticked), then the page's
// own: the opt-in counts where the environment names ngfxe's gateway (off until switched on, with what they send in
// plain words) and nowhere else, and at Home the Skins page.

import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";
import type { EnvFile } from "@ngfxe/core";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";

import { resolveFlags, setPage } from "../../core/flags";
import { COUNTS_LABEL, COUNTS_NOTE } from "../../model/counts/counts";
import { COUNTS_KEY } from "../../store/counts";
import { renderIn, started } from "../../test/harness";
import { ThemeMenu } from "./ThemeMenu";

const hosted: EnvFile = {
  schema: "ngfxe.env/1",
  env: "dev",
  public: false,
  overrides: "listed",
  internet: { relay: "https://gw.example.test/api/internet/v1", wire: 1, cookie: null },
};

describe("the app's settings menu", () => {
  afterEach(() => {
    setPage(null, resolveFlags("", null, null));
  });

  it("offers the counts off where the page names ngfxe's gateway, and keeps the person's choice", async () => {
    setPage(hosted, resolveFlags("", hosted, null));
    const h = await started();
    renderIn(
      h,
      <ThemeProvider>
        <TooltipProvider>
          <ThemeMenu />
        </TooltipProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const item = await screen.findByRole("menuitemcheckbox", { name: COUNTS_LABEL });
    expect(item).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText(COUNTS_NOTE)).toBeInTheDocument();
    await user.click(item);
    expect(h.store.getState().counts).toBe(true);
    expect(h.deps.stored.get(COUNTS_KEY)).toBe("on");
  });

  it("holds the appearance, then after a line the page's own doors, on its Settings sign", async () => {
    const h = await started();
    renderIn(
      h,
      <ThemeProvider>
        <TooltipProvider>
          <ThemeMenu />
        </TooltipProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    const button = screen.getByRole("button", { name: "Settings" });
    expect(button.querySelector("svg")).toHaveClass("lucide-settings-2");
    expect(button).not.toHaveAttribute("data-popup-open");
    await user.click(button);
    const menu = await screen.findByRole("menu", { name: "Settings" });
    // open, its button keeps the open fill whatever its tooltip says
    expect(button).toHaveAttribute("data-popup-open");
    const radios = within(menu).getAllByRole("menuitemradio");
    expect(radios.map((r) => r.textContent.trim())).toEqual([
      "Dark",
      "Light",
      "System",
      "Blue",
      "Violet",
      "Emerald",
      "Amber",
      "Rose",
      "Graphite",
      "Minimal",
      "Screen light",
    ]);
    // a sign only where it is the value itself: the accents' swatches
    expect(radios.filter((r) => r.querySelector("[data-hue]") !== null)).toHaveLength(6);
    expect(radios.find((r) => r.textContent.trim() === "Dark")?.querySelector("svg.lucide-moon")).toBeNull();
    // Storage… after a line, and last: no Skin editor… (Home's bar shows its Skin editor at every width)
    const storage = within(menu).getByRole("menuitem", { name: "Storage…" });
    expect(storage.previousElementSibling).toHaveAttribute("role", "separator");
    expect(storage.nextElementSibling).toBeNull();
    expect(within(menu).queryByRole("menuitem", { name: "Skin editor…" })).toBeNull();
  });

  it("offers nothing where the page names no gateway", async () => {
    const h = await started();
    renderIn(
      h,
      <ThemeProvider>
        <TooltipProvider>
          <ThemeMenu />
        </TooltipProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await screen.findByText("Stage");
    expect(screen.queryByRole("menuitemcheckbox", { name: COUNTS_LABEL })).toBeNull();
  });
});

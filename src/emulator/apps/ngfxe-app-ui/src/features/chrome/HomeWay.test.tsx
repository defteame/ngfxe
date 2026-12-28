// SPDX-License-Identifier: MPL-2.0
// ← All phones (`./HomeWay.tsx`): its words are its name however little room it has; where they are out of sight it is
// an icon of many, never a bare arrow, and its tooltip says them.

import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";

import { HomeWay } from "./HomeWay";

/** The way back alone, its words `wide` px wide as the page lays them out. */
function way(bare: "narrow" | "always" | "never" | undefined, wide: number) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return new DOMRect(0, 0, this.tagName === "SPAN" ? wide : 32, 20);
  });
  const go = vi.fn();
  render(
    <TooltipProvider delayDuration={0}>
      <HomeWay onClick={go} {...(bare === undefined ? {} : { bare })} />
    </TooltipProvider>,
  );
  const button = screen.getByRole("button", { name: "All phones" });
  const part = (sel: string) => {
    const e = button.querySelector(sel);
    if (e === null) throw new Error(`no ${sel}`);
    return e;
  };
  return { go, button, arrow: part(".lucide-arrow-left"), icon: part(".lucide-layout-grid"), words: part("span") };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("← All phones", () => {
  it("is the arrow with its words where the bar has room, and no tooltip repeats them", async () => {
    const { go, button, arrow, icon, words } = way("never", 70);
    expect(arrow).not.toHaveClass("hidden");
    expect(icon).toHaveClass("hidden");
    expect(words).not.toHaveClass("sr-only");
    const user = userEvent.setup();
    await user.hover(button);
    await new Promise((ok) => setTimeout(ok, 50));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await user.click(button);
    expect(go).toHaveBeenCalledTimes(1);
  });

  it("is an icon of many where the bar has none, its words its name and its tooltip", async () => {
    const { button, arrow, icon, words } = way("always", 1);
    expect(arrow).toHaveClass("hidden");
    expect(icon).not.toHaveClass("hidden");
    expect(words).toHaveClass("sr-only");
    await userEvent.setup().hover(button);
    expect(await screen.findByRole("tooltip")).toHaveTextContent("All phones");
  });

  it("changes from the one to the other at a phone-sized page's width by default", () => {
    const { arrow, icon, words } = way(undefined, 70);
    expect(arrow).toHaveClass("@max-[30rem]/page:hidden");
    expect(icon).toHaveClass("hidden", "@max-[30rem]/page:block");
    expect(words).toHaveClass("@max-[30rem]/page:sr-only");
  });
});

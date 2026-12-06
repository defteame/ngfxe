// SPDX-License-Identifier: MPL-2.0
// The gallery's further specimens (`./Specimens.tsx`): the fields in their states, what is on its way, the box that
// folds, and the overlays the shot matrix opens by their buttons (`data-gallery-open`): a side sheet, a toast and the
// palette; a tooltip held open where a pointer hovers, none on a finger's board.

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { TooltipProvider } from "../components/tooltip";
import { LayoutProvider } from "../layout";
import { Specimens } from "./Specimens";

afterEach(cleanup);

function board(hover: boolean) {
  return render(
    <TooltipProvider>
      <LayoutProvider layout={{ pointer: { fine: hover, coarse: !hover, hover } }}>
        <Specimens density={hover ? "compact" : "comfortable"} />
      </LayoutProvider>
    </TooltipProvider>,
  );
}

const opener = (what: string): HTMLElement => {
  const el = document.querySelector<HTMLElement>(`[data-gallery-open="${what}"]`);
  if (el === null) throw new Error(`no button opens ${what}`);
  return el;
};

describe("the gallery's further specimens", () => {
  it("show the fields in their states and what is on its way", () => {
    board(true);
    expect(screen.getByDisplayValue("+358 40 12x").getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByDisplayValue("My 6220")).toHaveProperty("disabled", true);
    expect(document.querySelector('[data-slot="textarea"]')).not.toBeNull();
    expect(document.querySelector('[data-slot="search-field"]')).not.toBeNull();
    expect(document.querySelector('[data-slot="prefix-input"]')).not.toBeNull();
    expect(document.querySelectorAll('[data-slot="radio-group-item"]')).toHaveLength(3);
    expect(document.querySelectorAll('[data-slot="progress"]')).toHaveLength(2);
    expect(document.querySelectorAll('[data-slot="skeleton"]')).toHaveLength(3);
    // the collapsible's default look, the box
    expect(document.querySelector('[data-slot="collapsible"][data-variant="box"] summary')?.textContent).toBe(
      "What files can I use?",
    );
  });

  it("hold a tooltip open under a hovering pointer, and none on a finger's board", () => {
    board(true);
    expect(document.querySelector("[data-gallery-tooltip]")).not.toBeNull();
    cleanup();
    board(false);
    expect(document.querySelector("[data-gallery-tooltip]")).toBeNull();
  });

  it("open the side sheet and the palette from their buttons", () => {
    board(true);
    for (const what of ["sheet", "toast", "palette"]) expect(opener(what).tagName).toBe("BUTTON");
    act(() => {
      fireEvent.click(opener("sheet"));
    });
    expect(screen.getByRole("dialog", { name: "Configuration" })).toBeTruthy();
    cleanup();
    board(true);
    act(() => {
      fireEvent.click(opener("palette"));
    });
    expect(screen.getByText("Save snapshot")).toBeTruthy();
  });
});
